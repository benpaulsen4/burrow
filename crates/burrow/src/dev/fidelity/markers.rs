use super::{differs_from_full, g11_guard};
use crate::dev::harness::{Report, settle};
use crate::editor::LiveEditor;
use burrow_core::markdown::{ElementKind, Pos, Style};
use sourceview5::prelude::*;

/// ED-04: with a button held, moving the cursor reveals nothing until the
/// button is released.
pub(super) fn deferred_reveal(ed: &LiveEditor, r: &mut Report) {
    let target = ed.with_model(|m| {
        m.elements
            .iter()
            .position(|e| e.kind == ElementKind::Inline)
            .map(|i| (i, m.elements[i].range))
    });
    let Some((i, range)) = target else {
        r.skip("deferred reveal", "no inline style in this note");
        return;
    };
    ed.place_cursor(Pos::new(range.start.line + 1, 0));
    ed.set_pointer_down(true);
    ed.place_cursor(Pos::new(range.start.line, range.start.col + 3));
    let held = ed.active()[i];
    // A re-parse with the button down (an edit elsewhere) mustn't reveal
    // what the held-back cursor sits in either.
    ed.reparse_now();
    let held_after_parse = ed.active()[i];
    ed.set_pointer_down(false);
    let released = ed.active()[i];
    r.check(
        "reveal waits for the button release",
        !held && released,
        || format!("active while held {held}, after release {released}"),
    );
    r.check(
        "a re-parse with the button down reveals nothing either",
        !held_after_parse,
        || "the re-parse revealed the element under the held-back cursor".into(),
    );
    keep_revealed_through_reparse(ed, r);
}

/// §6.1 G11: every pixel of every line on screen maps to an iter without
/// aborting. `gtk_text_layout_get_iter_at_position` mixes raw and visible
/// byte counts when the pointer is in a line's bottom margin, and every
/// pointer path in GtkTextView goes through it. This is a test harness, so
/// it may call `iter_at_location` (the editor code may not, G1/G2): the
/// point is to prove it's safe. A failure aborts the process.
pub(super) fn pointer_sweep(ed: &LiveEditor, r: &mut Report) {
    let first_of = |kind: ElementKind| {
        ed.with_model(|m| {
            m.elements
                .iter()
                .find(|e| e.kind == kind)
                .map(|e| e.range.start.line)
        })
    };
    let states = [
        ("cursor at the start", Some(ed.first_body_pos()), false),
        (
            "cursor on a heading",
            first_of(ElementKind::Heading).map(|l| Pos::new(l, 3)),
            false,
        ),
        (
            "cursor on an image",
            first_of(ElementKind::Image).map(|l| Pos::new(l, 4)),
            false,
        ),
        (
            "cursor in a callout",
            first_of(ElementKind::Callout).map(|l| Pos::new(l, 3)),
            false,
        ),
        ("raw mode", Some(ed.first_body_pos()), true),
    ];
    let mut probes = 0u64;
    for (name, at, raw) in states {
        let Some(at) = at else { continue };
        ed.set_raw(raw);
        ed.place_cursor(at);
        ed.view().scroll_to_pos(Pos::new(at.line, 0), 0.0);
        settle(ed, r);
        ed.position_now();
        let (first, last) = ed.view().visible_lines();
        let width = ed.view().width();
        let margin = ed.view().column_margin();
        let xs = [margin + 1, width / 2, (width - margin - 1).max(margin + 1)];
        let before = probes;
        for line in first..=last {
            let (y, h) = ed.view().line_yrange(&ed.view().iter_at(Pos::new(line, 0)));
            for y in y..y + h {
                for x in xs {
                    let _ = ed.view().iter_at_location(x, y);
                    probes += 1;
                }
            }
        }
        r.check(
            &format!("pointer sweep survives ({name})"),
            probes > before,
            || "no pixels were probed".into(),
        );
    }
    ed.set_raw(false);
}

/// PERF-01: revealing and hiding syntax beside a pill moves its room and
/// indent, so the result must match a full restyle, cursor on or off.
pub(super) fn reveal_pills_match_full(ed: &LiveEditor, r: &mut Report) {
    let lines: Vec<i32> = ed.with_model(|m| {
        let mut l: Vec<i32> = m
            .styles
            .iter()
            .filter(|(s, _)| matches!(s, Style::Tag | Style::InlineCode))
            .map(|(_, r)| r.start.line)
            .collect();
        l.dedup();
        l.truncate(40);
        l
    });
    let off = ed.first_body_pos();
    let mut bad = Vec::new();
    for &line in &lines {
        ed.place_cursor(Pos::new(line, 0));
        if differs_from_full(ed).is_some() {
            bad.push((line, "revealed"));
        }
        ed.place_cursor(off);
        if differs_from_full(ed).is_some() {
            bad.push((line, "hidden again"));
        }
    }
    r.check(
        "revealing and hiding lines with pills matches a full restyle",
        bad.is_empty(),
        || format!("{bad:?}"),
    );
}

/// FILE-03: revealing and hiding never change the text.
pub(super) fn reveal_sweep(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    let mut ever_active = 0usize;
    for line in 0..b.line_count() {
        for col in [0, 1, 2, 5, 9, 1000] {
            ed.place_cursor(Pos::new(line, col));
            ever_active += ed.active().iter().filter(|a| **a).count();
        }
        // Select the whole line, as a triple-click does.
        let s = ed.view().iter_at(Pos::new(line, 0));
        let e = ed.view().iter_at(Pos::new(line + 1, 0));
        b.select_range(&s, &e);
    }
    let elements = ed.with_model(|m| m.elements.len());
    r.check(
        "the reveal sweep revealed elements, and hid them again",
        elements == 0 || (ever_active > 0 && ed.active().iter().filter(|a| **a).count() <= 1),
        || format!("{ever_active} reveals over {elements} elements"),
    );
    ed.set_raw(true);
    g11_guard(ed, "in raw mode", r);
    ed.set_raw(false);
    r.check(
        "reveal and hide sweep keeps the text",
        ed.text() == original,
        || "text changed during the sweep".into(),
    );
}

/// Typing in 30 places, then undoing everything, gives the original.
pub(super) fn type_then_undo(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    // Type in the body only: hidden front matter can't take the cursor.
    let first = ed.first_body_pos().line;
    let lines = (b.line_count() - first).max(1);
    for i in 0..30 {
        let line = first + (i * 7919) % lines;
        let mut it = ed.view().iter_at(Pos::new(line, 1));
        b.begin_user_action();
        b.insert(&mut it, if i % 5 == 0 { "\n" } else { "a" });
        b.end_user_action();
        ed.reparse_now();
    }
    // PERF-01: the incremental restyle must match a full one exactly.
    ed.drain_restyle();
    let incremental = ed.style_snapshot();
    ed.restyle_all();
    let full = ed.style_snapshot();
    let first_diff = incremental.iter().zip(&full).position(|(a, b)| a != b);
    r.check(
        "incremental restyle matches a full restyle",
        first_diff.is_none() && incremental.len() == full.len(),
        || format!("first differing character offset {first_diff:?}"),
    );
    let mut undos = 0;
    while b.can_undo() && undos < 1000 {
        b.undo();
        undos += 1;
    }
    ed.reparse_now();
    r.check(
        "typing then undoing restores the text",
        ed.text() == original,
        || format!("after {undos} undos the text differs"),
    );
}

/// ED-04: what was revealed before the button went down stays revealed
/// through a re-parse that inserts a line above it (the held ranges move
/// past the edit).
fn keep_revealed_through_reparse(ed: &LiveEditor, r: &mut Report) {
    let Some(range) = ed.with_model(|m| {
        m.elements
            .iter()
            .find(|e| e.kind == ElementKind::Inline)
            .map(|e| e.range)
    }) else {
        return; // the caller already skipped for this note
    };
    ed.place_cursor(Pos::new(range.start.line, range.start.col + 3));
    let before = ed.active().iter().filter(|a| **a).count();
    ed.set_pointer_down(true);
    let b = ed.buffer().clone();
    let at = ed.first_body_pos();
    b.begin_user_action();
    b.insert(&mut ed.view().iter_at(Pos::new(at.line, 0)), "\n");
    b.end_user_action();
    ed.reparse_now();
    let kept = ed.active().iter().filter(|a| **a).count();
    ed.set_pointer_down(false);
    r.check(
        "a revealed element stays revealed through a re-parse that adds a line above",
        before > 0 && kept == before,
        || format!("{before} revealed before, {kept} after the re-parse"),
    );
}
