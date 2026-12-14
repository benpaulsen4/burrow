use crate::dev::harness::{Report, settle, type_text};
use crate::editor::LiveEditor;
use burrow_core::markdown::Pos;
use sourceview5::prelude::*;

/// ED-05: the cursor stays out of hidden front matter, and Backspace at
/// the first body character can't delete into it.
pub(super) fn front_matter_guard(ed: &LiveEditor, original: &str, r: &mut Report) {
    let Some(fm) = ed.with_model(|m| m.front_matter) else {
        r.skip("front matter", "this note has none");
        return;
    };
    let body = ed.first_body_pos();
    // Worked out from the text, not the model the editor placed it from:
    // the line after the closing `---`.
    let after_fence = original
        .split_inclusive('\n')
        .enumerate()
        .skip(1)
        .find(|(_, l)| l.trim_end() == "---")
        .map(|(i, _)| Pos::new(i as i32 + 1, 0));
    r.check(
        "opening puts the cursor at the first body position",
        ed.cursor_pos() == body && after_fence == Some(body),
        || {
            format!(
                "cursor at {:?}, model says the body starts at {body:?}, the text says {after_fence:?}",
                ed.cursor_pos()
            )
        },
    );
    let inside = (fm.start.line..fm.end.line).all(|l| {
        ed.place_cursor(Pos::new(l, 1));
        ed.cursor_pos() == body
    });
    r.check(
        "the cursor never rests in hidden front matter",
        inside,
        || "a cursor placed inside stayed there".into(),
    );
    ed.place_cursor(body);
    ed.view().emit_backspace();
    r.check(
        "Backspace at the first body character is refused",
        ed.text() == original,
        || "the front matter changed".into(),
    );
    let b = ed.buffer().clone();
    b.select_range(&b.start_iter(), &b.end_iter());
    b.delete_selection(true, true);
    let emptied = ed.text().is_empty();
    b.undo();
    r.check(
        "deleting a selection that covers the front matter is allowed",
        emptied && ed.text() == original,
        || format!("emptied {emptied}, restored {}", ed.text() == original),
    );
}

/// ED-05: the guard holds while a re-parse is pending. Type at the first
/// body character, then Backspace twice with no re-parse between: the
/// second must not join the body to the closing fence.
pub(super) fn front_matter_guard_pending(ed: &LiveEditor, original: &str, r: &mut Report) {
    if ed.with_model(|m| m.front_matter).is_none() {
        r.skip("front matter while pending", "this note has none");
        return;
    }
    let b = ed.buffer().clone();
    ed.place_cursor(ed.first_body_pos());
    b.begin_user_action();
    b.insert_at_cursor("a");
    b.end_user_action();
    let pending = ed.restyle_pending();
    ed.view().emit_backspace();
    ed.view().emit_backspace();
    r.check(
        "Backspace into front matter is refused while a re-parse is pending",
        pending && ed.text() == original,
        || {
            let t = ed.text();
            let l = ed.first_body_pos().line as usize;
            let near: Vec<&str> = t.lines().skip(l.saturating_sub(2)).take(3).collect();
            format!("re-parse pending {pending}; the lines near the body start are now {near:?}")
        },
    );
}

/// PROP-06, §20: front matter that isn't valid YAML stays visible, and the
/// user can fix it by typing. It stays open while the cursor is inside it,
/// and ED-05 hides it once the cursor has left.
pub(super) fn invalid_front_matter(ed: &LiveEditor, r: &mut Report) {
    ed.load("---\nkey: [open\n---\nBody\n");
    r.check(
        "invalid front matter isn't hidden",
        ed.with_model(|m| m.front_matter).is_none()
            && (0..3).all(|l| ed.hidden_or_styled_chars(l) == 0),
        || "a line of the block carries a hiding tag".into(),
    );
    // No block, a warning after the opening `---`, in
    // both modes, and nothing added to the text.
    settle(ed, r);
    let shown = ed.front_warning_shown();
    ed.set_raw(true);
    settle(ed, r);
    let raw = ed.front_warning_shown();
    ed.set_raw(false);
    settle(ed, r);
    r.check(
        "invalid front matter has a warning after its opening line",
        shown && raw && ed.text() == "---\nkey: [open\n---\nBody\n",
        || format!("shown {shown}, in raw mode {raw}, text {:?}", ed.text()),
    );
    ed.load("---\n- a\n- b\n---\nBody\n");
    settle(ed, r);
    r.check(
        "front matter that isn't a map has the warning too",
        ed.front_warning_shown() && ed.with_model(|m| m.front_matter).is_none(),
        || "no warning, or the block is hidden".into(),
    );
    ed.load("---\nkey: [open\n---\nBody\n");
    let inside = Pos::new(1, 6);
    ed.place_cursor(inside);
    r.check(
        "the cursor can rest in invalid front matter",
        ed.cursor_pos() == inside,
        || format!("placed at {inside:?}, now at {:?}", ed.cursor_pos()),
    );

    // The closing bracket makes it valid; the next character stays beside it.
    ed.load("---\nkey: [open\nb: 1\n---\nBody\n");
    ed.place_cursor(Pos::new(1, 10));
    type_text(ed, "]");
    settle(ed, r);
    type_text(ed, "x");
    settle(ed, r);
    r.check(
        "typing on after the block turns valid stays in the block",
        ed.text() == "---\nkey: [open]x\nb: 1\n---\nBody\n" && ed.cursor_pos() == Pos::new(1, 12),
        || format!("text {:?}, cursor {:?}", ed.text(), ed.cursor_pos()),
    );

    // Replacing a selection deletes first, which alone makes the block valid.
    ed.load("---\nkey: [a\n---\nBody\n");
    let b = ed.buffer().clone();
    b.select_range(
        &ed.view().iter_at(Pos::new(1, 5)),
        &ed.view().iter_at(Pos::new(1, 6)),
    );
    b.begin_user_action();
    b.delete_selection(true, true);
    b.insert_at_cursor("x");
    b.end_user_action();
    settle(ed, r);
    r.check(
        "replacing a selection in invalid front matter stays in the block",
        ed.text() == "---\nkey: xa\n---\nBody\n" && ed.cursor_pos() == Pos::new(1, 6),
        || format!("text {:?}, cursor {:?}", ed.text(), ed.cursor_pos()),
    );

    // Backspace makes it valid, and the next Backspace still works.
    ed.load("---\nkey: [ab\n---\nBody\n");
    ed.place_cursor(inside);
    ed.view().emit_backspace();
    ed.view().emit_backspace();
    settle(ed, r);
    r.check(
        "Backspace keeps working as the block turns valid",
        ed.text() == "---\nkey:ab\n---\nBody\n" && ed.cursor_pos() == Pos::new(1, 4),
        || format!("text {:?}, cursor {:?}", ed.text(), ed.cursor_pos()),
    );

    // Valid, with the cursor inside: open. Leaving hides it.
    ed.load("---\nkey: [a\n---\nBody\n");
    ed.place_cursor(inside);
    ed.view().emit_backspace();
    settle(ed, r);
    r.check(
        "valid front matter stays open while the cursor is inside it",
        ed.with_model(|m| m.front_matter).is_none() && ed.cursor_pos() == Pos::new(1, 5),
        || format!("cursor {:?}", ed.cursor_pos()),
    );
    ed.place_cursor(Pos::new(3, 2));
    settle(ed, r);
    r.check(
        "front matter that became valid is hidden once the cursor leaves",
        ed.with_model(|m| m.front_matter).is_some()
            && ed.hidden_or_styled_chars(1) > 0
            && ed.cursor_pos() == Pos::new(3, 2)
            && !ed.front_warning_shown(),
        || format!("cursor {:?}", ed.cursor_pos()),
    );

    // A block typed from nothing is open until the cursor leaves it too.
    ed.load("---\nkey: v\n\nBody\n");
    ed.place_cursor(Pos::new(2, 0));
    type_text(ed, "---");
    settle(ed, r);
    r.check(
        "a block being typed stays open while the cursor is inside it",
        ed.with_model(|m| m.front_matter).is_none() && ed.cursor_pos() == Pos::new(2, 3),
        || format!("cursor {:?}", ed.cursor_pos()),
    );
    ed.place_cursor(Pos::new(3, 1));
    settle(ed, r);
    r.check(
        "a typed block is hidden once the cursor leaves",
        ed.with_model(|m| m.front_matter).is_some(),
        || "the model has no front matter".into(),
    );
}

/// ED-05: undo and redo pass the guard. Edit the YAML in raw mode, switch
/// raw off, then undo: the buffer must return to the original.
pub(super) fn undo_front_matter_edit(ed: &LiveEditor, original: &str, r: &mut Report) {
    let Some(fm) = ed.with_model(|m| m.front_matter) else {
        r.skip("undo in front matter", "this note has none");
        return;
    };
    let b = ed.buffer().clone();
    ed.set_raw(true);
    let mut it = ed.view().iter_at(Pos::new(fm.start.line + 1, 1));
    b.begin_user_action();
    b.insert(&mut it, "X");
    b.end_user_action();
    let edited = ed.text();
    ed.reparse_now();
    ed.set_raw(false);
    b.undo();
    let undone = ed.text() == original;
    b.redo();
    let redone = ed.text() == edited;
    b.undo();
    r.check(
        "undo and redo pass the guard after a raw-mode front matter edit",
        undone && redone && edited != original,
        || format!("undone {undone}, redone {redone}"),
    );
    // The undo put the cursor in the (hidden) front matter: once the main
    // loop has run the re-parse, it must be back in the body, so typing
    // can't edit hidden text.
    settle(ed, r);
    let body = ed.first_body_pos();
    let cursor = ed.cursor_pos();
    b.begin_user_action();
    b.insert_at_cursor("Q");
    b.end_user_action();
    ed.reparse_now();
    let head = |t: &str| -> String { t.split_inclusive('\n').take(body.line as usize).collect() };
    let kept = head(&ed.text()) == head(original);
    r.check(
        "after that undo the cursor leaves the front matter, and typing lands in the body",
        cursor >= body && kept,
        || format!("cursor {cursor:?}, body starts at {body:?}, front matter kept {kept}"),
    );
    // Switching Show Markdown Syntax off with the cursor in the front
    // matter (it was being edited) moves the cursor to the body too.
    ed.load(original);
    ed.set_raw(true);
    ed.place_cursor(Pos::new(fm.start.line + 1, 1));
    let was_inside = ed.cursor_pos() < body;
    ed.set_raw(false);
    let cursor = ed.cursor_pos();
    r.check(
        "switching raw mode off moves the cursor out of the front matter",
        was_inside && cursor >= body,
        || format!("placed inside {was_inside}, cursor {cursor:?}, body starts at {body:?}"),
    );
}
