//! The table helpers' fidelity checks (spec ED-14, board B6, FILE-03), run
//! by `--fidelity` after the writing helpers. Keys go through
//! `LiveEditor::writing_key`, what the editor's capture-phase key controller
//! calls; the insert menu's entry is `LiveEditor::insert_table`.
//!
//! - Inserting puts an aligned three-column table on a blank line, or after
//!   a line with text, with blank lines around it, "Column 1" selected and
//!   the hint bar showing; one undo takes it out. Inserted at the bottom of
//!   the view, the view scrolls to make room for the bar.
//! - Tab, Shift+Tab and Enter move between cells (an escaped pipe stays in
//!   its cell; a pipe in code divides, as GFM says) and change nothing,
//!   in a table in a list item or a quote too; Tab on the last cell and
//!   Enter on the last row add a row, Ctrl+Shift+Enter a column, each one
//!   undo step, in the note's line ending. Esc leaves the table, adding a
//!   line when the table ends the note. Other modifiers go on to GTK.
//! - Leaving re-aligns only a table whose text changed during the visit, as
//!   one undo step; leaving by a key, a cursor move or a click (after the
//!   release) all count. A visit that only moves through the table leaves
//!   the text byte-identical and the buffer unchanged, so nothing is saved
//!   (FILE-03). Re-aligning keeps a list marker or quote before the table.
//!   A deleted table's visit doesn't pass to the table that moves up onto
//!   its line, and a load in the middle of a visit re-aligns nothing.
//! - Esc at the end of a CRLF note adds `\r\n`; a read-only view inserts no
//!   table.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use burrow_core::markdown::Pos;
use relm4::gtk::gdk::{Key, ModifierType as Mods};
use relm4::gtk::{self, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

/// The table B6 inserts.
const NEW: &str = "| Column 1 | Column 2 | Column 3 |\n\
                   |----------|----------|----------|\n\
                   |          |          |          |";

/// A note with an unaligned table on lines 2 to 4.
const NOTE: &str = "Intro\n\n| Name | Port |\n|---|---|\n| web | 80 |\n\nAfter\n";

/// Load `note` with the cursor at `at`.
fn fresh(ed: &LiveEditor, note: &str, at: Pos) {
    ed.load(note);
    ed.place_cursor(at);
    ed.reparse_now();
    pump(30);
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

/// Type `text` at the cursor, as a key press does.
fn type_text(ed: &LiveEditor, text: &str) {
    let b = ed.buffer();
    b.begin_user_action();
    b.insert_at_cursor(text);
    b.end_user_action();
    ed.reparse_now();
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

pub fn run(ed: &LiveEditor, r: &mut Report) {
    insert(ed, r);
    hint_near_the_bottom(ed, r);
    moves(ed, r);
    adds(ed, r);
    leaving(ed, r);
    realign(ed, r);
}

fn insert(ed: &LiveEditor, r: &mut Report) {
    // On a blank line between paragraphs.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_table();
    pump(100);
    let text = ed.text();
    let sel = selection(ed);
    let hint = ed.table_hint_shown();
    let undone = undo(ed) == "a\n\nb\n";
    r.check(
        "insert_table puts B6's table on a blank line, blank lines around it, \"Column 1\" selected, the hint bar showing, one undo (ED-14, ED-13)",
        text == format!("a\n\n{NEW}\n\nb\n") && sel == (2, 2, 10) && hint && undone,
        || format!("{text:?}, selection {sel:?}, hint {hint}, undone {undone}"),
    );

    // After a line with text, at the note's end, and in a CRLF note.
    fresh(ed, "a\nb\n", Pos::new(0, 1));
    ed.insert_table();
    let mid = ed.text();
    fresh(ed, "a", Pos::new(0, 1));
    ed.insert_table();
    let end = ed.text();
    fresh(ed, "a\r\nb\r\n", Pos::new(0, 1));
    ed.set_newline("\r\n");
    ed.insert_table();
    let crlf = ed.text();
    let want_crlf = format!("a\r\n\r\n{}\r\n\r\nb\r\n", NEW.replace('\n', "\r\n"));
    r.check(
        "insert_table after a line with text goes on a new line after it, and takes the note's line ending (ED-13, FILE-01)",
        mid == format!("a\n\n{NEW}\n\nb\n")
            && end == format!("a\n\n{NEW}")
            && crlf == want_crlf,
        || format!("{mid:?}; {end:?}; {crlf:?}"),
    );

    // The hint bar goes when the cursor leaves, and the untouched table
    // isn't re-aligned.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_table();
    pump(100);
    let shown = ed.table_hint_shown();
    let inserted = ed.text();
    ed.place_cursor(Pos::new(0, 0));
    pump(100);
    r.check(
        "the hint bar shows while the new table is edited and goes when the cursor leaves it (B6)",
        shown && !ed.table_hint_shown() && !ed.in_table_visit() && ed.text() == inserted,
        || format!("shown {shown}, still {}", ed.table_hint_shown()),
    );
}

/// After an insert on the last line in view, the view makes room under the
/// new table and the hint bar shows there (it never flips over the table).
fn hint_near_the_bottom(ed: &LiveEditor, r: &mut Report) {
    let note: String = (0..200).map(|k| format!("Paragraph {k}.\n\n")).collect();
    ed.load(&note);
    pump(200);
    let v = ed.view().clone();
    // The last blank line in view.
    let bottom = v.visible_lines().1;
    let line = bottom - bottom % 2 - 1;
    ed.place_cursor(Pos::new(line.max(1), 0));
    ed.insert_table();
    pump(600);
    let shown = ed.table_hint_shown();
    // The table's last line: the row after "Column 1"'s two.
    let last = selection(ed).0 + 2;
    // Measured as the bar is placed: from the bottom of the line's text.
    let rect = v.pos_rect(&v.iter_at(Pos::new(last, i32::MAX)));
    let (_, wy) = v.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, rect.y());
    let room = v.height() - (wy + rect.height());
    r.check(
        "after an insert at the bottom of the view the view makes room and the hint bar shows under the table (B6)",
        shown && room >= 64,
        || format!("shown {shown}, {room} px under the table (line {last})"),
    );
}

fn moves(ed: &LiveEditor, r: &mut Report) {
    fresh(ed, NOTE, Pos::new(2, 3));
    let changes = Changes::watch(ed);
    let mut path = Vec::new();
    let mut taken = true;
    for (key, mods) in [
        (Key::Tab, Mods::empty()),
        (Key::Tab, Mods::empty()),
        (Key::Tab, Mods::empty()),
        (Key::ISO_Left_Tab, Mods::SHIFT_MASK),
        (Key::ISO_Left_Tab, Mods::SHIFT_MASK),
        (Key::Return, Mods::empty()),
    ] {
        taken &= ed.writing_key(key, mods);
        path.push(selection(ed));
    }
    // Shift+Tab in the first cell: taken, nothing happens.
    ed.place_cursor(Pos::new(2, 3));
    let first = ed.writing_key(Key::ISO_Left_Tab, Mods::SHIFT_MASK);
    let stayed = selection(ed) == (2, 3, 3);
    let want = [
        (2, 9, 13),
        (4, 2, 5),
        (4, 8, 10),
        (4, 2, 5),
        (2, 9, 13),
        (4, 8, 10),
    ];
    r.check(
        "Tab, Shift+Tab and Enter select the next, previous and lower cell; Shift+Tab in the first cell stays (ED-14)",
        taken && path == want && first && stayed && ed.text() == NOTE && changes.count() == 0,
        || format!("{path:?}, first {first} {stayed}, {} changes", changes.count()),
    );
    drop(changes);

    // An escaped pipe stays in its cell; a pipe in code divides (GFM,
    // §20), as the grid shows it.
    let note = "| a \\| b | `c|d` | e |\n|---|---|---|---|\n";
    fresh(ed, note, Pos::new(0, 2));
    let mut got = Vec::new();
    for _ in 0..3 {
        ed.writing_key(Key::Tab, Mods::empty());
        got.push(selection(ed));
    }
    r.check(
        "Tab steps over an escaped pipe, and stops at a pipe in inline code as GFM does (ED-14, §20)",
        got == [(0, 11, 13), (0, 14, 16), (0, 19, 20)],
        || format!("{got:?}"),
    );

    // A table in a list item and in a quote: the cells start after the
    // marker, and every row's prefix stays.
    let list = "- | a | b |\n  |---|---|\n  | 1 | 2 |\n";
    fresh(ed, list, Pos::new(0, 4));
    let mut path = Vec::new();
    for _ in 0..3 {
        ed.writing_key(Key::Tab, Mods::empty());
        path.push(selection(ed));
    }
    ed.writing_key(Key::Tab, Mods::empty());
    ed.place_cursor(Pos::new(4, 0));
    pump(100);
    let list_out = ed.text();
    let quote = "> | a | b |\n> |---|---|\n> | 1 | 2 |\n";
    fresh(ed, quote, Pos::new(2, 5));
    type_text(ed, "0");
    ed.place_cursor(Pos::new(3, 0));
    pump(100);
    let quote_out = ed.text();
    r.check(
        "a table in a list item or a quote moves by its own cells and re-aligns keeping - and > (ED-14)",
        path == [(0, 8, 9), (2, 4, 5), (2, 8, 9)]
            && list_out
                == "- | a   | b   |\n  |-----|-----|\n  | 1   | 2   |\n  |     |     |\n"
            && quote_out == "> | a   | b   |\n> |-----|-----|\n> | 10  | 2   |\n",
        || format!("{path:?}; {list_out:?}; {quote_out:?}"),
    );

    // Other modifiers go on to GTK.
    fresh(ed, NOTE, Pos::new(4, 3));
    let shift_enter = ed.writing_key(Key::Return, Mods::SHIFT_MASK);
    let ctrl_tab = ed.writing_key(Key::Tab, Mods::CONTROL_MASK);
    r.check(
        "Shift+Enter and Ctrl+Tab in a table go on to GTK (§14)",
        !shift_enter && !ctrl_tab,
        || format!("Shift+Enter {shift_enter}, Ctrl+Tab {ctrl_tab}"),
    );
}

fn adds(ed: &LiveEditor, r: &mut Report) {
    let t = "| a | b |\n|---|---|\n| c | d |\n";
    let press = |at: Pos, key: Key, mods: Mods| {
        fresh(ed, t, at);
        let taken = ed.writing_key(key, mods);
        let text = ed.text();
        let sel = selection(ed);
        let undone = undo(ed) == t;
        (taken, text, sel, undone)
    };
    let tab = press(Pos::new(2, 8), Key::Tab, Mods::empty());
    let enter = press(Pos::new(2, 6), Key::Return, Mods::empty());
    let col = press(
        Pos::new(0, 2),
        Key::Return,
        Mods::CONTROL_MASK | Mods::SHIFT_MASK,
    );
    let row = format!("{t}|   |   |\n");
    r.check(
        "Tab on the last cell and Enter on the last row add a row; Ctrl+Shift+Enter adds a column; one undo each (ED-14)",
        tab == (true, row.clone(), (3, 2, 2), true)
            && enter == (true, row, (3, 6, 6), true)
            && col
                == (
                    true,
                    "| a |     | b |\n|---|-----|---|\n| c |     | d |\n".into(),
                    (0, 6, 6),
                    true,
                ),
        || format!("{tab:?}; {enter:?}; {col:?}"),
    );

    // A new row takes the note's line ending.
    let crlf = t.replace('\n', "\r\n");
    fresh(ed, &crlf, Pos::new(2, 8));
    ed.set_newline("\r\n");
    ed.writing_key(Key::Tab, Mods::empty());
    let text = ed.text();
    r.check(
        "a new row takes the note's line ending (FILE-01)",
        text == format!("{crlf}|   |   |\r\n"),
        || format!("{text:?}"),
    );
}

fn leaving(ed: &LiveEditor, r: &mut Report) {
    // Esc: the line after the table; the table renders.
    fresh(ed, NOTE, Pos::new(4, 3));
    let taken = ed.writing_key(Key::Escape, Mods::empty());
    pump(50);
    let mid = (taken, selection(ed), ed.text(), ed.in_table_visit());
    let t = "| a | b |\n|---|---|\n| c | d |";
    fresh(ed, t, Pos::new(2, 3));
    let taken = ed.writing_key(Key::Escape, Mods::empty());
    pump(50);
    let end = (taken, selection(ed), ed.text());
    let undone = undo(ed) == t;
    let crlf = t.replace('\n', "\r\n");
    fresh(ed, &crlf, Pos::new(2, 3));
    ed.set_newline("\r\n");
    ed.writing_key(Key::Escape, Mods::empty());
    let crlf_out = ed.text();
    r.check(
        "Esc at the end of a CRLF note adds \\r\\n (ED-14, FILE-01)",
        crlf_out == format!("{crlf}\r\n"),
        || format!("{crlf_out:?}"),
    );
    r.check(
        "Esc moves to the line after the table, adding one when the table ends the note (ED-14)",
        mid == (true, (5, 0, 0), NOTE.to_string(), false)
            && end == (true, (3, 0, 0), format!("{t}\n"))
            && undone,
        || format!("{mid:?}; {end:?}, undone {undone}"),
    );
}

fn realign(ed: &LiveEditor, r: &mut Report) {
    let aligned = "Intro\n\n\
                   | Name      | Port |\n\
                   |-----------|------|\n\
                   | webserver | 80   |\n\n\
                   After\n";
    let typed = NOTE.replace("| web |", "| webserver |");

    // FILE-03: in, through every cell and out again, by keys and moves.
    fresh(ed, NOTE, Pos::new(0, 0));
    let changes = Changes::watch(ed);
    ed.place_cursor(Pos::new(2, 3));
    pump(30);
    // Port, web, 80: a fourth Tab would add a row.
    for _ in 0..3 {
        ed.writing_key(Key::Tab, Mods::empty());
    }
    ed.writing_key(Key::Escape, Mods::empty());
    pump(100);
    ed.place_cursor(Pos::new(3, 1));
    pump(30);
    ed.place_cursor(Pos::new(6, 0));
    pump(100);
    r.check(
        "moving through a table and leaving changes nothing: byte-identical, no buffer change, nothing to save (FILE-03, ED-14)",
        ed.text() == NOTE && changes.count() == 0,
        || format!("{} changes, {:?}", changes.count(), ed.text()),
    );
    drop(changes);

    // A change, then leaving by a cursor move (Down from the last row).
    fresh(ed, NOTE, Pos::new(4, 5));
    type_text(ed, "server");
    let before = ed.text();
    ed.view().emit_by_name::<()>(
        "move-cursor",
        &[&gtk::MovementStep::DisplayLines, &1i32, &false],
    );
    pump(100);
    let after = ed.text();
    let undone = undo(ed);
    // The undo put the cursor back in the table; leaving without a change
    // leaves it as it is.
    ed.place_cursor(Pos::new(6, 0));
    pump(100);
    let again = ed.text();
    r.check(
        "leaving a changed table re-aligns it as one undo step; leaving it unchanged after that doesn't (ED-14)",
        before == typed && after == aligned && undone == typed && again == typed,
        || format!("{after:?}; undone {undone:?}; again {again:?}"),
    );

    // By a click: not while the button is down, then on the release.
    fresh(ed, NOTE, Pos::new(4, 5));
    type_text(ed, "server");
    ed.set_pointer_down(true);
    ed.place_cursor(Pos::new(0, 2));
    pump(100);
    let held = ed.text();
    ed.set_pointer_down(false);
    pump(100);
    let released = ed.text();
    r.check(
        "a click out of a changed table re-aligns it after the release (ED-14, ED-04)",
        held == typed && released == aligned,
        || format!("held {held:?}; released {released:?}"),
    );

    // Esc out of a changed table.
    fresh(ed, NOTE, Pos::new(4, 5));
    type_text(ed, "server");
    ed.writing_key(Key::Escape, Mods::empty());
    pump(100);
    let esc = ed.text();
    r.check(
        "Esc out of a changed table re-aligns it (ED-14)",
        esc == aligned,
        || format!("{esc:?}"),
    );

    // A deleted table's visit doesn't pass to the next table.
    let two = "| a | b |\n|---|---|\n\n| x | y |\n|---|---|\n| 1 | 2 |\n";
    let b_only = "| x | y |\n|---|---|\n| 1 | 2 |\n";
    fresh(ed, two, Pos::new(0, 2));
    let buf = ed.buffer();
    buf.begin_user_action();
    let (mut s, mut e) = (
        ed.view().iter_at(Pos::new(0, 0)),
        ed.view().iter_at(Pos::new(3, 0)),
    );
    buf.delete(&mut s, &mut e);
    buf.end_user_action();
    ed.reparse_now();
    pump(50);
    ed.place_cursor(Pos::new(3, 0));
    pump(100);
    let left = ed.text();
    r.check(
        "deleting the visited table doesn't hand its visit to the table under it (ED-14)",
        left == b_only,
        || format!("{left:?}"),
    );

    // A load in the middle of a changed visit re-aligns nothing.
    fresh(ed, NOTE, Pos::new(4, 5));
    type_text(ed, "server");
    ed.load(NOTE);
    ed.place_cursor(Pos::new(4, 3));
    pump(30);
    ed.place_cursor(Pos::new(6, 0));
    pump(100);
    let loaded = ed.text();
    // A read-only view inserts no table.
    ed.view().set_editable(false);
    ed.place_cursor(Pos::new(1, 0));
    ed.insert_table();
    let read_only = ed.text();
    ed.view().set_editable(true);
    r.check(
        "a load mid-visit re-aligns nothing; a read-only view inserts no table (ED-14, FILE-03)",
        loaded == NOTE && read_only == NOTE,
        || format!("{loaded:?}; {read_only:?}"),
    );
}
