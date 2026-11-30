//! Callout insertion and the Callout Type picker's fidelity checks (spec
//! ED-15, board B7, FILE-03), run by `--fidelity` after the table checks.
//! Keys go through `LiveEditor::key_press`, what the editor's capture-phase
//! key controller does; clicks through `LiveEditor::click_at`, what its
//! click gesture does. The insert menu's entry is
//! `LiveEditor::insert_callout`.
//!
//! - Inserting puts `> [!note] Note` and `> ` on a blank line, or after a
//!   line with text, with blank lines around it, "Note" selected and the
//!   picker open with Note; in the note's line ending. Up and Down choose
//!   (wrapping), Enter applies (the default title follows the type and
//!   stays selected; the choice is an undo step of its own), a click on a
//!   row applies,
//!   Esc keeps Note, and any other key closes the picker and goes on.
//!   `insert_callout(Some(kind))` inserts that type with no picker.
//! - A click on a callout's icon (and Ctrl+Enter on its first line, ED-23)
//!   reopens the picker with the callout's type selected. Choosing another
//!   rewrites only the `[!type]` text (and a default title), as one undo
//!   step; choosing the same type, Esc, a cursor move or a load changes
//!   nothing (FILE-03). A type that isn't one of the four selects Note and
//!   is rewritten only when a type is chosen. A press beside the icon is
//!   the text's.
//! - A read-only view inserts nothing and opens no picker.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use burrow_core::markdown::{CalloutKind, Pos};
use relm4::gtk::gdk::{Key, ModifierType as Mods};
use relm4::gtk::{self, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

/// The callout B7 inserts.
const NEW: &str = "> [!note] Note\n> ";

/// Load `note` with the cursor at `at`, laid out.
fn fresh(ed: &LiveEditor, note: &str, at: Pos) {
    ed.load(note);
    ed.place_cursor(at);
    ed.reparse_now();
    pump(60);
}

/// The selection as (line, start column, end column), or the cursor's.
fn selection(ed: &LiveEditor) -> (i32, i32, i32) {
    let b = ed.buffer();
    let (s, e) = b.selection_bounds().unwrap_or_else(|| {
        (
            b.iter_at_mark(&b.get_insert()),
            b.iter_at_mark(&b.get_insert()),
        )
    });
    (s.line(), s.line_index(), e.line_index())
}

/// A key with no modifiers, as the key controller gets it.
fn key(ed: &LiveEditor, k: Key) -> bool {
    let taken = ed.key_press(k, Mods::empty());
    ed.reparse_now();
    taken
}

/// Count the buffer's `changed` signals until the returned guard goes.
struct Changes {
    n: Rc<Cell<u32>>,
    buffer: sourceview5::Buffer,
    id: Option<gtk::glib::SignalHandlerId>,
}

impl Changes {
    fn watch(ed: &LiveEditor) -> Self {
        let n = Rc::new(Cell::new(0));
        let c = n.clone();
        let id = ed.buffer().connect_changed(move |_| c.set(c.get() + 1));
        Self {
            n,
            buffer: ed.buffer().clone(),
            id: Some(id),
        }
    }

    fn count(&self) -> u32 {
        self.n.get()
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.buffer.disconnect(id);
        }
    }
}

/// One undo, then the text.
fn undo(ed: &LiveEditor) -> String {
    ed.buffer().undo();
    ed.reparse_now();
    pump(30);
    ed.text()
}

/// Click the icon of the callout starting on `line`. False if it isn't
/// drawn or the click missed it.
fn click_icon(ed: &LiveEditor, line: i32) -> bool {
    let hit = ed
        .callout_icon_centre(line)
        .is_some_and(|(x, y)| ed.click_at(x, y));
    pump(60);
    hit
}

pub fn run(ed: &LiveEditor, r: &mut Report) {
    insert(ed, r);
    at_the_bottom(ed, r);
    picker_keys(ed, r);
    reopen(ed, r);
    keyboard_and_limits(ed, r);
}

fn insert(ed: &LiveEditor, r: &mut Report) {
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_callout(None);
    pump(150);
    let text = ed.text();
    let sel = selection(ed);
    let open = ed.callout_picker();
    let shown = ed.callout_picker_shown();
    let hint = ed.callout_picker_esc_hint();
    let undone = undo(ed) == "a\n\nb\n";
    r.check(
        "insert_callout puts B7's callout on a blank line, blank lines around it, \"Note\" selected, the picker open on Note with \"Keep Note\", one undo (ED-15, ED-13)",
        text == format!("a\n\n{NEW}\n\nb\n")
            && sel == (2, 10, 14)
            && open == Some(CalloutKind::Note)
            && shown
            && hint == "Keep Note"
            && undone,
        || format!("{text:?}, selection {sel:?}, picker {open:?} shown {shown} {hint:?}, undone {undone}"),
    );

    // After a line with text, in a CRLF note; and a given type, no picker.
    fresh(ed, "a\r\nb\r\n", Pos::new(0, 1));
    ed.set_newline("\r\n");
    ed.insert_callout(None);
    let crlf = ed.text();
    fresh(ed, "a\n", Pos::new(1, 0));
    ed.insert_callout(Some(CalloutKind::Warning));
    pump(60);
    let warn = ed.text();
    let warn_sel = selection(ed);
    let warn_picker = ed.callout_picker();
    let warn_undone = undo(ed) == "a\n";
    r.check(
        "insert_callout after a line with text goes on a new line after it in the note's line ending; Some(Warning) inserts a Warning callout, title selected, no picker (ED-15, ED-13, FILE-01)",
        crlf == "a\r\n\r\n> [!note] Note\r\n> \r\n\r\nb\r\n"
            && warn == "a\n\n> [!warning] Warning\n> "
            && warn_sel == (2, 13, 20)
            && warn_picker.is_none()
            && warn_undone,
        || format!("{crlf:?}; {warn:?} {warn_sel:?} {warn_picker:?} undone {warn_undone}"),
    );
}

/// Inserted on the last line in view of a scrolled note, the picker still
/// shows: the position pass may run before GTK applies the scroll to the
/// new lines, and it hides the picker then rather than closing it. Scrolled
/// out of view it hides, and a key then closes it and goes on.
fn at_the_bottom(ed: &LiveEditor, r: &mut Report) {
    let note: String = (0..300).map(|n| format!("Paragraph {n}.\n\n")).collect();
    ed.load(&note);
    ed.reparse_now();
    ed.view().scroll_to_pos(Pos::new(200, 0), 0.0);
    pump(300);
    let last = ed.view().visible_lines().1;
    ed.place_cursor(Pos::new(last, 0));
    pump(60);
    ed.insert_callout(None);
    pump(400);
    let open = ed.callout_picker();
    let shown = ed.callout_picker_shown();
    ed.view().scroll_to_pos(Pos::new(0, 0), 0.0);
    pump(300);
    let hidden = !ed.callout_picker_shown() && ed.callout_picker().is_some();
    let taken = ed.key_press(Key::Down, Mods::empty());
    let closed = ed.callout_picker().is_none();
    r.check(
        "inserted on the last line in view of a scrolled note, the picker shows; scrolled away it hides, and a key then closes it and goes on (ED-15)",
        open == Some(CalloutKind::Note) && shown && hidden && !taken && closed,
        || format!("line {last}: {open:?} shown {shown}; hidden {hidden}, key taken {taken}, closed {closed}"),
    );
}

fn picker_keys(ed: &LiveEditor, r: &mut Report) {
    // Down, Down, Enter: a Warning callout, one undo step with the insert.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_callout(None);
    pump(60);
    let taken = key(ed, Key::Down) && key(ed, Key::Down);
    let chosen = ed.callout_picker();
    let applied = key(ed, Key::Return);
    pump(30);
    let text = ed.text();
    let sel = selection(ed);
    let closed = ed.callout_picker().is_none() && !ed.callout_picker_shown();
    let undone = undo(ed);
    let twice = undo(ed);
    r.check(
        "the picker's Down, Down, Enter make the new callout a Warning titled \"Warning\" (selected); one undo takes the choice back, another the insertion (ED-15)",
        taken
            && chosen == Some(CalloutKind::Warning)
            && applied
            && text == "a\n\n> [!warning] Warning\n> \n\nb\n"
            && sel == (2, 13, 20)
            && closed
            && undone == format!("a\n\n{NEW}\n\nb\n")
            && twice == "a\n\nb\n",
        || format!("taken {taken} {chosen:?} {applied}: {text:?} {sel:?} closed {closed}; undone {undone:?} {twice:?}"),
    );

    // Up wraps from Note to Danger; a click on a row applies it.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_callout(None);
    pump(60);
    key(ed, Key::Up);
    let wrapped = ed.callout_picker();
    ed.click_callout_row(CalloutKind::Tip);
    ed.reparse_now();
    let clicked = ed.text();
    r.check(
        "Up wraps from Note to Danger, and a click on a row applies it (ED-15)",
        wrapped == Some(CalloutKind::Danger)
            && clicked == "a\n\n> [!tip] Tip\n> \n\nb\n"
            && ed.callout_picker().is_none(),
        || format!("{wrapped:?}; {clicked:?}"),
    );

    // Esc keeps Note and changes nothing.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_callout(None);
    pump(60);
    let before = ed.text();
    let changes = Changes::watch(ed);
    key(ed, Key::Down);
    let esc = key(ed, Key::Escape);
    pump(30);
    let n = changes.count();
    drop(changes);
    let sel = selection(ed);
    r.check(
        "Esc keeps Note: the text and the selected title stay, no change at all (ED-15, FILE-03)",
        esc && n == 0
            && ed.text() == before
            && sel == (2, 10, 14)
            && ed.callout_picker().is_none()
            && !ed.callout_picker_shown(),
        || format!("taken {esc}, {n} changes, selection {sel:?}"),
    );

    // Any other key closes the picker and goes on to the text.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_callout(None);
    pump(60);
    let shift = ed.key_press(Key::Shift_L, Mods::empty());
    let still = ed.callout_picker();
    let letter = ed.key_press(Key::x, Mods::empty());
    let closed = ed.callout_picker().is_none();
    r.check(
        "a modifier leaves the picker open; any other key closes it and goes on to the text (ED-15)",
        !shift && still == Some(CalloutKind::Note) && !letter && closed,
        || format!("shift taken {shift}, {still:?}; letter taken {letter}, closed {closed}"),
    );
}

fn reopen(ed: &LiveEditor, r: &mut Report) {
    const NOTE: &str = "> [!tip] Remember\n> body\n\nafter\n";
    // A click on the icon: Tip selected; Down, Enter makes it a Warning,
    // keeping the title; the cursor stays where it was; one undo.
    fresh(ed, NOTE, Pos::new(3, 2));
    let hit = click_icon(ed, 0);
    let open = ed.callout_picker();
    let shown = ed.callout_picker_shown();
    let hint = ed.callout_picker_esc_hint();
    key(ed, Key::Down);
    key(ed, Key::Return);
    let text = ed.text();
    let cursor = ed.cursor_pos();
    let undone = undo(ed);
    r.check(
        "a click on a callout's icon reopens the picker on its type; Warning rewrites only [!tip], keeping the title and the cursor, one undo (ED-15)",
        hit && open == Some(CalloutKind::Tip)
            && shown
            && hint == "Keep Tip"
            && text == "> [!warning] Remember\n> body\n\nafter\n"
            && cursor == Pos::new(3, 2)
            && undone == NOTE,
        || format!("hit {hit} {open:?} shown {shown} {hint:?}: {text:?} {cursor:?}; undone {undone:?}"),
    );

    // The same type, Esc, and a cursor move change nothing.
    fresh(ed, NOTE, Pos::new(3, 2));
    let changes = Changes::watch(ed);
    let a = click_icon(ed, 0) && key(ed, Key::Return);
    let b = click_icon(ed, 0);
    ed.click_callout_row(CalloutKind::Tip);
    let c = click_icon(ed, 0) && key(ed, Key::Escape);
    let d = click_icon(ed, 0);
    ed.place_cursor(Pos::new(3, 0));
    let moved_closed = ed.callout_picker().is_none();
    let n = changes.count();
    drop(changes);
    let e = click_icon(ed, 0);
    ed.load(NOTE);
    let load_closed = ed.callout_picker().is_none();
    r.check(
        "choosing the callout's own type (Enter or a click), Esc or a cursor move change nothing; a load closes the picker (ED-15, FILE-03)",
        a && b && c && d && e && moved_closed && load_closed && n == 0,
        || format!("{a} {b} {c} {d} {e}, closed {moved_closed} {load_closed}, {n} changes"),
    );

    // A default title follows the type; an alias written as the title too.
    fresh(ed, "> [!tip] Tip\n\n> [!info] Info\n\nx\n", Pos::new(4, 0));
    click_icon(ed, 0);
    key(ed, Key::Down);
    key(ed, Key::Down);
    key(ed, Key::Return);
    click_icon(ed, 2);
    key(ed, Key::Down);
    key(ed, Key::Return);
    let text = ed.text();
    r.check(
        "a callout's default title follows its new type ([!tip] Tip → [!danger] Danger; [!info] Info → [!tip] Tip) (ED-15)",
        text == "> [!danger] Danger\n\n> [!tip] Tip\n\nx\n",
        || format!("{text:?}"),
    );

    // A type that isn't one of the four: Note selected, kept unless chosen.
    fresh(ed, "> [!abstract] Sum\n\nx\n", Pos::new(2, 0));
    let changes = Changes::watch(ed);
    click_icon(ed, 0);
    let open = ed.callout_picker();
    let hint = ed.callout_picker_esc_hint();
    key(ed, Key::Escape);
    let kept = changes.count() == 0;
    drop(changes);
    click_icon(ed, 0);
    key(ed, Key::Return);
    let text = ed.text();
    r.check(
        "an unknown type's icon lists the four with Note selected and \"Close\"; Esc keeps it, choosing Note writes [!note] (ED-15, FILE-03)",
        open == Some(CalloutKind::Note) && hint == "Close" && kept && text == "> [!note] Sum\n\nx\n",
        || format!("{open:?} {hint:?} kept {kept}: {text:?}"),
    );

    // A press beside the icon, on the title, is the text's (§6.1 G1/G2: no
    // GTK position look-up, hidden markers on the line).
    fresh(ed, NOTE, Pos::new(3, 0));
    let beside = ed
        .callout_icon_centre(0)
        .map(|(x, y)| ed.click_at(x + 30.0, y));
    pump(30);
    r.check(
        "a press beside a callout's icon, on its title, isn't the icon's (ED-15, §6.1 G2)",
        beside == Some(false) && ed.callout_picker().is_none(),
        || format!("{beside:?}"),
    );
}

fn keyboard_and_limits(ed: &LiveEditor, r: &mut Report) {
    // ED-23: Ctrl+Enter on a callout's first line opens the picker; on its
    // body it does nothing; in a list item it rewrites the callout's own
    // type.
    fresh(ed, "> [!warning] W\n> body\n", Pos::new(0, 14));
    let first = ed.key_press(Key::Return, Mods::CONTROL_MASK);
    pump(60);
    let open = ed.callout_picker();
    key(ed, Key::Escape);
    ed.place_cursor(Pos::new(1, 3));
    let body = ed.key_press(Key::Return, Mods::CONTROL_MASK);
    let body_open = ed.callout_picker();
    fresh(ed, "- > [!note] x\n", Pos::new(0, 13));
    let nested = ed.key_press(Key::Return, Mods::CONTROL_MASK);
    pump(60);
    key(ed, Key::Down);
    key(ed, Key::Return);
    let text = ed.text();
    r.check(
        "Ctrl+Enter on a callout's first line opens the picker on its type, not on its body; a callout in a list item keeps its marker (ED-23, ED-15)",
        first
            && open == Some(CalloutKind::Warning)
            && !body
            && body_open.is_none()
            && nested
            && text == "- > [!tip] x\n",
        || format!("{first} {open:?}; body {body} {body_open:?}; nested {nested}: {text:?}"),
    );

    // Read-only: nothing is inserted, no picker opens.
    fresh(ed, "> [!tip] T\n\nx\n", Pos::new(2, 0));
    ed.view().set_editable(false);
    ed.insert_callout(None);
    let hit = click_icon(ed, 0);
    ed.place_cursor(Pos::new(0, 10));
    let ctrl = ed.key_press(Key::Return, Mods::CONTROL_MASK);
    let text = ed.text();
    let open = ed.callout_picker();
    ed.view().set_editable(true);
    r.check(
        "a read-only view inserts no callout and opens no picker (ED-15, FILE-03)",
        text == "> [!tip] T\n\nx\n" && !hit && !ctrl && open.is_none(),
        || format!("{text:?} hit {hit} ctrl {ctrl} {open:?}"),
    );
}
