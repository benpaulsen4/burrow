use crate::dev::harness::{Report, settle, type_text, wait_for};
use crate::editor::LiveEditor;
use crate::note_header::NoteHeader;
use burrow_core::frontmatter::Parsed;
use burrow_core::markdown::Pos;
use relm4::gtk;
use sourceview5::prelude::*;

/// The first line the view shows, the scroll position, and where the view
/// itself draws from, less the top margin: out of step with the scroll
/// position when GTK moved it on its own (§6.1 G20).
fn view_top(ed: &LiveEditor) -> (i32, f64, f64) {
    let v = ed.view();
    let value = v.vadjustment().map_or(-1.0, |a| a.value());
    let drawn = f64::from(v.visible_rect().y() + v.top_margin());
    (v.visible_lines().0, value, drawn)
}

/// ED-06, ED-24 Show Markdown Syntax, switched at the
/// top of a note, keeps the top of the note in view. The switch hides the
/// properties block, so the header (here a stand-in row as tall as a block)
/// gets shorter and the text's top margin shrinks; switching back grows it
/// again. Checked on a short note after fixing invalid YAML by typing, and
/// on one longer than the window.
/// PROP-01 (Ben, §20): the faint Add property row takes room. The text's
/// margin follows the header becoming active at once, before a frame can
/// paint the row over the text, and goes back once the header is left.
pub(super) fn active_row_takes_room(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
    let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
    row.set_size_request(-1, 40);
    row.set_visible(false);
    header.append_row(&row);
    let shown = row.clone();
    header.connect_active(move |on| shown.set_visible(on));
    ed.load("# Title\n\nBody\n");
    header.sync_top_margin();
    settle(ed, r);
    let Some(widget) = header.title().parent() else {
        r.check("the faint row takes room: the header", false, || {
            "no header".into()
        });
        return;
    };
    let rest = ed.view().top_margin();
    widget.set_state_flags(gtk::StateFlags::PRELIGHT, false);
    let active = ed.view().top_margin();
    widget.unset_state_flags(gtk::StateFlags::PRELIGHT);
    // The header lets go after a linger (a timeout), which `settle` doesn't
    // wait on.
    wait_for(2000, || ed.view().top_margin() == rest);
    settle(ed, r);
    let left = ed.view().top_margin();
    r.check(
        "the faint row takes room at once, and gives it back",
        active == rest + 40 && left == rest && view_top(ed).1 == 0.0,
        || format!("margin at rest {rest}, active {active}, left {left}"),
    );
    header.connect_active(|_| {});
    row.set_visible(false);
}

pub(super) fn raw_switch_keeps_the_top(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
    let block = gtk::Box::new(gtk::Orientation::Vertical, 0);
    block.set_size_request(-1, 300);
    header.append_row(&block);
    let switch = |raw: bool, r: &mut Report| {
        block.set_visible(!raw);
        ed.set_raw(raw);
        header.sync_top_margin_after_raw_switch();
        settle(ed, r);
    };
    let long_front: String = (0..40).map(|i| format!("key{i}: {i}\n")).collect();
    let long_body: String = (0..120).map(|i| format!("Line {i}\n\n")).collect();
    let notes = [
        (
            "a short note fixed by typing",
            "---\nkey: [a\n---\n# Title\n\nBody\n".to_string(),
        ),
        (
            "a long note",
            format!("---\n{long_front}---\n# Title\n\n{long_body}"),
        ),
    ];
    for (what, text) in notes {
        ed.load(&text);
        header.sync_top_margin();
        settle(ed, r);
        if what.contains("fixed") {
            ed.place_cursor(Pos::new(1, 8));
            type_text(ed, "]");
            settle(ed, r);
            ed.place_cursor(Pos::new(5, 2));
            settle(ed, r);
        }
        let before = view_top(ed);
        switch(true, r);
        let raw = view_top(ed);
        switch(false, r);
        let back = view_top(ed);
        r.check(
            &format!("Show Markdown Syntax at the top keeps the top in view: {what}"),
            ed.with_model(|m| m.front_matter).is_some()
                && before.1 == 0.0
                && before.2 == 0.0
                && raw.0 == 0
                && raw.1 == 0.0
                && raw.2 == 0.0
                && back.1 == 0.0
                && back.2 == 0.0,
            || {
                format!(
                    "(first line, value, drawn from): before {before:?}, raw {raw:?}, back {back:?}"
                )
            },
        );
    }
    // Scrolled into the text, the first line in view stays.
    // GTK scrolls by estimated line heights until the lines are measured,
    // so the first scroll can land short: scroll again until it arrives.
    wait_for(3000, || {
        view_top(ed).0 > 50 || {
            ed.view().scroll_to_pos(Pos::new(120, 0), 0.0);
            false
        }
    });
    settle(ed, r);
    let before = view_top(ed);
    switch(true, r);
    let raw = view_top(ed);
    switch(false, r);
    let back = view_top(ed);
    r.check(
        "Show Markdown Syntax in the text keeps its first line in view",
        before.0 > 50 && raw.0 == before.0 && back.0 == before.0 && raw.1 == raw.2,
        || {
            format!(
                "(first line, value, drawn from): before {before:?}, raw {raw:?}, back {back:?}"
            )
        },
    );
    if let Some(parent) = block.parent().and_downcast::<gtk::Box>() {
        parent.remove(&block);
    }
    header.sync_top_margin();
}

/// G20 outside Ctrl+M (ED-24, PROP-06): front matter that turns invalid
/// (an undo after fixing it by typing) loses its block, so the header's
/// margin shrinks as the front matter's lines show. At the top of the note
/// the top stays in view, on a short note and a long one. The handler is
/// the pane's, with a stand-in row as tall as a block that shows while the
/// front matter is valid.
pub(super) fn kind_change_keeps_the_top(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
    let block = gtk::Box::new(gtk::Orientation::Vertical, 0);
    block.set_size_request(-1, 300);
    block.set_visible(false);
    header.append_row(&block);
    let (b, h) = (block.clone(), header.clone());
    ed.connect_front_matter(move |parsed| {
        b.set_visible(matches!(parsed, Parsed::Block(_)));
        h.sync_top_margin_for(parsed);
    });
    let long_front: String = (0..40).map(|i| format!("key{i}: {i}\n")).collect();
    let long_body: String = (0..120).map(|i| format!("Line {i}\n\n")).collect();
    let notes = [
        (
            "a short note",
            "---\nkey: [a\n---\n# Title\n\nBody\n".to_string(),
        ),
        (
            "a long note",
            format!("---\nkey: [a\n{long_front}---\n# Title\n\n{long_body}"),
        ),
    ];
    for (what, text) in notes {
        ed.load(&text);
        settle(ed, r);
        ed.place_cursor(Pos::new(1, 8));
        type_text(ed, "]");
        settle(ed, r);
        // Leave the block, then go back to the top of the note.
        ed.place_cursor(Pos::new(ed.buffer().line_count() - 2, 0));
        settle(ed, r);
        if let Some(adj) = ed.view().vadjustment() {
            adj.set_value(0.0);
        }
        settle(ed, r);
        let valid = ed.with_model(|m| m.front_matter).is_some();
        let before = view_top(ed);
        ed.buffer().undo();
        settle(ed, r);
        let after = view_top(ed);
        r.check(
            &format!("front matter turning invalid at the top keeps the top in view: {what}"),
            valid
                && ed.front_warning_shown()
                && before.1 == 0.0
                && before.2 == 0.0
                && after.0 == 0
                && after.1 == 0.0
                && after.2 == 0.0,
            || {
                format!(
                    "valid first {valid}, (first line, value, drawn from): before {before:?}, after {after:?}"
                )
            },
        );
    }
    ed.connect_front_matter(|_| {});
    if let Some(parent) = block.parent().and_downcast::<gtk::Box>() {
        parent.remove(&block);
    }
    header.sync_top_margin();
}
