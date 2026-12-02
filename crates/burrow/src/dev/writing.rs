//! The writing helpers' fidelity checks (spec ED-17, §20 "Decided while
//! planning milestone 7"), run by `--fidelity` after the others. Keys go
//! through `LiveEditor::writing_key`, what the editor's capture-phase key
//! controller calls; pastes through the real clipboard and `paste-clipboard`.
//!
//! - Enter continues bullets, numbers (`9.` → `10.`), tasks (as `- [ ] `),
//!   quotes and callouts (nesting kept), ends an empty item or `>` line, and
//!   is plain in code, front matter, on a rule, with Shift held, and while
//!   an input method composes. Line breaks take the note's ending. An empty
//!   nested item outdents one level and shows as an item (§20); a table
//!   line's Enter is the table's (ED-14, `dev/tables.rs`).
//! - Tab and Shift+Tab indent and outdent list items with their sub-items;
//!   off a list (and Ctrl+Shift+Tab) they go on to GTK.
//! - Each formatting key wraps a selection, inserts markers at a cursor
//!   (its own undo step even straight after typing), works by key position
//!   on a non-Latin layout, and toggles off; Ctrl+K makes `[text]()`; Ctrl+Shift+X never reaches
//!   GtkSourceView's `change-number`.
//! - A URL pasted over selected text makes `[text](url)`, from text or a
//!   URI list; other text pastes as it is, with the note's line endings.
//! - Edits that add or remove a line break (a deleted selection, Backspace
//!   joining lines, a paste) renumber the ordered lists they reach, in the
//!   same undo step; undo, redo, loads, edits in one line and code don't
//!   (§20 "Ordered lists are renumbered").
//! - Every helper is one undo step back to the exact text.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use burrow_core::markdown::Pos;
use relm4::gtk::gdk::{Key, ModifierType as Mods};
use relm4::gtk::{gdk, gio, prelude::*};

/// Pump the main loop until `done` or `ms` pass.
fn wait_for(ms: u64, done: impl Fn() -> bool) -> bool {
    for _ in 0..ms / 20 {
        if done() {
            return true;
        }
        pump(20);
    }
    done()
}

/// Load `note` with the selection from `a` to `b` (a cursor when equal).
fn fresh(ed: &LiveEditor, note: &str, a: Pos, b: Pos) {
    ed.load(note);
    let v = ed.view();
    ed.buffer().select_range(&v.iter_at(b), &v.iter_at(a));
    ed.reparse_now();
}

/// The selection as (start, end) positions.
fn selection(ed: &LiveEditor) -> (Pos, Pos) {
    let b = ed.buffer();
    let (s, e) = b.selection_bounds().unwrap_or_else(|| {
        (
            b.iter_at_mark(&b.get_insert()),
            b.iter_at_mark(&b.get_insert()),
        )
    });
    (
        Pos::new(s.line(), s.line_index()),
        Pos::new(e.line(), e.line_index()),
    )
}

/// One undo, then whether the text is `note` again.
fn one_undo(ed: &LiveEditor, note: &str) -> bool {
    ed.buffer().undo();
    ed.reparse_now();
    ed.text() == note
}

/// A key's outcome: taken, the text after, the cursor after, and whether
/// one undo restores the note.
struct Outcome {
    taken: bool,
    text: String,
    cursor: Pos,
    undone: bool,
}

fn press(ed: &LiveEditor, note: &str, at: Pos, key: Key, mods: Mods) -> Outcome {
    fresh(ed, note, at, at);
    let taken = ed.writing_key(key, mods);
    let text = ed.text();
    let cursor = selection(ed).1;
    let undone = text == note || one_undo(ed, note);
    Outcome {
        taken,
        text,
        cursor,
        undone,
    }
}

pub fn run(ed: &LiveEditor, r: &mut Report) {
    enter(ed, r);
    tabs(ed, r);
    formatting(ed, r);
    paste(ed, r);
    renumber_edits(ed, r);
}

fn enter(ed: &LiveEditor, r: &mut Report) {
    let end = |l: i32| Pos::new(l, i32::MAX);
    let ret = |note: &str, at: Pos| press(ed, note, at, Key::Return, Mods::empty());

    // Every list form, at the end of its item.
    let cases = [
        ("- a\n", "- a\n- \n"),
        ("* a\n", "* a\n* \n"),
        ("9. a\n", "9. a\n10. \n"),
        ("1) a\n", "1) a\n2) \n"),
        ("- [x] a\n", "- [x] a\n- [ ] \n"),
        ("- a\n  - b\n", "- a\n  - b\n  - \n"),
    ];
    let mut bad = Vec::new();
    for (note, want) in cases {
        let last = note.lines().count() as i32 - 1;
        let o = ret(note, end(last));
        let at = Pos::new(
            last + 1,
            want.lines().nth(last as usize + 1).unwrap().len() as i32,
        );
        if !(o.taken && o.text == want && o.cursor == at && o.undone) {
            bad.push(format!("{note:?} gave {:?} at {:?}", o.text, o.cursor));
        }
    }
    r.check(
        "Enter continues a bullet, a number (9. → 10., 1) → 2)), a task as - [ ] and a nested item, one undo each (ED-17)",
        bad.is_empty(),
        || bad.join("; "),
    );

    // Quotes and callouts keep their markers and nesting (§20).
    let cases = [
        ("> a\n", "> a\n> \n"),
        ("> > a\n", "> > a\n> > \n"),
        ("> [!note] Title\n> body\n", "> [!note] Title\n> body\n> \n"),
        ("> - a\n", "> - a\n> - \n"),
    ];
    let mut bad = Vec::new();
    for (note, want) in cases {
        let last = note.lines().count() as i32 - 1;
        let o = ret(note, end(last));
        if !(o.taken && o.text == want && o.undone) {
            bad.push(format!("{note:?} gave {:?}", o.text));
        }
    }
    // The header's Enter goes to the body instead (ED-15, §20).
    let callout_title = ret("> [!tip] Title\n> body\n", end(0));
    r.check(
        "Enter continues a quote and a callout body with the same > markers, nesting kept; on the header it doesn't split it (§20)",
        bad.is_empty() && callout_title.text == "> [!tip] Title\n> body\n",
        || {
            format!(
                "{}; title line gave {:?}",
                bad.join("; "),
                callout_title.text
            )
        },
    );

    // An empty item or > line ends it: nothing is added.
    let item = ret("- a\n- \n", end(1));
    let nested = ret("> - a\n> - \n", end(1));
    let quote = ret("> a\n> \n", end(1));
    r.check(
        "Enter on an empty item ends the list, and on an empty > line ends the quote (ED-17, §20)",
        item.text == "- a\n\n"
            && item.cursor == Pos::new(1, 0)
            && nested.text == "> - a\n> \n"
            && quote.text == "> a\n\n"
            && item.undone
            && nested.undone
            && quote.undone,
        || format!("{:?}, {:?}, {:?}", item.text, nested.text, quote.text),
    );

    // Ben, 2026-11-29: an empty nested item outdents one level, made the
    // usual way (Enter, Tab), and shows as an item, not a heading.
    fresh(ed, "- a\n", end(0), end(0));
    let key = |k: Key, m: Mods| ed.writing_key(k, m);
    let steps = [
        key(Key::Return, Mods::empty()),
        key(Key::Tab, Mods::empty()),
    ];
    let tabbed = ed.text();
    ed.reparse_now();
    let heading = ed.with_model(|m| {
        m.elements
            .iter()
            .any(|e| e.kind == burrow_core::markdown::ElementKind::Heading)
    });
    let out = key(Key::Return, Mods::empty());
    let outdented = ed.text();
    let ended = key(Key::Return, Mods::empty());
    let done = ed.text();
    r.check(
        "Enter, Tab, Enter, Enter: the empty nested item shows as an item, outdents one level, then ends the list (§20)",
        steps == [true, true]
            && tabbed == "- a\n  - \n"
            && !heading
            && out
            && outdented == "- a\n- \n"
            && ended
            && done == "- a\n\n",
        || format!("{steps:?} {tabbed:?} heading {heading}, {outdented:?}, {done:?}"),
    );
    fresh(ed, "- a\n", end(0), end(0));
    let back = [
        key(Key::Return, Mods::empty()),
        key(Key::Tab, Mods::empty()),
        key(Key::ISO_Left_Tab, Mods::SHIFT_MASK),
    ];
    let shifted = ed.text();
    let deep = ret("> > a\n> > \n", end(1));
    let deeper = ret("- a\n  - b\n    - \n", end(2));
    r.check(
        "Enter, Tab, Shift+Tab gives back - ; an empty nested item and > > line drop one level, one undo each (§20)",
        back == [true, true, true]
            && shifted == "- a\n- \n"
            && deep.text == "> > a\n> \n"
            && deep.undone
            && deeper.text == "- a\n  - b\n  - \n"
            && deeper.undone,
        || format!("{back:?} {shifted:?}, {:?}, {:?}", deep.text, deeper.text),
    );

    // Ben, 2026-12-01: Enter and Tab on a callout's header go to the body.
    let hdr = "> [!note] Title\n> body\n";
    let enter_mid_title = press(ed, hdr, Pos::new(0, 8), Key::Return, Mods::empty());
    let tab_end = press(ed, hdr, end(0), Key::Tab, Mods::empty());
    let no_body = press(ed, "> [!tip] T\n", end(0), Key::Return, Mods::empty());
    let empty_body = press(
        ed,
        "> [!note] Note\n> \n",
        Pos::new(0, 3),
        Key::Tab,
        Mods::empty(),
    );
    let nested_hdr = press(
        ed,
        "> > [!note] N\n> > x\n",
        end(0),
        Key::Return,
        Mods::empty(),
    );
    // A bodyless callout inside a list item: the new line is indented to the `>`.
    let in_item = press(ed, "- > [!note] T\n", end(0), Key::Return, Mods::empty());
    // The title selected, as a new callout leaves it.
    fresh(ed, "> [!note] Note\n> \n", Pos::new(0, 10), Pos::new(0, 14));
    let taken = ed.writing_key(Key::Return, Mods::empty());
    let selected = (ed.text(), selection(ed));
    r.check(
        "Enter and Tab on a callout's header (title selected or not, cursor anywhere on it) keep the title and go to the body's start; a bodyless callout gets a > line; one undo each (ED-15, §20)",
        enter_mid_title.taken
            && enter_mid_title.text == hdr
            && enter_mid_title.cursor == Pos::new(1, 2)
            && enter_mid_title.undone
            && tab_end.taken
            && tab_end.text == hdr
            && tab_end.cursor == Pos::new(1, 2)
            && no_body.text == "> [!tip] T\n> \n"
            && no_body.cursor == Pos::new(1, 2)
            && no_body.undone
            && empty_body.text == "> [!note] Note\n> \n"
            && empty_body.cursor == Pos::new(1, 2)
            && nested_hdr.cursor == Pos::new(1, 4)
            && nested_hdr.text == "> > [!note] N\n> > x\n"
            && in_item.text == "- > [!note] T\n  > \n"
            && in_item.cursor == Pos::new(1, 4)
            && in_item.undone
            && taken
            && selected.0 == "> [!note] Note\n> \n"
            && selected.1 == (Pos::new(1, 2), Pos::new(1, 2)),
        || {
            format!(
                "{:?}@{:?} {:?}@{:?} {:?}@{:?} {:?}@{:?} {:?}@{:?} sel {:?}",
                enter_mid_title.text, enter_mid_title.cursor, tab_end.text, tab_end.cursor,
                no_body.text, no_body.cursor, empty_body.text, empty_body.cursor,
                nested_hdr.text, nested_hdr.cursor, selected
            )
        },
    );

    // ISO_Enter is Enter too; a table line's Enter is the table's (ED-14).
    let iso = press(ed, "- a\n", end(0), Key::ISO_Enter, Mods::empty());
    let table = ret("| a | b |\n|---|---|\n| c | d |\n", end(2));
    r.check(
        "ISO_Enter continues a list; Enter on a table's last row is the table's (a new row, ED-14)",
        iso.taken
            && iso.text == "- a\n- \n"
            && table.taken
            && table.text == "| a | b |\n|---|---|\n| c | d |\n|   |   |\n"
            && table.undone,
        || format!("{:?}, table {}:{:?}", iso.text, table.taken, table.text),
    );

    // Splitting an item moves the rest of the line to the new item.
    let split = ret("- foo bar\n", Pos::new(0, 5));
    r.check(
        "Enter in the middle of an item splits it into two items",
        split.text == "- foo\n- bar\n" && split.cursor == Pos::new(1, 2),
        || format!("{:?} at {:?}", split.text, split.cursor),
    );

    // Plain: code, front matter, a rule, Shift+Enter, the marker itself.
    let code = ret("```\n- a\n```\n", end(1));
    let indented = ret("Text\n\n    - a\n", end(2));
    let rule = ret("- - -\n", end(0));
    let shift = press(ed, "- a\n", end(0), Key::Return, Mods::SHIFT_MASK);
    let marker = ret("- a\n", Pos::new(0, 1));
    let paragraph = ret("plain\n", end(0));
    ed.set_raw(true);
    let front = ret("---\ntags:\n- a\n---\nBody\n", end(2));
    ed.set_raw(false);
    let plain = [&code, &indented, &rule, &shift, &marker, &paragraph, &front];
    r.check(
        "Enter is a plain line break in code, front matter, on a rule, with Shift, in the marker and on plain text",
        plain.iter().all(|o| !o.taken),
        || {
            plain
                .iter()
                .map(|o| format!("{}:{:?}", o.taken, o.text))
                .collect::<Vec<_>>()
                .join(", ")
        },
    );

    // An input method composing owns Enter.
    fresh(ed, "- a\n", end(0), end(0));
    ed.test_preedit("か");
    let composing = ed.writing_key(Key::Return, Mods::empty());
    ed.test_preedit("");
    r.check(
        "Enter is left to an input method that is composing",
        !composing && ed.text() == "- a\n",
        || format!("taken {composing}"),
    );

    // FILE-01: the new line break is the note's.
    fresh(ed, "- a\r\n- b\r\n", end(1), end(1));
    ed.set_newline("\r\n");
    let taken = ed.writing_key(Key::Return, Mods::empty());
    let crlf = ed.text();
    let undone = one_undo(ed, "- a\r\n- b\r\n");
    r.check(
        "Enter's new item takes a CRLF note's line ending (FILE-01)",
        taken && crlf == "- a\r\n- b\r\n- \r\n" && undone,
        || format!("{crlf:?}, undone {undone}"),
    );

    // Edits just before the key: the model is re-parsed first.
    fresh(ed, "plain\n", end(0), end(0));
    let b = ed.buffer();
    b.select_range(
        &ed.view().iter_at(Pos::new(0, 0)),
        &ed.view().iter_at(end(0)),
    );
    b.begin_user_action();
    b.delete_selection(true, true);
    b.insert_at_cursor("- typed");
    b.end_user_action();
    let pending = ed.restyle_pending();
    let taken = ed.writing_key(Key::Return, Mods::empty());
    r.check(
        "Enter right after typing a list marker continues it (the model is re-parsed first)",
        pending && taken && ed.text() == "- typed\n- \n",
        || format!("pending {pending}, taken {taken}, {:?}", ed.text()),
    );
}

fn tabs(ed: &LiveEditor, r: &mut Report) {
    let tab = |note: &str, at: Pos, mods: Mods| {
        let key = if mods.contains(Mods::SHIFT_MASK) {
            Key::ISO_Left_Tab
        } else {
            Key::Tab
        };
        press(ed, note, at, key, mods)
    };
    let a = tab("- a\n- b\n", Pos::new(1, 3), Mods::empty());
    let o = tab("1. a\n- b\n", Pos::new(1, 1), Mods::empty());
    // An ordered item that becomes the first at its level starts at 1, or
    // CommonMark reads it as the parent's text.
    let num = tab("1. a\n2. b\n", Pos::new(1, 4), Mods::empty());
    // The first item has nothing to nest under: taken, no change.
    let first = tab("1. a\n", Pos::new(0, 4), Mods::empty());
    let kids = tab("- a\n- b\n  - c\n- d\n", Pos::new(1, 0), Mods::empty());
    let task = tab("- [ ] a\n- [x] b\n", Pos::new(1, 7), Mods::empty());
    r.check(
        "Tab indents a list item under the one above, with its sub-items, renumbering a first ordered item to 1, as one undo step; the first item stays (ED-17)",
        a.taken
            && a.text == "- a\n  - b\n"
            && a.cursor == Pos::new(1, 5)
            && o.text == "1. a\n   - b\n"
            && kids.text == "- a\n  - b\n    - c\n- d\n"
            && task.text == "- [ ] a\n  - [x] b\n"
            && num.text == "1. a\n   1. b\n"
            && num.undone
            && first.taken
            && first.text == "1. a\n"
            && a.undone
            && kids.undone,
        || {
            format!(
                "{:?} at {:?}, {:?}, {:?}, {:?}, {:?}, first {}:{:?}",
                a.text, a.cursor, o.text, kids.text, task.text, num.text, first.taken, first.text
            )
        },
    );

    let out = tab("- a\n  - b\n    - c\n", Pos::new(1, 4), Mods::SHIFT_MASK);
    let top = tab("- a\n- b\n", Pos::new(1, 3), Mods::SHIFT_MASK);
    r.check(
        "Shift+Tab outdents a list item with its sub-items; at the top level it changes nothing (ED-17)",
        out.taken
            && out.text == "- a\n- b\n  - c\n"
            && out.cursor == Pos::new(1, 2)
            && out.undone
            && top.taken
            && top.text == "- a\n- b\n",
        || format!("{:?} at {:?}; top {}:{:?}", out.text, out.cursor, top.taken, top.text),
    );

    // Ben, 2026-12-01: ordered lists are renumbered after Enter, Tab and
    // Shift+Tab, as one undo step with the edit.
    let nested = "1. a\n2. b\n3. c\n";
    let enter_mid = press(ed, nested, Pos::new(0, 4), Key::Return, Mods::empty());
    let tab_mid = tab(nested, Pos::new(1, 4), Mods::empty());
    let nested_note = "1. a\n   1. x\n   2. y\n2. b\n";
    let back = tab(nested_note, Pos::new(2, 7), Mods::SHIFT_MASK);
    let screenshot = press(
        ed,
        "1. Something\n1. Else\n2. Really\n   1. Sub\n3. Last\n",
        Pos::new(1, i32::MAX),
        Key::Return,
        Mods::empty(),
    );
    r.check(
        "Enter, Tab and Shift+Tab renumber the ordered lists they touch, as one undo step (ED-17, §20)",
        enter_mid.text == "1. a\n2. \n3. b\n4. c\n"
            && enter_mid.cursor == Pos::new(1, 3)
            && enter_mid.undone
            && tab_mid.text == "1. a\n   1. b\n2. c\n"
            && tab_mid.undone
            && back.text == "1. a\n   1. x\n2. y\n3. b\n"
            && back.undone
            && screenshot.text
                == "1. Something\n2. Else\n3. \n4. Really\n   1. Sub\n5. Last\n"
            && screenshot.undone,
        || {
            format!(
                "{:?} at {:?}, {:?}, {:?}, {:?}",
                enter_mid.text, enter_mid.cursor, tab_mid.text, back.text, screenshot.text
            )
        },
    );

    // A selection over two items moves both.
    fresh(ed, "- a\n- b\n- c\n", Pos::new(1, 2), Pos::new(2, 3));
    let taken = ed.writing_key(Key::Tab, Mods::empty());
    let both = ed.text();
    r.check(
        "Tab with a selection over several items indents them all",
        taken && both == "- a\n  - b\n  - c\n" && one_undo(ed, "- a\n- b\n- c\n"),
        || format!("{both:?}"),
    );

    // Off a list, and Ctrl+Shift+Tab (to the header, §20): GTK's.
    let plain = tab("plain\n", Pos::new(0, 2), Mods::empty());
    let plain_back = tab("  plain\n", Pos::new(0, 4), Mods::SHIFT_MASK);
    let header = tab(
        "- a\n  - b\n",
        Pos::new(1, 4),
        Mods::CONTROL_MASK | Mods::SHIFT_MASK,
    );
    let ctrl = tab("- a\n- b\n", Pos::new(1, 4), Mods::CONTROL_MASK);
    let code = tab("```\n- a\n- b\n```\n", Pos::new(2, 3), Mods::empty());
    let table = tab(
        "| a | b |\n|---|---|\n| c | d |\n",
        Pos::new(2, 2),
        Mods::CONTROL_MASK,
    );
    let all = [&plain, &plain_back, &header, &ctrl, &table];
    r.check(
        "Tab and Shift+Tab off a list item, Ctrl+Tab (in a table too) and Ctrl+Shift+Tab go on to GTK",
        all.iter().all(|o| !o.taken),
        || {
            all.iter()
                .map(|o| o.taken.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        },
    );
    // Ben, 2026-12-01 (B3): in code, a list-like line isn't a list: Tab
    // puts in four spaces (`dev/code.rs` has the rest).
    r.check(
        "Tab on a list-like line in code puts in four spaces, not a list indent",
        code.taken && code.text == "```\n- a\n- b    \n```\n" && code.undone,
        || format!("{}: {:?}", code.taken, code.text),
    );
}

fn formatting(ed: &LiveEditor, r: &mut Report) {
    use gdk::Key as K;
    let ctrl = Mods::CONTROL_MASK;
    let cs = Mods::CONTROL_MASK | Mods::SHIFT_MASK;
    let keys = [
        (K::b, ctrl, "**", "**"),
        (K::i, ctrl, "*", "*"),
        (K::e, ctrl, "`", "`"),
        (K::X, cs, "~~", "~~"),
        (K::H, cs, "==", "=="),
    ];
    let note = "a word b\n";
    let mut bad = Vec::new();
    for (key, mods, open, close) in keys {
        // With a selection: wrapped, the word still selected.
        fresh(ed, note, Pos::new(0, 2), Pos::new(0, 6));
        let taken = ed.writing_key(key, mods);
        let wrapped = ed.text();
        let sel = selection(ed);
        let want_sel = (
            Pos::new(0, 2 + open.len() as i32),
            Pos::new(0, 6 + open.len() as i32),
        );
        // Again: toggled off, back to the note.
        ed.writing_key(key, mods);
        let toggled = ed.text() == note;
        ed.buffer().undo();
        ed.reparse_now();
        let undone = one_undo(ed, note);
        if !(taken
            && wrapped == format!("a {open}word{close} b\n")
            && sel == want_sel
            && toggled
            && undone)
        {
            bad.push(format!(
                "{key:?}: {wrapped:?} sel {sel:?}, toggled {toggled}, undone {undone}"
            ));
        }
        // With a cursor: the markers, the cursor between.
        let o = press(ed, "ab\n", Pos::new(0, 1), key, mods);
        if !(o.taken
            && o.text == format!("a{open}{close}b\n")
            && o.cursor == Pos::new(0, 1 + open.len() as i32)
            && o.undone)
        {
            bad.push(format!(
                "{key:?} at a cursor: {:?} at {:?}",
                o.text, o.cursor
            ));
        }
    }
    r.check(
        "Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+Shift+X and Ctrl+Shift+H wrap a selection, insert markers at a cursor, toggle off, one undo each (ED-17)",
        bad.is_empty(),
        || bad.join("; "),
    );

    fresh(ed, "see docs now\n", Pos::new(0, 4), Pos::new(0, 8));
    let taken = ed.writing_key(K::k, ctrl);
    let link = (ed.text(), selection(ed));
    let undone = one_undo(ed, "see docs now\n");
    let empty = press(ed, "see \n", Pos::new(0, 4), K::k, ctrl);
    r.check(
        "Ctrl+K wraps the selection as [text]() with the cursor in the parentheses, or inserts []() with it in the brackets (§20)",
        taken
            && link.0 == "see [docs]() now\n"
            && link.1 == (Pos::new(0, 11), Pos::new(0, 11))
            && undone
            && empty.text == "see []()\n"
            && empty.cursor == Pos::new(0, 5)
            && empty.undone,
        || format!("{link:?}, empty {:?} at {:?}", empty.text, empty.cursor),
    );

    // Each key is its own undo step even straight after typing: GTK's
    // history would merge one insert with the typed word.
    let mut bad = Vec::new();
    for (key, mods) in [(K::b, ctrl), (K::k, ctrl), (K::e, ctrl), (K::X, cs)] {
        fresh(ed, "see\n", Pos::new(0, 3), Pos::new(0, 3));
        let b = ed.buffer();
        b.begin_user_action();
        b.insert_at_cursor(" x");
        b.end_user_action();
        ed.writing_key(key, mods);
        let after = ed.text();
        let undone = one_undo(ed, "see x\n");
        if !undone {
            bad.push(format!("{key:?}: {after:?} → {:?}", ed.text()));
        }
    }
    r.check(
        "a format key at the cursor straight after typing is its own undo step",
        bad.is_empty(),
        || bad.join("; "),
    );

    // A non-Latin layout: Ctrl+B is the key in B's place (the X keycode
    // 56 under Xvfb), as GTK's accelerators do.
    fresh(ed, "a word b\n", Pos::new(0, 2), Pos::new(0, 6));
    let cyrillic = ed.writing_key_code(K::Cyrillic_i, 56, ctrl);
    let bold = ed.text();
    r.check(
        "Ctrl+B on a Cyrillic layout (the key in B's place) makes bold",
        cyrillic && bold == "a **word** b\n",
        || format!("taken {cyrillic}, {bold:?}"),
    );

    // Ctrl+Shift+X is GtkSourceView's change-number (−1): never reached.
    let num = press(ed, "n 5\n", Pos::new(0, 3), K::X, cs);
    // Over several lines: taken, nothing changes.
    fresh(ed, "a\nb\n", Pos::new(0, 0), Pos::new(1, 1));
    let multi = ed.writing_key(K::b, ctrl);
    r.check(
        "Ctrl+Shift+X never reaches GtkSourceView's change-number, and a selection over lines is left alone",
        num.text == "n 5~~~~\n" && multi && ed.text() == "a\nb\n",
        || format!("{:?}, multi {multi} {:?}", num.text, ed.text()),
    );
}

fn paste(ed: &LiveEditor, r: &mut Report) {
    let view = ed.view().clone();
    let cb = view.clipboard();
    let paste_over = |note: &str, a: Pos, b: Pos| {
        fresh(ed, note, a, b);
        view.emit_paste_clipboard();
        wait_for(2000, || ed.text() != note);
        let text = ed.text();
        let cursor = selection(ed).1;
        let undone = text == note || one_undo(ed, note);
        (text, cursor, undone)
    };
    let note = "see docs now\n";
    let (s, e) = (Pos::new(0, 4), Pos::new(0, 8));

    cb.set_text("https://example.com/a");
    let url = paste_over(note, s, e);
    r.check(
        "a URL pasted over selected text makes [text](url), as one undo step (ED-17)",
        url.0 == "see [docs](https://example.com/a) now\n" && url.1 == Pos::new(0, 33) && url.2,
        || format!("{url:?}"),
    );

    cb.set_text("plain words");
    let plain = paste_over(note, s, e);
    cb.set_text("https://example.com/a");
    let bare = paste_over(note, s, s);
    let code = paste_over("see `docs` now\n", Pos::new(0, 5), Pos::new(0, 9));
    r.check(
        "other text replaces the selection; a URL with nothing selected, or over code, goes in as it is",
        plain.0 == "see plain words now\n"
            && bare.0 == "see https://example.com/adocs now\n"
            && code.0 == "see `https://example.com/a` now\n"
            && plain.2
            && bare.2
            && code.2,
        || format!("{plain:?}, {bare:?}, {code:?}"),
    );

    // Front matter is YAML: a URL replaces the selection as plain text,
    // as in code (Ben, 2026-11-30, §20).
    ed.set_raw(true);
    let yaml = paste_over(
        "---\nsource: TODO\n---\nBody\n",
        Pos::new(1, 8),
        Pos::new(1, 12),
    );
    ed.set_raw(false);
    r.check(
        "a URL pasted over a selection in front matter replaces it as plain text, as one undo step (§20)",
        yaml.0 == "---\nsource: https://example.com/a\n---\nBody\n" && yaml.2,
        || format!("{yaml:?}"),
    );

    // The note is reloaded from disk (VLT-08) while the clipboard is read:
    // the text goes in at the cursor, and nothing is deleted (§20, final
    // review C2).
    fresh(ed, note, s, e);
    view.emit_paste_clipboard();
    ed.reload_keeping_position("x\n");
    let reloaded = wait_for(2000, || ed.text() != "x\n");
    let raced = ed.text();
    r.check(
        "a paste that finishes after a reload goes in at the cursor and deletes nothing (§20)",
        reloaded && raced == "xhttps://example.com/a\n",
        || format!("{raced:?}"),
    );

    // A web address copied as a URI list (Task 5's fallback).
    let web = gio::File::for_uri("https://example.com/b");
    let list = gdk::FileList::from_array(&[web]);
    cb.set_content(Some(&gdk::ContentProvider::for_value(&list.to_value())))
        .ok();
    let uri = paste_over(note, s, e);
    r.check(
        "a URL copied as a URI list, pasted over selected text, makes a link too",
        uri.0 == "see [docs](https://example.com/b) now\n" && uri.2,
        || format!("{uri:?}"),
    );

    // FILE-01: pasted line breaks become the note's.
    fresh(ed, "a b\r\n", Pos::new(0, 2), Pos::new(0, 3));
    ed.set_newline("\r\n");
    cb.set_text("x\ny");
    view.emit_paste_clipboard();
    wait_for(2000, || ed.text() != "a b\r\n");
    let crlf = ed.text();
    r.check(
        "text pasted over a selection takes a CRLF note's line endings (FILE-01)",
        crlf == "a x\r\ny\r\n" && one_undo(ed, "a b\r\n"),
        || format!("{crlf:?}"),
    );
    cb.set_text("");
}

/// Ben, 2026-12-02 (§20 "Ordered lists are renumbered"): plain edits that
/// add or remove a line break renumber the lists they reach.
fn renumber_edits(ed: &LiveEditor, r: &mut Report) {
    let view = ed.view().clone();
    let b = ed.buffer();
    let note = "1. a\n2. b\n3. c\n";

    // A selection over a whole item, deleted.
    fresh(ed, note, Pos::new(1, 0), Pos::new(2, 0));
    view.emit_delete_from_cursor(relm4::gtk::DeleteType::Chars, 1);
    let deleted = ed.text();
    let cursor = selection(ed);
    let undone = one_undo(ed, note);
    b.redo();
    let redone = ed.text();
    r.check(
        "deleting a selected item renumbers the list, the cursor staying at the line's start; one undo restores it, redo renumbers again (ED-17, §20)",
        deleted == "1. a\n2. c\n"
            && cursor == (Pos::new(1, 0), Pos::new(1, 0))
            && undone
            && redone == "1. a\n2. c\n",
        || format!("{deleted:?} at {cursor:?}, undone {undone}, redo {redone:?}"),
    );

    // Backspace at a line's start joins it to the item above.
    fresh(ed, note, Pos::new(1, 0), Pos::new(1, 0));
    view.emit_backspace();
    let joined = ed.text();
    let at = selection(ed).1;
    let undone = one_undo(ed, note);
    r.check(
        "Backspace at an item's start joins it to the item above and renumbers the rest, as one undo step (ED-17, §20)",
        joined == "1. a2. b\n2. c\n" && at == Pos::new(0, 4) && undone,
        || format!("{joined:?} at {at:?}, undone {undone}"),
    );

    // The first item deleted: the list keeps its start (Ben, 2026-12-02),
    // and a sub-list stays one.
    fresh(ed, note, Pos::new(0, 0), Pos::new(1, 0));
    view.emit_delete_from_cursor(relm4::gtk::DeleteType::Chars, 1);
    let first = ed.text();
    let first_undone = one_undo(ed, note);
    let sub = "1. a\n   1. x\n   2. y\n2. b\n";
    fresh(ed, sub, Pos::new(1, 0), Pos::new(2, 0));
    view.emit_delete_from_cursor(relm4::gtk::DeleteType::Chars, 1);
    let sub_first = ed.text();
    let sub_undone = one_undo(ed, sub);
    r.check(
        "deleting a list's first item keeps the list's start number, a sub-list's too, as one undo step (ED-17, §20)",
        first == "1. b\n2. c\n"
            && first_undone
            && sub_first == "1. a\n   1. y\n2. b\n"
            && sub_undone,
        || format!("{first:?} undone {first_undone}, {sub_first:?} undone {sub_undone}"),
    );

    // GtkSourceView's move-lines and join-lines add and remove line
    // breaks too.
    fresh(ed, note, Pos::new(0, 2), Pos::new(0, 2));
    view.emit_by_name::<()>("move-lines", &[&true]);
    let moved = ed.text();
    let moved_undone = one_undo(ed, note);
    fresh(ed, note, Pos::new(0, 1), Pos::new(1, 1));
    view.emit_by_name::<()>("join-lines", &[]);
    let joined_lines = ed.text();
    let joined_undone = one_undo(ed, note);
    r.check(
        "GtkSourceView's move-lines and join-lines renumber the list, one undo step each (ED-17, §20)",
        moved == "1. b\n2. a\n3. c\n"
            && moved_undone
            && joined_lines == "1. a 2. b\n2. c\n"
            && joined_undone,
        || {
            format!(
                "{moved:?} undone {moved_undone}, {joined_lines:?} undone {joined_undone}"
            )
        },
    );

    // Two items pasted mid-list.
    let cb = view.clipboard();
    cb.set_text("2. x\n3. y\n");
    let short = "1. a\n2. b\n";
    fresh(ed, short, Pos::new(1, 0), Pos::new(1, 0));
    view.emit_paste_clipboard();
    wait_for(2000, || ed.text() != short);
    let pasted = ed.text();
    let at = selection(ed).1;
    let undone = one_undo(ed, short);
    cb.set_text("");
    r.check(
        "two items pasted into a list renumber the items after them, as one undo step (ED-17, §20)",
        pasted == "1. a\n2. x\n3. y\n4. b\n" && at == Pos::new(3, 0) && undone,
        || format!("{pasted:?} at {at:?}, undone {undone}"),
    );

    // Undo brings back the old numbers, even a hand-typed one, without
    // renumbering them.
    let typed = "1. a\n2. b\n7. c\n";
    fresh(ed, typed, Pos::new(1, 0), Pos::new(2, 0));
    view.emit_delete_from_cursor(relm4::gtk::DeleteType::Chars, 1);
    let deleted = ed.text();
    b.undo();
    let undone = ed.text();
    r.check(
        "undo restores the old numbers exactly and doesn't renumber (ED-17, §20)",
        deleted == "1. a\n2. c\n" && undone == typed,
        || format!("{deleted:?}, undone {undone:?}"),
    );

    // An edit in one line leaves a hand-typed number alone; so does a load.
    fresh(ed, "1. a\n2. b\n", Pos::new(1, 1), Pos::new(1, 1));
    view.emit_backspace();
    view.emit_insert_at_cursor("5");
    let hand = ed.text();
    // A loaded note, then typing in one line of its list.
    ed.load("1. a\n3. b\n");
    ed.reparse_now();
    ed.buffer()
        .place_cursor(&ed.view().iter_at(Pos::new(1, i32::MAX)));
    view.emit_insert_at_cursor("x");
    let loaded = ed.text();
    ed.replace_text("1. a\n4. b\n");
    let replaced = ed.text();
    // Burrow's own edit (a link rewrite or property edit) over lines.
    let own = "1. a\n2. b\n3. c\n";
    ed.load(own);
    ed.reparse_now();
    let applied = ed.apply_edits(own, &[(0..5, String::new())]);
    let rewritten = ed.text();
    r.check(
        "a number typed by hand, a loaded note typed in, a reload and Burrow's own edits aren't renumbered (ED-17, §20)",
        hand == "1. a\n5. b\n"
            && loaded == "1. a\n3. bx\n"
            && replaced == "1. a\n4. b\n"
            && applied
            && rewritten == "2. b\n3. c\n",
        || format!("{hand:?}, {loaded:?}, {replaced:?}, {applied} {rewritten:?}"),
    );

    // A number's width changes on the cursor's line (`12.` → `9.`, `9.` →
    // `10.`): the cursor stays with its text. Pasted over a selection on
    // one line (Burrow's paste) and at a cursor (GTK's).
    let narrow = "8. h\n9. i\n";
    cb.set_text("\n12. ");
    fresh(ed, narrow, Pos::new(1, 0), Pos::new(1, 3));
    view.emit_paste_clipboard();
    wait_for(2000, || ed.text() != narrow);
    let shrunk = ed.text();
    let shrunk_at = selection(ed);
    let shrunk_undone = one_undo(ed, narrow);
    cb.set_text("x\n9. ");
    fresh(ed, narrow, Pos::new(1, 3), Pos::new(1, 3));
    view.emit_paste_clipboard();
    wait_for(2000, || ed.text() != narrow);
    let grown = ed.text();
    let grown_at = selection(ed);
    let grown_undone = one_undo(ed, narrow);
    cb.set_text("");
    r.check(
        "a paste that changes a number's width on the cursor's line keeps the cursor with its text, over a selection or at a cursor, one undo step each (ED-17, §20)",
        shrunk == "8. h\n\n9. i\n"
            && shrunk_at == (Pos::new(2, 3), Pos::new(2, 3))
            && shrunk_undone
            && grown == "8. h\n9. x\n10. i\n"
            && grown_at == (Pos::new(2, 4), Pos::new(2, 4))
            && grown_undone,
        || {
            format!(
                "{shrunk:?} at {shrunk_at:?} undone {shrunk_undone}, {grown:?} at {grown_at:?} undone {grown_undone}"
            )
        },
    );

    // Review M1: a list in an HTML block isn't a list.
    let html = "<div>\n1. a\n2. b\n</div>\n";
    fresh(ed, html, Pos::new(1, 0), Pos::new(2, 0));
    view.emit_delete_from_cursor(relm4::gtk::DeleteType::Chars, 1);
    let in_html = ed.text();
    // Review I1: a list deleted whole gives its start to no other list.
    let two = "1. a\n2. b\n\npara\n\n5. x\n6. y\n";
    fresh(ed, two, Pos::new(0, 0), Pos::new(5, 0));
    view.emit_delete_from_cursor(relm4::gtk::DeleteType::Chars, 1);
    let whole = ed.text();
    r.check(
        "deleting lines in an HTML block, or a whole list before another, renumbers nothing (ED-17, §20)",
        in_html == "<div>\n2. b\n</div>\n" && whole == "5. x\n6. y\n",
        || format!("{in_html:?}, {whole:?}"),
    );

    // Lines in a code block are never renumbered.
    let code = "```\n1. a\n2. b\n5. c\n```\n";
    fresh(ed, code, Pos::new(2, 0), Pos::new(3, 0));
    view.emit_delete_from_cursor(relm4::gtk::DeleteType::Chars, 1);
    let in_code = ed.text();
    let undone = one_undo(ed, code);
    r.check(
        "deleting a line in a code block renumbers nothing (ED-17, §20)",
        in_code == "```\n1. a\n5. c\n```\n" && undone,
        || format!("{in_code:?}, undone {undone}"),
    );
}
