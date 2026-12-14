use super::differs_from_full;
use crate::dev::harness::{Report, settle};
use crate::editor::LiveEditor;
use burrow_core::markdown::Pos;
use relm4::gtk;
use sourceview5::prelude::*;

/// §6.1 G14: typing on the empty last line (or removing it) changes where
/// the space after a block goes, so the line before it restyles too: each
/// incremental restyle matches a full one.
pub(super) fn typing_on_the_empty_last_line(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    if !original.ends_with('\n') {
        return;
    }
    for (name, text) in [
        ("typing on", "x"),
        ("starting another line after", "\n"),
        ("opening a fence on", "```"),
    ] {
        let mut it = b.end_iter();
        b.begin_user_action();
        b.insert(&mut it, text);
        b.end_user_action();
        ed.reparse_now();
        let added = differs_from_full(ed);
        let mut s = b.end_iter();
        s.backward_chars(text.chars().count() as i32);
        let mut e = b.end_iter();
        b.begin_user_action();
        b.delete(&mut s, &mut e);
        b.end_user_action();
        ed.reparse_now();
        let removed = differs_from_full(ed);
        r.check(
            &format!("{name} the empty last line restyles like a full restyle"),
            added.is_none() && removed.is_none(),
            || format!("after adding: {added:?}, after removing: {removed:?}"),
        );
    }
    r.check(
        "typing on the empty last line leaves the text as it was",
        ed.text() == original,
        || "the buffer differs from the file".into(),
    );
}

/// PERF-01: lines scrolled into view before the idle chunks reach them are
/// styled by the positioning pass, before they paint.
pub(super) fn scrolled_into_queue(ed: &LiveEditor, r: &mut Report) {
    // Raw mode first, so the stale lines would show markers that should
    // hide: the mismatch check sees those.
    ed.set_raw(true);
    settle(ed, r);
    let n = ed.buffer().line_count();
    ed.view().scroll_to_pos(Pos::new(n / 2, 0), 0.0);
    settle(ed, r);
    ed.set_raw(false);
    let queued = ed.restyle_pending();
    ed.view().vadjustment().unwrap().set_value(0.0);
    ed.position_now();
    let stale = ed.visible_style_mismatches();
    r.check(
        "queued lines scrolled into view are styled before they paint",
        stale == 0,
        || format!("{stale} mismatches on screen (restyle was queued: {queued})"),
    );
}

/// PERF-01: edits that arrive while idle chunks are still queued (the
/// queue moves with each edit), then a cut and paste of a structural
/// range, all end up exactly like a full restyle.
pub(super) fn edits_mid_chunk(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    let n = b.line_count();
    let edit = |line: i32, s: &str| {
        let mut it = ed.view().iter_at(Pos::new(line, 0));
        b.begin_user_action();
        b.insert(&mut it, s);
        b.end_user_action();
        ed.reparse_now();
    };
    let top = ed.first_body_pos().line + 1;
    edit(top, "````\n");
    let first = ed.one_chunk();
    edit(n / 2, "\n\n");
    ed.one_chunk();
    edit(n * 3 / 4, "````\n");
    edit(top + 2, "a");
    let diff = differs_from_full(ed);
    r.check(
        "edits between idle chunks end up like a full restyle",
        diff.is_none(),
        || {
            format!(
                "first chunk ran: {}, first difference {diff:?}",
                first.is_some()
            )
        },
    );

    // Cut a range starting at a structural line (a fence or a table), then
    // paste it back where it was.
    ed.load(original);
    let lines: Vec<&str> = original.lines().collect();
    let start = (n / 3..n)
        .find(|l| {
            lines
                .get(*l as usize)
                .is_some_and(|t| t.starts_with("```") || t.starts_with('|'))
        })
        .unwrap_or(n / 3);
    let len = 120.min((n - start - 1).max(1));
    let (s, e) = (
        ed.view().iter_at(Pos::new(start, 0)),
        ed.view().iter_at(Pos::new(start + len, 0)),
    );
    b.select_range(&s, &e);
    let clipboard = ed.view().clipboard();
    b.cut_clipboard(&clipboard, true);
    ed.reparse_now();
    ed.one_chunk();
    let cut = differs_from_full(ed);
    let want = original.len();
    b.paste_clipboard(&clipboard, None, true);
    let ctx = gtk::glib::MainContext::default();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while ed.text().len() != want && std::time::Instant::now() < end {
        ctx.iteration(false);
    }
    ed.reparse_now();
    let pasted = differs_from_full(ed);
    r.check(
        "cutting and pasting back a structural range restyles like a full restyle",
        cut.is_none() && pasted.is_none() && ed.text() == original,
        || {
            format!(
                "lines {start}..{}: after the cut {cut:?}, after the paste {pasted:?}, text restored {}",
                start + len,
                ed.text() == original
            )
        },
    );
}

/// §6.1 G9, PERF-02: right after a load no overlay shows anywhere but
/// where it settles (hidden is fine): GTK hasn't measured the new lines.
pub(super) fn overlays_after_load(ed: &LiveEditor, original: &str, r: &mut Report) {
    let mut other = String::from("# Another note\n\n");
    for i in 0..40 {
        other.push_str(&format!("- [ ] task {i}\n\n![x|300](missing-{i}.png)\n\n"));
    }
    ed.load(&other);
    settle(ed, r);
    ed.load(original);
    let immediate = ed.overlay_spots();
    settle(ed, r);
    let settled = ed.overlay_spots();
    let wrong: Vec<_> = immediate
        .iter()
        .filter(|s| s.0.is_none() || !settled.contains(s))
        .collect();
    r.check(
        "overlays shown right after a load are where they settle",
        wrong.is_empty(),
        || format!("{} shown at other spots: {wrong:?}", wrong.len()),
    );
}

/// PERF-01: after a structural edit (opening a fence nothing closes), the
/// visible-first, then idle-chunked restyle ends up exactly like a full
/// restyle; and so does undoing it.
pub(super) fn structural_edit(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    let line = ed.first_body_pos().line + 1;
    let mut it = ed.view().iter_at(Pos::new(line, 0));
    b.begin_user_action();
    b.insert(&mut it, "````\n");
    b.end_user_action();
    ed.reparse_now();
    let chunks = ed.drain_restyle();
    let incremental = ed.style_snapshot();
    ed.restyle_all();
    let full = ed.style_snapshot();
    let first_diff = incremental.iter().zip(&full).position(|(a, b)| a != b);
    r.check(
        "a structural edit's chunked restyle matches a full restyle",
        first_diff.is_none() && incremental.len() == full.len(),
        || format!("first differing character offset {first_diff:?}"),
    );
    println!("info structural edit: {} idle chunks", chunks.len());
    b.undo();
    ed.reparse_now();
    ed.drain_restyle();
    let undone = ed.style_snapshot();
    ed.restyle_all();
    let first_diff = undone
        .iter()
        .zip(&ed.style_snapshot())
        .position(|(a, b)| a != b);
    r.check(
        "undoing it restores the text and the styling",
        ed.text() == original && first_diff.is_none(),
        || {
            format!(
                "text restored {}, first differing character offset {first_diff:?}",
                ed.text() == original
            )
        },
    );
}
