use crate::dev::harness::Report;
use crate::editor::LiveEditor;
use burrow_core::markdown::{ElementKind, Pos};
use relm4::gtk;
use sourceview5::prelude::*;

/// Line `line` of `original`, without its delimiter.
fn original_line(original: &str, line: i32) -> String {
    let l = original.split('\n').nth(line as usize).unwrap_or("");
    l.strip_suffix('\r').unwrap_or(l).to_string()
}

/// The clipboard's text, waiting up to 5 s for it.
fn read_clipboard(ed: &LiveEditor) -> Option<String> {
    use std::cell::RefCell;
    use std::rc::Rc;
    let clipboard = ed.view().clipboard();
    let got: Rc<RefCell<Option<Option<String>>>> = Rc::default();
    let g = got.clone();
    let ctx = gtk::glib::MainContext::default();
    ctx.spawn_local(async move {
        let text = clipboard.read_text_future().await.ok().flatten();
        *g.borrow_mut() = Some(text.map(|t| t.to_string()));
    });
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while got.borrow().is_none() && std::time::Instant::now() < end {
        if !ctx.iteration(false) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    got.take().flatten()
}

/// The first line with an inline style or wikilink, other than `not`.
fn rendered_line(ed: &LiveEditor, not: i32) -> Option<i32> {
    ed.with_model(|m| {
        m.elements
            .iter()
            .filter(|e| matches!(e.kind, ElementKind::WikiLink | ElementKind::Inline))
            .map(|e| e.range.start.line)
            .find(|l| *l != not)
    })
}

/// Copying a rendered line (selected, so revealed) puts its raw Markdown,
/// from the file, on the clipboard.
pub(super) fn copy_rendered_line(ed: &LiveEditor, original: &str, r: &mut Report) {
    let Some(line) = rendered_line(ed, -1) else {
        r.skip("copy", "no wikilink or inline style in this note");
        return;
    };
    let b = ed.buffer().clone();
    ed.place_cursor(Pos::new(0, 0));
    let s = ed.view().iter_at(Pos::new(line, 0));
    let e = ed.view().iter_at(Pos::new(line, i32::MAX));
    b.select_range(&s, &e);
    ed.view().emit_copy_clipboard();
    let got = read_clipboard(ed);
    let want = original_line(original, line);
    r.check(
        "copying a rendered line gives its raw Markdown",
        got.as_deref() == Some(want.as_str()),
        || format!("line {line}: got {got:?}, want {want:?}"),
    );
}

/// Ruling 17: copy takes the raw Markdown even while the selection's
/// markers are still hidden (reveal deferred under a held button, ED-04).
pub(super) fn copy_hidden_markers(ed: &LiveEditor, original: &str, r: &mut Report) {
    let last = ed.buffer().line_count() - 1;
    let Some(line) = rendered_line(ed, last) else {
        r.skip(
            "copy with hidden markers",
            "no wikilink or inline style in this note",
        );
        return;
    };
    let b = ed.buffer().clone();
    ed.place_cursor(Pos::new(last, 0));
    ed.set_pointer_down(true);
    let s = ed.view().iter_at(Pos::new(line, 0));
    let e = ed.view().iter_at(Pos::new(line, i32::MAX));
    b.select_range(&s, &e);
    let hidden = ed.hidden_or_styled_chars(line) > 0;
    ed.view().emit_copy_clipboard();
    ed.set_pointer_down(false);
    let got = read_clipboard(ed);
    let want = original_line(original, line);
    r.check(
        "copying a line whose markers are hidden gives its raw Markdown",
        got.as_deref() == Some(want.as_str()),
        || format!("line {line} (hidden or styled: {hidden}): got {got:?}, want {want:?}"),
    );
}

/// Ruling 17: copying the whole note (hidden front matter included) gives
/// the file's bytes; cutting it all and pasting it back restores the note.
pub(super) fn copy_and_cut_whole_note(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    b.select_range(&b.start_iter(), &b.end_iter());
    ed.view().emit_copy_clipboard();
    let got = read_clipboard(ed);
    r.check(
        "copying the whole note gives the file's text",
        got.as_deref() == Some(original),
        || {
            format!(
                "got {} bytes, want {}",
                got.as_ref().map_or(0, String::len),
                original.len()
            )
        },
    );
    b.select_range(&b.start_iter(), &b.end_iter());
    ed.view().emit_cut_clipboard();
    let emptied = ed.text().is_empty();
    // What another app would paste: GTK pastes its own copies from a rich
    // buffer, hidden text and all, so check the plain text too.
    let cut = read_clipboard(ed);
    ed.reparse_now();
    ed.view().emit_paste_clipboard();
    let ctx = gtk::glib::MainContext::default();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while ed.text().is_empty() && std::time::Instant::now() < end {
        if !ctx.iteration(false) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    let restored = ed.text() == original;
    r.check(
        "cutting the whole note gives the file's text, and pasting it back restores it",
        emptied && cut.as_deref() == Some(original) && restored,
        || {
            format!(
                "emptied {emptied}, clipboard {} bytes, restored {restored} ({} bytes, want {})",
                cut.as_ref().map_or(0, String::len),
                ed.text().len(),
                original.len()
            )
        },
    );
}
