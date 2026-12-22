use crate::dev::harness::{Report, settle};
use crate::editor::LiveEditor;
use burrow_core::markdown::Pos;
use relm4::gtk;
use sourceview5::prelude::*;

/// ED-19: clicking a checkbox changes exactly one character, and one undo
/// restores it.
pub(super) fn checkbox_toggle(ed: &LiveEditor, r: &mut Report) {
    if ed.task_count() == 0 {
        r.skip("checkbox", "no tasks in this note");
        return;
    }
    // A pointer can only click what's on screen.
    ed.scroll_to_nth_task(0);
    settle(ed, r);
    let before = ed.text();
    let hit = ed.click_nth_task(0);
    ed.reparse_now();
    let after = ed.text();
    let diff = before
        .chars()
        .zip(after.chars())
        .filter(|(a, b)| a != b)
        .count();
    r.check(
        "a checkbox click changes exactly one character",
        hit && diff == 1 && before.len() == after.len(),
        || format!("hit {hit}, {diff} characters changed"),
    );
    ed.buffer().undo();
    ed.reparse_now();
    r.check(
        "one undo restores the checkbox",
        ed.text() == before,
        || "the text differs after undo".into(),
    );
}

/// ED-19, ED-23: Ctrl+Enter toggles the task on the cursor's line; and
/// toggles that arrive before the HIGH_IDLE re-parse (a key or click right
/// after an edit) act on the current text, never a stale model's positions.
pub(super) fn stale_task_toggles(ed: &LiveEditor, r: &mut Report) {
    let note = "- [ ] a\n- [x] b\nplain\n";
    let b = ed.buffer().clone();
    ed.load(note);
    ed.place_cursor(Pos::new(0, 7));
    let toggled = ed.ctrl_enter();
    let after = ed.text();
    ed.reparse_now();
    b.undo();
    let undone = ed.text() == note;
    ed.place_cursor(Pos::new(2, 2));
    let plain = !ed.ctrl_enter() && ed.text() == note;
    r.check(
        "Ctrl+Enter toggles the cursor's task, one undo restores it, and a plain line ignores it",
        toggled && after == "- [x] a\n- [x] b\nplain\n" && undone && plain,
        || format!("toggled {toggled}, text {after:?}, undone {undone}, plain line {plain}"),
    );

    // Ctrl with the keypad's Enter or ISO_Enter, through the editor's keys.
    let mut toggled = Vec::new();
    for key in [gtk::gdk::Key::KP_Enter, gtk::gdk::Key::ISO_Enter] {
        ed.load(note);
        ed.place_cursor(Pos::new(0, 7));
        let took = ed.key_press(key, gtk::gdk::ModifierType::CONTROL_MASK);
        toggled.push((took, ed.text()));
    }
    r.check(
        "Ctrl+keypad Enter and Ctrl+ISO_Enter toggle the cursor's task",
        toggled
            .iter()
            .all(|(took, t)| *took && t == "- [x] a\n- [x] b\nplain\n"),
        || format!("{toggled:?}"),
    );

    // A new line above the tasks, then Ctrl+Enter with no re-parse between.
    ed.load(note);
    ed.place_cursor(Pos::new(0, 0));
    b.begin_user_action();
    b.insert_at_cursor("\n");
    b.end_user_action();
    let pending = ed.restyle_pending();
    ed.ctrl_enter();
    let got = ed.text();
    r.check(
        "Ctrl+Enter right after an edit toggles the task now on the cursor's line",
        pending && got == "\n- [x] a\n- [x] b\nplain\n",
        || format!("re-parse pending {pending}, text {got:?}"),
    );

    // Text typed before a task's marker, then a click on its checkbox with
    // no re-parse between: the line is no longer a task.
    let note = "- [ ] a\n- [ ] b\n";
    ed.load(note);
    settle(ed, r);
    let centre = ed.task_centre(1);
    let mut it = ed.view().iter_at(Pos::new(1, 0));
    b.begin_user_action();
    b.insert(&mut it, "zz");
    b.end_user_action();
    let pending = ed.restyle_pending();
    if let Some((x, y)) = centre {
        ed.click_at(x, y);
    }
    let got = ed.text();
    r.check(
        "a checkbox click right after an edit acts on the current text",
        centre.is_some() && pending && got == "- [ ] a\nzz- [ ] b\n",
        || format!("checkbox at {centre:?}, re-parse pending {pending}, text {got:?}"),
    );

    // The last line of defence: a toggle whose position doesn't hold a
    // checkbox symbol changes nothing.
    ed.load("- [ ] a\n");
    let mut it = ed.view().iter_at(Pos::new(0, 0));
    b.begin_user_action();
    b.insert(&mut it, "z");
    b.end_user_action();
    ed.toggle_nth_task(0);
    let got = ed.text();
    r.check(
        "a toggle refuses a position that isn't a checkbox symbol",
        got == "z- [ ] a\n",
        || format!("text {got:?}"),
    );
}

/// G5: overlays far from the viewport aren't shown or hit-testable, and
/// show up (and work) once scrolled to. Also: a toggle keeps the caret.
pub(super) fn far_task_overlays(ed: &LiveEditor, r: &mut Report) {
    let mut text = String::new();
    for i in 0..130 {
        text.push_str(&format!("Paragraph {i}\n\n"));
    }
    text.push_str("- [ ] far task one\n- [ ] far task two\n");
    ed.load(&text);
    settle(ed, r);
    ed.view().vadjustment().unwrap().set_value(0.0);
    settle(ed, r);
    r.check(
        "no task overlay shows for tasks far below the viewport",
        ed.visible_overlays() == 0,
        || format!("{} overlays visible at scroll 0", ed.visible_overlays()),
    );
    r.check(
        "a click at the origin hits no overlay",
        ed.overlay_hit(1.0, 1.0).is_none() && ed.overlay_hit(10.0, 10.0).is_none(),
        || "an overlay answered at the top-left".into(),
    );
    ed.scroll_to_nth_task(0);
    settle(ed, r);
    ed.place_cursor(Pos::new(0, 0));
    settle(ed, r);
    r.check(
        "scrolling to a far task shows its checkbox",
        ed.visible_overlays() >= 1,
        || "no overlay after scrolling".into(),
    );
    let hit = ed.click_nth_task(1);
    r.check(
        "the far checkbox toggles the right task",
        hit && ed
            .text()
            .ends_with("- [ ] far task one\n- [x] far task two\n"),
        || {
            format!(
                "hit {hit}, text tail {:?}",
                &ed.text()[ed.text().len() - 40..]
            )
        },
    );
    // ED-19: the caret keeps its place when it's right before the symbol.
    let Some(sym) = ed.nth_task_symbol(0) else {
        return;
    };
    ed.place_cursor(sym);
    let before = ed.cursor_pos();
    ed.toggle_nth_task(0);
    r.check(
        "toggling a task keeps the caret where it was",
        ed.cursor_pos() == before,
        || format!("caret {:?} became {:?}", before, ed.cursor_pos()),
    );
}
