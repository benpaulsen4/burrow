//! The insert menu's fidelity checks (spec ED-13, board B5, FILE-01,
//! FILE-03), run by `--fidelity` after the callout checks. Keys go through
//! `LiveEditor::key_press`, what the editor's capture-phase key controller
//! does; a key it doesn't take is typed as GTK would, as one undo step.
//!
//! - `/` on a blank line opens the menu with B5's ten items, Heading
//!   selected; `/` after text on its line, in a code block or a read-only
//!   view doesn't.
//! - Typing after the `/` filters it (`/warn` offers Warning Callout);
//!   nothing matching shows "No matches", and Enter then makes a line
//!   break. Backspace over the `/`, a cursor move and a load close it.
//! - Enter (or a click on a row) replaces the `/query` with each item's
//!   block, with blank lines around it, as one undo step that gives the
//!   `/query` back; in the note's line ending; a divider at the top of a
//!   note and under a paragraph. Image… attaches the chosen file there,
//!   as a block like the others.
//! - Esc closes it and leaves the text, changing nothing.
//! - Ctrl+/ opens it at the cursor (over GtkTextView's `select-all`): on a
//!   line with text the block goes on a new line after it; Ctrl+A isn't
//!   the editor's; in a code block or a table it opens nothing.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use crate::editor::attach::AttachTarget;
use burrow_core::attach;
use burrow_core::markdown::Pos;
use relm4::gtk::gdk::{Key, ModifierType as Mods};
use relm4::gtk::{self, gio, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

/// B5's items, in order.
const ITEMS: [&str; 10] = [
    "Heading",
    "Bulleted List",
    "Numbered List",
    "Task List",
    "Quote",
    "Table",
    "Callout",
    "Code Block",
    "Divider",
    "Image…",
];

/// Load `note` with the cursor at `at`, laid out.
fn fresh(ed: &LiveEditor, note: &str, at: Pos) {
    ed.load(note);
    ed.place_cursor(at);
    ed.reparse_now();
    pump(60);
}

/// What GTK's idles would do between two keys.
fn settle(ed: &LiveEditor) {
    ed.reparse_now();
    pump(30);
    ed.flush_insert_menu();
    pump(30);
}

/// Type `text` as the view would: each key to the editor's key controller
/// first, then, if it isn't taken, the character as one undo step.
fn typ(ed: &LiveEditor, text: &str) {
    for ch in text.chars() {
        let key = {
            use gtk::glib::translate::FromGlib;
            // SAFETY: any keyval is a valid `Key`.
            unsafe { Key::from_glib(gtk::gdk::unicode_to_keyval(ch as u32)) }
        };
        if !ed.key_press(key, Mods::empty()) {
            let b = ed.buffer();
            b.begin_user_action();
            b.insert_at_cursor(&ch.to_string());
            b.end_user_action();
        }
        settle(ed);
    }
}

/// Backspace, as the view would if the editor doesn't take it.
fn backspace(ed: &LiveEditor) {
    if !ed.key_press(Key::BackSpace, Mods::empty()) {
        let b = ed.buffer();
        let mut end = b.iter_at_mark(&b.get_insert());
        let mut start = end;
        start.backward_char();
        b.begin_user_action();
        b.delete(&mut start, &mut end);
        b.end_user_action();
    }
    settle(ed);
}

/// A key with no modifiers; true if the editor took it.
fn key(ed: &LiveEditor, k: Key) -> bool {
    let taken = ed.key_press(k, Mods::empty());
    settle(ed);
    taken
}

/// Ctrl+/; true if the editor took it.
fn ctrl_slash(ed: &LiveEditor) -> bool {
    let taken = ed.key_press(Key::slash, Mods::CONTROL_MASK);
    pump(60);
    taken
}

/// The menu's rows and the selected one, `None` when closed.
fn rows(ed: &LiveEditor) -> Option<(Vec<String>, Option<usize>)> {
    ed.insert_menu_rows()
}

fn cursor(ed: &LiveEditor) -> (i32, i32) {
    let p = ed.cursor_pos();
    (p.line, p.col)
}

/// One undo, then the text.
fn undo(ed: &LiveEditor) -> String {
    ed.buffer().undo();
    ed.reparse_now();
    pump(30);
    ed.text()
}

/// Count the buffer's `changed` signals while `f` runs.
fn changes(ed: &LiveEditor, f: impl FnOnce()) -> u32 {
    let n = Rc::new(Cell::new(0));
    let c = n.clone();
    let id = ed.buffer().connect_changed(move |_| c.set(c.get() + 1));
    f();
    ed.buffer().disconnect(id);
    n.get()
}

fn wait_for(ms: u64, done: impl Fn() -> bool) -> bool {
    for _ in 0..ms / 20 {
        if done() {
            return true;
        }
        pump(20);
    }
    done()
}

pub fn run(ed: &LiveEditor, r: &mut Report) {
    opening(ed, r);
    filtering(ed, r);
    each_item(ed, r);
    closing(ed, r);
    keyed(ed, r);
    image(ed, r);
}

fn opening(ed: &LiveEditor, r: &mut Report) {
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/");
    let shown = rows(ed);
    let on_screen = ed.insert_menu_shown();
    let want: Vec<String> = ITEMS.iter().map(|s| s.to_string()).collect();
    r.check(
        "`/` at the start of an empty line opens B5's menu under it: its ten items in order, Heading selected (ED-13)",
        shown == Some((want.clone(), Some(0))) && on_screen && ed.text() == "a\n/\nb\n",
        || format!("{shown:?} on screen {on_screen}, {:?}", ed.text()),
    );
    let taken = key(ed, Key::Return);
    let text = ed.text();
    let at = cursor(ed);
    let closed = rows(ed).is_none() && !ed.insert_menu_shown();
    let undone = undo(ed);
    r.check(
        "Enter replaces the `/` with `## `, a blank line before and after it, the cursor after the marker; one undo gives the `/` back (ED-13)",
        taken && text == "a\n\n## \n\nb\n" && at == (2, 3) && closed && undone == "a\n/\nb\n",
        || format!("taken {taken}: {text:?} at {at:?}, closed {closed}; undone {undone:?}"),
    );

    // `/` mid-sentence, after text, in a code block, read-only: no menu.
    fresh(ed, "a b\n", Pos::new(0, 1));
    typ(ed, "/");
    let mid = rows(ed).is_some();
    fresh(ed, "see\n", Pos::new(0, 3));
    typ(ed, "/");
    let after = rows(ed).is_some();
    fresh(ed, "```\n\n```\n", Pos::new(1, 0));
    typ(ed, "/");
    let code = rows(ed).is_some();
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.view().set_editable(false);
    let ro_slash = ed.key_press(Key::slash, Mods::empty());
    settle(ed);
    let ro = rows(ed).is_some();
    let ro_ctrl = ctrl_slash(ed);
    let ro_ctrl_open = rows(ed).is_some();
    ed.view().set_editable(true);
    r.check(
        "`/` in a sentence, after text, on a blank line in a code block, and in a read-only note opens nothing; Ctrl+/ there opens nothing either (ED-13)",
        !mid && !after && !code && !ro_slash && !ro && ro_ctrl && !ro_ctrl_open,
        || format!("mid {mid}, after {after}, code {code}, read-only {ro_slash}/{ro}, ctrl {ro_ctrl}/{ro_ctrl_open}"),
    );
}

fn filtering(ed: &LiveEditor, r: &mut Report) {
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/warn");
    let shown = rows(ed);
    let taken = key(ed, Key::Return);
    let text = ed.text();
    let picker = ed.callout_picker();
    let undone = undo(ed);
    r.check(
        "typing after `/` filters the menu: `/warn` offers Warning Callout, selected; Enter inserts a Warning callout with no picker, one undo back to `/warn` (ED-13, ED-15)",
        shown == Some((vec!["Warning Callout".into()], Some(0)))
            && taken
            && text == "a\n\n> [!warning] Warning\n> \n\nb\n"
            && picker.is_none()
            && undone == "a\n/warn\nb\n",
        || format!("{shown:?}; taken {taken}: {text:?} picker {picker:?}; undone {undone:?}"),
    );

    // Several match: the best is selected; Backspace widens the filter.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/list");
    let lists = rows(ed);
    typ(ed, "x");
    let none = rows(ed);
    let enter = key(ed, Key::Return);
    let closed = rows(ed).is_none();
    r.check(
        "`/list` shows the three lists, Bulleted selected; with nothing matching the menu shows \"No matches\" and nothing selected, and Enter closes it and goes on (ED-13)",
        lists
            == Some((
                vec![
                    "Bulleted List".into(),
                    "Numbered List".into(),
                    "Task List".into(),
                ],
                Some(0),
            ))
            && none == Some((vec!["No matches".into()], None))
            && !enter
            && closed,
        || format!("{lists:?}; {none:?}; enter taken {enter}, closed {closed}"),
    );
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/listx");
    backspace(ed);
    let back = rows(ed).map(|(r, _)| r.len());
    backspace(ed);
    backspace(ed);
    backspace(ed);
    backspace(ed);
    let all = rows(ed).map(|(r, _)| r.len());
    backspace(ed);
    let gone = rows(ed).is_none() && !ed.insert_menu_shown();
    r.check(
        "Backspace edits the `/query` and the menu follows it; Backspace over the `/` closes it (ED-13)",
        back == Some(3) && all == Some(10) && gone && ed.text() == "a\n\nb\n",
        || format!("{back:?} {all:?} closed {gone}, {:?}", ed.text()),
    );
}

/// Enter on each item in turn (Down to it), from a `/` on a blank line
/// between two paragraphs.
fn each_item(ed: &LiveEditor, r: &mut Report) {
    let want: [(&str, (i32, i32)); 5] = [
        ("a\n\n## \n\nb\n", (2, 3)),
        ("a\n\n- \n\nb\n", (2, 2)),
        ("a\n\n1. \n\nb\n", (2, 3)),
        ("a\n\n- [ ] \n\nb\n", (2, 6)),
        ("a\n\n> \n\nb\n", (2, 2)),
    ];
    let mut bad = Vec::new();
    for (n, (text, at)) in want.iter().enumerate() {
        fresh(ed, "a\n\nb\n", Pos::new(1, 0));
        typ(ed, "/");
        for _ in 0..n {
            key(ed, Key::Down);
        }
        key(ed, Key::Return);
        let got = (ed.text(), cursor(ed));
        let undone = undo(ed);
        if got != (text.to_string(), *at) || undone != "a\n/\nb\n" {
            bad.push(format!("{}: {got:?}, undone {undone:?}", ITEMS[n]));
        }
    }
    r.check(
        "Enter inserts each Text item (Heading, lists, Task List, Quote) in place of the `/`, blank lines around it, the cursor after its marker, one undo step (ED-13)",
        bad.is_empty(),
        || bad.join("; "),
    );

    // Table (Down 5): B6's table, "Column 1" selected.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/");
    for _ in 0..5 {
        key(ed, Key::Down);
    }
    key(ed, Key::Return);
    let table = ed.text();
    let sel = ed
        .buffer()
        .selection_bounds()
        .map(|(s, e)| ed.buffer().text(&s, &e, true).to_string());
    let table_undone = undo(ed);
    // Callout (Down 6, wrapping up from the top: Up 4).
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/");
    for _ in 0..4 {
        key(ed, Key::Up);
    }
    key(ed, Key::Return);
    pump(60);
    let callout = ed.text();
    let picker = ed.callout_picker();
    let callout_undone = undo(ed);
    r.check(
        "Enter on Table inserts B6's table with \"Column 1\" selected; on Callout (Up wraps to it) a Note callout with the type picker open; each one undo step back to the `/` (ED-13, ED-14, ED-15)",
        table.starts_with("a\n\n| Column 1 | Column 2 | Column 3 |\n")
            && table.ends_with("|\n\nb\n")
            && sel.as_deref() == Some("Column 1")
            && table_undone == "a\n/\nb\n"
            && callout == "a\n\n> [!note] Note\n> \n\nb\n"
            && picker.is_some()
            && callout_undone == "a\n/\nb\n",
        || format!("{table:?} {sel:?} {table_undone:?}; {callout:?} {picker:?} {callout_undone:?}"),
    );

    // Code Block (filtered) and Divider (a click on its row).
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/code");
    key(ed, Key::Return);
    let code = (ed.text(), cursor(ed));
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/");
    ed.click_insert_row(8);
    ed.reparse_now();
    let divider = (ed.text(), cursor(ed));
    let divider_undone = undo(ed);
    r.check(
        "Code Block puts an empty fenced block with the cursor on its info string; a click on Divider puts `---` with the cursor on the line after it; one undo step (ED-13)",
        code == ("a\n\n```\n```\n\nb\n".into(), (2, 3))
            && divider == ("a\n\n---\n\n\nb\n".into(), (3, 0))
            && divider_undone == "a\n/\nb\n",
        || format!("{code:?}; {divider:?} {divider_undone:?}"),
    );

    // Blank lines: a divider under a paragraph, at the top of a note; in
    // a CRLF note.
    fresh(ed, "a\n", Pos::new(1, 0));
    typ(ed, "/div");
    key(ed, Key::Return);
    let under = (ed.text(), cursor(ed));
    fresh(ed, "", Pos::new(0, 0));
    typ(ed, "/div");
    key(ed, Key::Return);
    let top = (ed.text(), cursor(ed));
    let front = ed.with_model(|m| m.front_matter.is_none());
    fresh(ed, "a\r\n\r\nb\r\n", Pos::new(1, 0));
    ed.set_newline("\r\n");
    typ(ed, "/div");
    key(ed, Key::Return);
    let crlf = ed.text();
    ed.set_newline("\n");
    r.check(
        "a divider under a paragraph gets a blank line first (no heading underline), at the top of a note too (no front matter); in a CRLF note the block's lines end in CRLF (ED-13, FILE-01)",
        under == ("a\n\n---\n".into(), (3, 0))
            && top == ("\n---\n".into(), (2, 0))
            && front
            && crlf == "a\r\n\r\n---\r\n\r\n\r\nb\r\n",
        || format!("{under:?}; {top:?} front matter none {front}; {crlf:?}"),
    );
}

fn closing(ed: &LiveEditor, r: &mut Report) {
    // Esc leaves the typed text and changes nothing.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/ta");
    let mut taken = false;
    let n = changes(ed, || taken = key(ed, Key::Escape));
    let closed = rows(ed).is_none() && !ed.insert_menu_shown();
    // Typing on after Esc doesn't bring it back.
    typ(ed, "b");
    let stays = rows(ed).is_none();
    r.check(
        "Esc closes the menu and leaves `/ta` as typed, with no change; typing on doesn't reopen it (ED-13, FILE-03)",
        taken && n == 0 && closed && stays && ed.text() == "a\n/tab\nb\n",
        || format!("taken {taken}, {n} changes, closed {closed}, stays {stays}, {:?}", ed.text()),
    );

    // A cursor move off the `/query`, and a load, close it.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/he");
    ed.place_cursor(Pos::new(0, 0));
    settle(ed);
    let moved = rows(ed).is_none();
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/he");
    ed.load("a\n/he\nb\n");
    ed.place_cursor(Pos::new(1, 3));
    settle(ed);
    let loaded = rows(ed).is_none();
    // A key that isn't the menu's goes on to the text: Left keeps it open
    // while the cursor is still after the `/`.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/he");
    let left = key(ed, Key::Left);
    ed.place_cursor(Pos::new(1, 2));
    settle(ed);
    let open = rows(ed).is_some();
    r.check(
        "moving the cursor off the `/query` or loading closes the menu; a key it doesn't use goes on, and it stays open while the cursor is after the `/` (ED-13)",
        moved && loaded && !left && open,
        || format!("moved {moved}, loaded {loaded}, left taken {left}, open {open}"),
    );
}

fn keyed(ed: &LiveEditor, r: &mut Report) {
    // Ctrl+/ on a line with text: the block after it.
    fresh(ed, "a\nb\n", Pos::new(0, 1));
    let taken = ctrl_slash(ed);
    let shown = rows(ed);
    let on_screen = ed.insert_menu_shown();
    let unchanged = ed.text() == "a\nb\n";
    let enter = key(ed, Key::Return);
    let text = ed.text();
    let at = cursor(ed);
    let undone = undo(ed);
    let want: Vec<String> = ITEMS.iter().map(|s| s.to_string()).collect();
    r.check(
        "Ctrl+/ on a line with text opens the menu there, changing nothing; Enter puts the heading on a new line after it, blank lines around it; one undo (ED-13, §14)",
        taken
            && shown == Some((want, Some(0)))
            && on_screen
            && unchanged
            && enter
            && text == "a\n\n## \n\nb\n"
            && at == (2, 3)
            && undone == "a\nb\n",
        || format!("taken {taken} {shown:?} on screen {on_screen} unchanged {unchanged}; enter {enter}: {text:?} {at:?}; undone {undone:?}"),
    );

    // Esc, and any other key, close it with no change; Ctrl+/ isn't
    // select-all, Ctrl+A isn't the editor's.
    fresh(ed, "a\nb\n", Pos::new(0, 1));
    let mut esc = false;
    let n = changes(ed, || {
        ctrl_slash(ed);
        esc = key(ed, Key::Escape);
    });
    let esc_closed = rows(ed).is_none();
    ctrl_slash(ed);
    let letter = ed.key_press(Key::x, Mods::empty());
    let letter_closed = rows(ed).is_none();
    let ctrl_a = ed.key_press(Key::a, Mods::CONTROL_MASK);
    let divide = ed.key_press(Key::KP_Divide, Mods::CONTROL_MASK);
    pump(60);
    let divide_open = rows(ed).is_some();
    key(ed, Key::Escape);
    r.check(
        "after Ctrl+/, Esc closes the menu with no change at all, and any other key closes it and goes on; the editor takes Ctrl+/ and Ctrl+KP_Divide (which opens it too) and leaves Ctrl+A to GTK's select-all (ED-13, FILE-03, §14; that real keys select all is the container run's)",
        esc && n == 0 && esc_closed && !letter && letter_closed && !ctrl_a && divide && divide_open,
        || format!("esc {esc}, {n} changes, closed {esc_closed}; letter {letter} closed {letter_closed}; ctrl+a taken {ctrl_a}; divide {divide} open {divide_open}"),
    );

    // A `/` that never reaches the text (an input method that doesn't
    // commit it) leaves a session waiting, not shown: Ctrl+/ then opens
    // the menu at once.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.key_press(Key::slash, Mods::empty());
    settle(ed);
    let waiting = rows(ed).is_some() && !ed.insert_menu_shown();
    let once = ctrl_slash(ed) && ed.insert_menu_shown() && rows(ed).is_some();
    key(ed, Key::Escape);
    r.check(
        "with a `/` session still waiting for its `/`, one Ctrl+/ opens the menu (ED-13)",
        waiting && once,
        || format!("waiting {waiting}, opened at once {once}"),
    );

    // Where no block can go: a code block, a table.
    fresh(ed, "```\ncode\n```\n", Pos::new(1, 2));
    let code = ctrl_slash(ed);
    let code_open = rows(ed).is_some();
    fresh(ed, "| a | b |\n|---|---|\n| 1 | 2 |\n", Pos::new(2, 2));
    let table = ctrl_slash(ed);
    let table_open = rows(ed).is_some();
    ed.key_press(Key::Escape, Mods::empty());
    r.check(
        "Ctrl+/ in a code block or a table is taken but opens nothing (ED-13)",
        code && !code_open && table && !table_open,
        || format!("code {code}/{code_open}, table {table}/{table_open}"),
    );

    // LiveEditor::open_insert_menu, Insert…'s way in.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    let opened = ed.open_insert_menu();
    pump(60);
    let shown = ed.insert_menu_shown();
    let focused = ed.view().is_focus();
    key(ed, Key::Escape);
    let closed = rows(ed).is_none();
    r.check(
        "Insert… (`open_insert_menu`) opens the menu at the cursor, the editor focused, and Esc closes it (ED-13)",
        opened && shown && focused && closed,
        || format!("opened {opened}, shown {shown}, focused {focused}, closed {closed}"),
    );
}

/// Image…: the chosen file is attached in place of the `/query` (ED-18),
/// as one undo step.
fn image(ed: &LiveEditor, r: &mut Report) {
    let tmp = std::env::temp_dir().join(format!("burrow-insert-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let vault = tmp.join("vault");
    let outside = tmp.join("outside");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let pic = outside.join("pic.png");
    std::fs::write(&pic, b"not really a png").unwrap();
    let note = vault.join("n.md");
    let t = AttachTarget {
        vault: vault.clone(),
        note: note.clone(),
        folder: attach::folder_for(&vault, &note, "attachments", None),
    };
    ed.set_attach_target(Box::new(move || Some(t.clone())));
    let doc = outside.join("doc.pdf");
    std::fs::write(&doc, b"%PDF-1.4").unwrap();
    // From `/` on the blank line between two paragraphs: the link is a
    // block, with blank lines around it, as every menu item (§20).
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.set_insert_picks(vec![gio::File::for_path(&pic)]);
    typ(ed, "/ima");
    let taken = key(ed, Key::Return);
    let changed = wait_for(3000, || !ed.text().contains("/ima"));
    let text = ed.text();
    let at = cursor(ed);
    let copied = vault.join("attachments/pic.png").exists();
    let undone = undo(ed);
    // From Ctrl+/ on a line with text (Up wraps to Image…): after it.
    // (The copy is cleared first, or it would be named "pic 1.png".)
    let _ = std::fs::remove_dir_all(vault.join("attachments"));
    fresh(ed, "a\nb\n", Pos::new(0, 1));
    ed.set_insert_picks(vec![gio::File::for_path(&pic)]);
    ctrl_slash(ed);
    key(ed, Key::Up);
    key(ed, Key::Return);
    wait_for(3000, || ed.text() != "a\nb\n");
    let keyed = ed.text();
    // A file that isn't an image (All Files) is placed the same way.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.set_insert_picks(vec![gio::File::for_path(&doc)]);
    typ(ed, "/ima");
    key(ed, Key::Return);
    wait_for(3000, || !ed.text().contains("/ima"));
    let other = ed.text();
    // The note is reloaded from disk (VLT-08) before the copy is done: the
    // image goes in at the cursor, placed as a fresh drop there would be,
    // and nothing is deleted (§20, final review C2).
    let _ = std::fs::remove_dir_all(vault.join("attachments"));
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.set_insert_picks(vec![gio::File::for_path(&pic)]);
    typ(ed, "/ima");
    // No `key`: its pumping would let the copy finish first.
    ed.key_press(Key::Return, Mods::empty());
    ed.reload_keeping_position("x\ny\n");
    wait_for(3000, || ed.text() != "x\ny\n");
    let raced = ed.text();
    ed.set_attach_target(Box::new(|| None));
    let _ = std::fs::remove_dir_all(&tmp);
    r.check(
        "Image… attaches the chosen file (copied into the attachments folder) in place of the `/query` as a block with blank lines around it, the cursor after it, one undo step back to the `/query`; from Ctrl+/ on a line with text it goes after the line; a file that isn't an image is placed the same way (ED-13, ED-18, §20)",
        taken
            && changed
            && text == "a\n\n![](<attachments/pic.png>)\n\nb\n"
            && at == (2, 26)
            && copied
            && undone == "a\n/ima\nb\n"
            && keyed == "a\n\n![](<attachments/pic.png>)\n\nb\n"
            && other == "a\n\n[doc.pdf](<attachments/doc.pdf>)\n\nb\n",
        || format!("taken {taken}, changed {changed}: {text:?} at {at:?} copied {copied}; undone {undone:?}; keyed {keyed:?}; other {other:?}"),
    );
    r.check(
        "Image… that finishes after a reload goes in at the cursor, placed as a fresh drop, deleting nothing (§20)",
        raced == "x\ny\n![](<attachments/pic.png>)\n",
        || format!("{raced:?}"),
    );
}
