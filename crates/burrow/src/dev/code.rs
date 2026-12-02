//! Editing inside fenced code blocks (Ben's milestone 7 checklist,
//! 2026-12-01: B1 to B6), run by `--fidelity` after the writing checks.
//! Measurements are taken right after the re-parse GTK's `HIGH_IDLE` runs
//! before it paints, with no idle restyle or highlight pass drained, so
//! they show the keystroke's own frame.
//!
//! - B1, B4: after Enter in a code block (closed, or unclosed and at the
//!   note's end, where the new line is the empty last line), the cursor
//!   is at the code's inset and inside the block's box, which is revealed.
//! - B2: a revealed fence starts where the code does.
//! - B3: Tab in code puts in four spaces, Shift+Tab takes up to four off,
//!   each one undo step; a tab character is four code columns wide.
//! - B5: text typed onto a comment is a comment on that frame.
//! - B6: `/` on a code line never opens the insert menu.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use crate::editor::highlight::Cat;
use burrow_core::markdown::Pos;
use relm4::gtk::gdk::{Key, ModifierType as Mods};
use relm4::gtk::prelude::*;

/// Load `note`, highlighted and laid out, with the cursor at `at`.
fn fresh(ed: &LiveEditor, note: &str, at: Pos) {
    ed.load(note);
    ed.place_cursor(at);
    ed.reparse_now();
    ed.drain_restyle();
    pump(60);
}

/// A key as the view would have it: the editor's controller first, else
/// GTK's own (`text` typed, if any), then the re-parse before the paint.
fn key(ed: &LiveEditor, k: Key, mods: Mods, text: &str) -> bool {
    let taken = ed.key_press(k, mods);
    if !taken && !text.is_empty() {
        let b = ed.buffer();
        b.begin_user_action();
        b.insert_at_cursor(text);
        b.end_user_action();
    }
    ed.reparse_now();
    taken
}

/// Type `text` character by character, each its own frame.
fn typ(ed: &LiveEditor, text: &str) {
    for ch in text.chars() {
        let k = {
            use relm4::gtk::glib::translate::FromGlib;
            // SAFETY: any keyval is a valid `Key`.
            unsafe { Key::from_glib(relm4::gtk::gdk::unicode_to_keyval(ch as u32)) }
        };
        key(ed, k, Mods::empty(), &ch.to_string());
    }
}

/// Where `p` is drawn: (x, top, bottom), in buffer coordinates.
fn at(ed: &LiveEditor, p: Pos) -> (i32, i32, i32) {
    let r = ed.view().pos_rect(&ed.view().iter_at(p));
    (r.x(), r.y(), r.y() + r.height())
}

fn cursor_rect(ed: &LiveEditor) -> (i32, i32, i32) {
    at(ed, ed.cursor_pos())
}

/// The code block's box starting at `fence`: (top, bottom).
fn code_box(ed: &LiveEditor, fence: i32) -> Option<(i32, i32)> {
    ed.block_boxes()
        .into_iter()
        .find(|b| b.0 == fence)
        .map(|b| (b.2, b.3))
}

/// Whether the code block opening at `fence` is revealed.
fn revealed(ed: &LiveEditor, fence: i32) -> bool {
    let active = ed.active();
    ed.with_model(|m| {
        m.elements
            .iter()
            .enumerate()
            .any(|(i, e)| e.kind.is_code_block() && e.range.start.line == fence && active[i])
    })
}

pub fn run(ed: &LiveEditor, r: &mut Report) {
    new_lines(ed, r);
    fences(ed, r);
    tabs(ed, r);
    typing_into_tokens(ed, r);
    keystroke_in_a_long_block(ed, r);
    no_insert_menu(ed, r);
}

/// B1, B4: Enter in code.
fn new_lines(ed: &LiveEditor, r: &mut Report) {
    // An unclosed block being typed at the end of the note.
    let note = "# T\n\nSome text.\n\n```js\nconst a = 1;";
    fresh(ed, note, Pos::new(5, 12));
    let code_x = at(ed, Pos::new(5, 0)).0;
    key(ed, Key::Return, Mods::empty(), "\n");
    let (x, ..) = cursor_rect(ed);
    // The box is drawn after GTK's layout pass has measured the new line.
    pump(30);
    let bottom = cursor_rect(ed).2;
    let inside = code_box(ed, 4).is_some_and(|(_, b)| bottom <= b);
    r.check(
        "Enter at an unclosed block's end: the new line is at the code's inset, in the box, revealed",
        (x - code_x).abs() <= 1 && inside && revealed(ed, 4),
        || {
            format!(
                "cursor x {x} vs code {code_x}; bottom {bottom}, box {:?}; revealed {}",
                code_box(ed, 4),
                revealed(ed, 4)
            )
        },
    );
    typ(ed, "x");
    let typed_x = at(ed, Pos::new(6, 0)).0;
    r.check(
        "the first character on that line doesn't move it",
        (typed_x - x).abs() <= 1,
        || format!("{x} then {typed_x}"),
    );
    // The fence alone, then Enter: the block's first code line.
    fresh(ed, "a\n\n```js", Pos::new(2, 5));
    key(ed, Key::Return, Mods::empty(), "\n");
    let (x0, ..) = cursor_rect(ed);
    typ(ed, "y");
    let x1 = at(ed, Pos::new(3, 0)).0;
    r.check(
        "Enter after a lone opening fence starts the code at its inset",
        (x0 - x1).abs() <= 1 && revealed(ed, 2),
        || {
            format!(
                "empty line x {x0}, typed line x {x1}, revealed {}",
                revealed(ed, 2)
            )
        },
    );
    // A closed block, Enter at the end of its last code line.
    let note = "# T\n\n```js\nconst a = 1;\nlet b = 2;\n```\n\nAfter.\n";
    fresh(ed, note, Pos::new(4, 10));
    let code_x = at(ed, Pos::new(4, 0)).0;
    key(ed, Key::Return, Mods::empty(), "\n");
    let (x, ..) = cursor_rect(ed);
    pump(30);
    let bottom = cursor_rect(ed).2;
    let inside = code_box(ed, 2).is_some_and(|(_, b)| bottom <= b);
    r.check(
        "Enter at a closed block's last code line: the new line is at the code's inset, in the box",
        (x - code_x).abs() <= 1 && inside,
        || {
            format!(
                "cursor x {x} vs code {code_x}; bottom {bottom}, box {:?}",
                code_box(ed, 2)
            )
        },
    );
    r.check(
        "incremental styling equals a full restyle after Enter in code",
        super::fidelity::differs_from_full(ed).is_none(),
        || "differs".into(),
    );
    // Leaving the note's empty last line for prose puts it back.
    fresh(ed, "para\n\n```\ncode\n```\n", Pos::new(5, 0));
    let prose_x = at(ed, Pos::new(0, 0)).0;
    let (x, ..) = cursor_rect(ed);
    r.check(
        "the empty last line after a closed block stays at the text column",
        (x - prose_x).abs() <= 1,
        || format!("{x} vs {prose_x}"),
    );
}

/// B2: revealed fences line up with the code.
fn fences(ed: &LiveEditor, r: &mut Report) {
    let note = "# T\n\n```js\nconst a = 1;\n```\n\nAfter.\n";
    fresh(ed, note, Pos::new(3, 3));
    let code = at(ed, Pos::new(3, 0)).0;
    let open = at(ed, Pos::new(2, 0)).0;
    let close = at(ed, Pos::new(4, 0)).0;
    r.check(
        "a revealed block's fences start where its code does",
        (open - code).abs() <= 1 && (close - code).abs() <= 1,
        || format!("opening {open}, closing {close}, code {code}"),
    );
}

/// B3: Tab and Shift+Tab in code, and how wide a tab shows.
fn tabs(ed: &LiveEditor, r: &mut Report) {
    let note = "```py\nif a:\nb\n```\n";
    fresh(ed, note, Pos::new(2, 0));
    let taken = key(ed, Key::Tab, Mods::empty(), "\t");
    r.check(
        "Tab on a code line puts in four spaces",
        taken && ed.text() == "```py\nif a:\n    b\n```\n" && ed.cursor_pos() == Pos::new(2, 4),
        || format!("taken {taken}: {:?} at {:?}", ed.text(), ed.cursor_pos()),
    );
    ed.buffer().undo();
    ed.reparse_now();
    r.check(
        "one undo takes the four spaces out",
        ed.text() == note,
        || format!("{:?}", ed.text()),
    );
    fresh(ed, "```py\n      b\n\tc\n```\n", Pos::new(1, 6));
    key(ed, Key::ISO_Left_Tab, Mods::SHIFT_MASK, "");
    let one = ed.text();
    ed.place_cursor(Pos::new(2, 1));
    key(ed, Key::ISO_Left_Tab, Mods::SHIFT_MASK, "");
    r.check(
        "Shift+Tab on a code line takes up to four spaces, or a tab, off it",
        one == "```py\n  b\n\tc\n```\n" && ed.text() == "```py\n  b\nc\n```\n",
        || format!("{one:?} then {:?}", ed.text()),
    );
    // A selection over two code lines indents both.
    fresh(ed, "```py\na\nb\n```\n", Pos::new(1, 0));
    let v = ed.view();
    ed.buffer()
        .select_range(&v.iter_at(Pos::new(1, 0)), &v.iter_at(Pos::new(2, 1)));
    key(ed, Key::Tab, Mods::empty(), "\t");
    r.check(
        "Tab over code lines indents each by four spaces",
        ed.text() == "```py\n    a\n    b\n```\n",
        || format!("{:?}", ed.text()),
    );
    // A tab shows four columns wide in code.
    fresh(ed, "```\n\tx\n    x\n```\n\npara\n", Pos::new(1, 1));
    let tab = at(ed, Pos::new(1, 1)).0 - at(ed, Pos::new(1, 0)).0;
    let spaces = at(ed, Pos::new(2, 4)).0 - at(ed, Pos::new(2, 0)).0;
    r.check(
        "a tab character in code is four columns wide",
        (tab - spaces).abs() <= 1,
        || format!("tab {tab} px, four spaces {spaces} px"),
    );
    containers(ed, r);
    // Off code, Tab is GTK's (a fence line too).
    fresh(ed, "```py\nb\n```\n", Pos::new(0, 5));
    let taken = ed.key_press(Key::Tab, Mods::empty());
    r.check("Tab on a fence line is GTK's own", !taken, || {
        "taken".into()
    });
}

/// Whether the fenced block opening at `fence` is still one, ending at
/// `last`, inside a container (a list item or a quote).
fn block_in_container(ed: &LiveEditor, fence: i32, last: i32) -> bool {
    ed.with_model(|m| {
        m.elements.iter().any(|e| {
            e.kind.is_code_block()
                && e.range.start.line == fence
                && e.range.end.line == last
                && e.markers.len() == 2
                && e.parent.is_some()
        })
    })
}

/// Review I1: in a list item or a quote, Tab and Shift+Tab work after the
/// container's prefix, and the block stays in its container.
fn containers(ed: &LiveEditor, r: &mut Report) {
    let note = "- x\n\n  ```py\n  a\n      b\n  ```\n\nafter\n";
    fresh(ed, note, Pos::new(3, 2));
    let taken = key(ed, Key::ISO_Left_Tab, Mods::SHIFT_MASK, "");
    let kept = ed.text() == note && block_in_container(ed, 2, 5);
    ed.place_cursor(Pos::new(4, 7));
    key(ed, Key::ISO_Left_Tab, Mods::SHIFT_MASK, "");
    let out = ed.text();
    ed.place_cursor(Pos::new(3, 0));
    key(ed, Key::Tab, Mods::empty(), "\t");
    r.check(
        "in a list item, Shift+Tab never takes the item's indent, and Tab indents after it",
        taken
            && kept
            && out == "- x\n\n  ```py\n  a\n  b\n  ```\n\nafter\n"
            && ed.text() == "- x\n\n  ```py\n      a\n  b\n  ```\n\nafter\n"
            && block_in_container(ed, 2, 5),
        || format!("taken {taken}, kept {kept}; {out:?} then {:?}", ed.text()),
    );
    let note = "> [!note]\n> ```py\n> a\n> b\n> ```\n\nafter\n";
    fresh(ed, note, Pos::new(2, 0));
    let v = ed.view();
    ed.buffer()
        .select_range(&v.iter_at(Pos::new(2, 0)), &v.iter_at(Pos::new(3, 3)));
    key(ed, Key::Tab, Mods::empty(), "\t");
    let tabbed = ed.text();
    let inside = block_in_container(ed, 1, 4);
    key(ed, Key::ISO_Left_Tab, Mods::SHIFT_MASK, "");
    r.check(
        "in a callout, Tab and Shift+Tab over code lines keep the `> ` markers",
        tabbed == "> [!note]\n> ```py\n>     a\n>     b\n> ```\n\nafter\n"
            && inside
            && ed.text() == note
            && block_in_container(ed, 1, 4),
        || format!("{tabbed:?} (in the callout: {inside}) then {:?}", ed.text()),
    );
    // A selection from one block's code into another's is not code's.
    let note = "```\na\n```\n\npara\n\n```\nb\n```\n";
    fresh(ed, note, Pos::new(1, 0));
    let v = ed.view();
    ed.buffer()
        .select_range(&v.iter_at(Pos::new(1, 0)), &v.iter_at(Pos::new(7, 1)));
    let taken = ed.key_press(Key::Tab, Mods::empty());
    r.check(
        "Tab over a selection from one block into another isn't code's",
        !taken && ed.text() == note,
        || format!("taken {taken}: {:?}", ed.text()),
    );
}

/// B5: typing onto a highlighted token keeps its look on the same frame.
fn typing_into_tokens(ed: &LiveEditor, r: &mut Report) {
    let note = "```python\nx = 1  # note\ny = 2\n```\n";
    fresh(ed, note, Pos::new(1, 13));
    r.check(
        "the comment is highlighted before typing",
        ed.token_at(Pos::new(1, 8)) == Some(Cat::Comment),
        || format!("{:?}", ed.token_at(Pos::new(1, 8))),
    );
    typ(ed, "s here");
    let got: Vec<_> = (13..19).map(|c| ed.token_at(Pos::new(1, c))).collect();
    r.check(
        "text typed at a comment's end is a comment on its own frame",
        got.iter().all(|c| *c == Some(Cat::Comment)),
        || format!("{got:?}"),
    );
    // A new line typed below: its keyword shows at once.
    ed.place_cursor(Pos::new(2, 5));
    key(ed, Key::Return, Mods::empty(), "\n");
    typ(ed, "def");
    r.check(
        "a keyword typed on a new code line is highlighted on its frame",
        ed.token_at(Pos::new(3, 0)) == Some(Cat::Keyword),
        || format!("{:?}", ed.token_at(Pos::new(3, 0))),
    );
    // Inside a comment that started lines above (review Minor 7).
    let note2 = "```js\n/* start\nmid\n*/\nlet x = 1;\n```\n";
    fresh(ed, note2, Pos::new(2, 3));
    typ(ed, " let");
    let got: Vec<_> = (0..7).map(|c| ed.token_at(Pos::new(2, c))).collect();
    r.check(
        "text typed inside a comment opened lines above is a comment on its frame",
        got.iter().all(|c| *c == Some(Cat::Comment)),
        || format!("{got:?}"),
    );
    fresh(ed, note, Pos::new(1, 13));
    typ(ed, "s here");
    ed.place_cursor(Pos::new(2, 5));
    key(ed, Key::Return, Mods::empty(), "\n");
    typ(ed, "def");
    ed.drain_highlights();
    r.check(
        "the block's own pass agrees",
        ed.token_at(Pos::new(3, 0)) == Some(Cat::Keyword)
            && ed.token_at(Pos::new(1, 15)) == Some(Cat::Comment),
        || format!("{:?}", ed.token_at(Pos::new(3, 0))),
    );
}

/// B5, PERF-01: a keystroke at the end of the longest block that is
/// highlighted (149 code lines) puts all of them through the engine.
/// Release builds are held to PERF-01's 16 ms; debug builds only report.
fn keystroke_in_a_long_block(ed: &LiveEditor, r: &mut Report) {
    let mut note = String::from("```python\n");
    for i in 0..149 {
        note.push_str(&format!("def f{i}(x):  # {i}\n"));
    }
    note.push_str("```\n");
    fresh(ed, &note, Pos::new(149, 0));
    let mut times = Vec::new();
    for ch in "return 'abc'  # tail".chars() {
        let b = ed.buffer();
        b.begin_user_action();
        b.insert_at_cursor(&ch.to_string());
        b.end_user_action();
        let t = std::time::Instant::now();
        ed.reparse_now();
        times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    let p95 = times[(times.len() * 95 / 100).min(times.len() - 1)];
    println!(
        "info B5 keystroke at a 149-line block's end: median {:.2} ms, p95 {p95:.2} ms",
        times[times.len() / 2]
    );
    if !cfg!(debug_assertions) {
        r.check(
            "PERF-01 keystroke at the end of a 149-line highlighted block, p95 under 16 ms",
            p95 < 16.0,
            || format!("p95 {p95:.2} ms"),
        );
    }
}

/// B6: no insert menu in code, closed or not; one typed on the line after
/// a table (which makes it a row) stays open (review I2).
fn no_insert_menu(ed: &LiveEditor, r: &mut Report) {
    fresh(ed, "| a | b |\n|---|---|\n| c | d |\n", Pos::new(3, 0));
    typ(ed, "/");
    pump(30);
    ed.flush_insert_menu();
    pump(30);
    typ(ed, "co");
    pump(30);
    ed.flush_insert_menu();
    pump(30);
    let rows = ed.insert_menu_rows();
    r.check(
        "`/` on the line after a table opens the insert menu, and it stays open while filtering",
        rows.as_ref().is_some_and(|(rows, _)| !rows.is_empty()) && ed.insert_menu_shown(),
        || format!("{rows:?}, shown {}", ed.insert_menu_shown()),
    );
    let cases = [
        (
            "unclosed, on the note's empty last line",
            "```js\nconst a = 1;\n",
            Pos::new(2, 0),
        ),
        (
            "closed, on a blank code line",
            "```js\na\n\nb\n```\n",
            Pos::new(2, 0),
        ),
        (
            "unclosed, on a blank line mid-block",
            "```js\na\n\nb\n",
            Pos::new(2, 0),
        ),
    ];
    for (what, note, p) in cases {
        fresh(ed, note, p);
        typ(ed, "/");
        pump(30);
        ed.flush_insert_menu();
        pump(30);
        let after_one = ed.insert_menu_rows().is_some() || ed.insert_menu_shown();
        typ(ed, "/ x");
        pump(30);
        ed.flush_insert_menu();
        let after = ed.insert_menu_rows().is_some() || ed.insert_menu_shown();
        r.check(
            &format!("`/` in code never opens the insert menu ({what})"),
            !after_one && !after,
            || format!("open after `/`: {after_one}, after `// x`: {after}"),
        );
    }
}
