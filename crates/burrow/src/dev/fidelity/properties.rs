use crate::app::window::pane::apply_property_edit;
use crate::dev::harness::{Report, settle, type_text};
use crate::editor::LiveEditor;
use crate::note_header::NoteHeader;
use crate::properties::PropertiesBlock;
use burrow_core::frontmatter::{Parsed, PropType};
use burrow_core::markdown::Pos;
use relm4::gtk;
use sourceview5::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// The text field inside a property row.
fn row_entry(row: &gtk::Widget) -> Option<gtk::Entry> {
    let mut stack = vec![row.clone()];
    while let Some(w) = stack.pop() {
        if let Ok(entry) = w.clone().downcast::<gtk::Entry>() {
            return Some(entry);
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            stack.push(c);
        }
    }
    None
}

/// ED-05, ED-24, PROP-04, PROP-05, §20: an edit Burrow makes from the
/// properties block is never front matter being typed. It hides as usual
/// and the block hears about it at once: on an empty note (Add property's
/// first block) and while the user has typed front matter open.
pub(super) fn properties_block(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
    // Wired as the pane wires it.
    let block = PropertiesBlock::new();
    header.append_row(block.widget());
    let told = Rc::new(Cell::new(0));
    let (b, n) = (block.downgrade(), told.clone());
    ed.connect_front_matter(move |parsed| {
        n.set(n.get() + 1);
        if let Some(b) = b.upgrade() {
            b.show(parsed, &|_| None);
        }
    });
    let w = ed.downgrade();
    block.connect_edit(move |edit| {
        let Some(ed) = w.upgrade() else { return false };
        let applied = apply_property_edit(&ed, &edit);
        if let Err(refusal) = &applied {
            println!("info property edit refused: {refusal:?}");
        }
        applied.is_ok()
    });
    let keys = |block: &PropertiesBlock| -> Vec<String> {
        block
            .rows_for_checks()
            .into_iter()
            .map(|(k, _)| k)
            .collect()
    };
    let focus_in_row = |block: &PropertiesBlock, i: usize| -> bool {
        let rows = block.rows_for_checks();
        let focus = block.widget().root().and_then(|root| root.focus());
        rows.get(i)
            .zip(focus)
            .is_some_and(|((_, row), f)| f == *row || f.is_ancestor(row))
    };

    // A new note: the buffer is empty (NOTE-02).
    ed.load("");
    block.show(&Parsed::None, &|_| None);
    told.set(0);
    let added = block.add_property("due", PropType::Text);
    settle(ed, r);
    r.check(
        "Add property on an empty note writes the block",
        added.is_ok() && ed.text() == "---\ndue:\n---\n",
        || format!("result {added:?}, text {:?}", ed.text()),
    );
    r.check(
        "Add property on an empty note hides the new front matter",
        ed.with_model(|m| m.front_matter).is_some() && ed.hidden_or_styled_chars(1) > 0,
        || format!("model {:?}", ed.with_model(|m| m.front_matter)),
    );
    r.check(
        "Add property on an empty note shows the row",
        told.get() == 1 && keys(&block) == ["due"],
        || format!("told {} times, rows {:?}", told.get(), keys(&block)),
    );
    r.check(
        "Add property on an empty note focuses the new field",
        focus_in_row(&block, 0),
        || {
            let focus = block.widget().root().and_then(|root| root.focus());
            format!("focus on {:?}", focus.map(|f| f.type_().name()))
        },
    );
    ed.view().grab_focus();
    type_text(ed, "x");
    settle(ed, r);
    r.check(
        "typing after Add property on an empty note goes below the block",
        ed.text() == "---\ndue:\n---\nx" && ed.with_model(|m| m.front_matter).is_some(),
        || format!("text {:?}", ed.text()),
    );

    // A block typed from nothing stays open while the cursor is in it (§20)
    // and the block isn't told about it yet.
    let type_block = |r: &mut Report| {
        ed.load("---\ntitle: a\n\nBody\n");
        ed.view().grab_focus();
        ed.place_cursor(Pos::new(2, 0));
        type_text(ed, "---");
        settle(ed, r);
        ed.with_model(|m| m.front_matter).is_none()
    };

    // Add property then shows its row, and hides the block.
    let open = type_block(r);
    told.set(0);
    let added = block.add_property("due", PropType::Text);
    settle(ed, r);
    r.check(
        "Add property while typed front matter is open shows the row and hides it",
        open && added.is_ok()
            && ed.text() == "---\ntitle: a\ndue:\n---\nBody\n"
            && ed.with_model(|m| m.front_matter).is_some()
            && told.get() >= 1
            && keys(&block) == ["title", "due"]
            && focus_in_row(&block, 1),
        || {
            let text = ed.text();
            let (fm, rows) = (ed.with_model(|m| m.front_matter), keys(&block));
            let (told, focus) = (told.get(), focus_in_row(&block, 1));
            format!(
                "open {open}, result {added:?}, text {text:?}, front matter {fm:?}, \
                 told {told}, rows {rows:?}, focus on the row {focus}"
            )
        },
    );

    // A value edited in the block while typed front matter is open. The
    // block is given rows for the typed text here, as it would hold if it
    // had been told; under the old rule its field fell back to the old
    // value once focus left.
    let open = type_block(r);
    block.show(&burrow_core::frontmatter::parse(&ed.text()), &|_| None);
    let entry = block
        .rows_for_checks()
        .first()
        .filter(|(k, _)| k == "title")
        .and_then(|(_, row)| row_entry(row));
    let Some(entry) = entry.filter(|_| open) else {
        r.check(
            "a block edit while typed front matter is open goes in and hides it",
            false,
            || format!("open {open}, rows {:?}", keys(&block)),
        );
        return;
    };
    told.set(0);
    entry.grab_focus();
    entry.set_text("c");
    entry.emit_activate();
    settle(ed, r);
    r.check(
        "a block edit while typed front matter is open goes in and hides it",
        ed.text() == "---\ntitle: c\n---\nBody\n"
            && ed.with_model(|m| m.front_matter).is_some()
            && ed.cursor_pos() >= ed.first_body_pos(),
        || format!("text {:?}, cursor {:?}", ed.text(), ed.cursor_pos()),
    );
    ed.view().grab_focus();
    settle(ed, r);
    r.check(
        "the block is told at once, and the field keeps the value once focus leaves",
        told.get() >= 1 && entry.text() == "c" && ed.text() == "---\ntitle: c\n---\nBody\n",
        || {
            format!(
                "told {}, field {:?}, text {:?}",
                told.get(),
                entry.text(),
                ed.text()
            )
        },
    );
    block.widget().set_visible(false);
    chip_links(ed, header, r);
    chip_keys(ed, header, r);
}

/// The widgets under `root` (itself included) that `pick` keeps.
fn under(root: &gtk::Widget, pick: impl Fn(&gtk::Widget) -> bool) -> Vec<gtk::Widget> {
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        if pick(&w) {
            out.push(w.clone());
        }
        let mut child = w.last_child();
        while let Some(c) = child {
            child = c.prev_sibling();
            stack.push(c);
        }
    }
    out
}

/// A key as Burrow's key controllers on `w` get it. True: one took it.
fn press(w: &gtk::Widget, key: gtk::gdk::Key) -> bool {
    use gtk::glib::translate::IntoGlib;
    let controllers = w.observe_controllers();
    let mut taken = false;
    for i in 0..controllers.n_items() {
        if let Some(k) = controllers
            .item(i)
            .and_then(|c| c.downcast::<gtk::EventControllerKey>().ok())
        {
            let keyval: u32 = key.into_glib();
            taken |= k.emit_by_name::<bool>(
                "key-pressed",
                &[&keyval, &0u32, &gtk::gdk::ModifierType::empty()],
            );
        }
    }
    taken
}

/// NAV-06 and ED-16 from the keyboard: every Enter key on a focused tag
/// chip opens its tag, and the value suggestions under a chip entry wrap on
/// Up and Down (§20): nothing is selected at first, Down selects the top
/// row and Up the bottom one.
fn chip_keys(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
    use crate::editor::complete::Source;
    use gtk::gdk::Key;
    use std::cell::RefCell;
    let block = PropertiesBlock::new();
    header.append_row(block.widget());
    let tagged: Rc<RefCell<Vec<String>>> = Rc::default();
    let t = tagged.clone();
    block.set_lookup(crate::properties::Lookup {
        resolves: Box::new(|_| true),
        values: Box::new(|_| {
            Some(vec![
                ("alpha".to_string(), 3),
                ("beta".to_string(), 2),
                ("gamma".to_string(), 1),
            ])
        }),
        follow: Box::new(|_| {}),
        tag: Box::new(move |tag| t.borrow_mut().push(tag)),
        names: Box::new(Vec::new),
        stored_type: Box::new(|_| None),
        set_type: Box::new(|_, _| Ok(None)),
        links: Source {
            notes: Box::new(|_| None),
            resolves: Box::new(|_| true),
            headings: Box::new(|_| None),
            create: Box::new(|_| None),
        },
    });
    let note = "---\ntags: [a]\n---\nBody\n";
    ed.load(note);
    block.show(&burrow_core::frontmatter::parse(note), &|_| None);
    settle(ed, r);
    let row = (block.rows_for_checks().into_iter())
        .find(|(k, _)| k == "tags")
        .map(|(_, row)| row);
    let Some(row) = row else {
        r.check("a tags row shows", false, String::new);
        return;
    };

    let chip = under(&row, |w| w.type_().name() == "BurrowChip")
        .into_iter()
        .next();
    let mut opened = Vec::new();
    for key in [Key::Return, Key::KP_Enter, Key::ISO_Enter] {
        tagged.borrow_mut().clear();
        let took = chip.as_ref().is_some_and(|c| press(c, key));
        opened.push((key, took, tagged.borrow().clone()));
    }
    r.check(
        "Enter, keypad Enter and ISO_Enter on a tag chip open its tag",
        opened.iter().all(|(_, took, t)| *took && t == &["a"]),
        || format!("{opened:?}"),
    );

    let Some(entry) = row_entry(&row) else {
        r.check("a tags row has a chip entry", false, String::new);
        return;
    };
    entry.grab_focus();
    let list = || {
        under(block.widget().upcast_ref(), |w| {
            w.is::<gtk::Popover>() && w.has_css_class("chip-suggest") && w.is_visible()
        })
        .into_iter()
        .find_map(|p| {
            under(&p, |w| w.is::<gtk::ListBox>())
                .into_iter()
                .next()
                .and_downcast::<gtk::ListBox>()
        })
    };
    let selected = || -> Option<Option<i32>> {
        let l = list()?;
        Some(l.selected_row().map(|row| row.index()))
    };
    let e: gtk::Widget = entry.clone().upcast();
    // Down with the list closed opens it, nothing selected.
    press(&e, Key::Down);
    let at_first = selected();
    let n = list().map_or(0, |l| {
        under(l.upcast_ref(), |w| w.is::<gtk::ListBoxRow>()).len()
    });
    press(&e, Key::Up);
    let up_from_none = selected();
    press(&e, Key::Down);
    let down_wraps = selected();
    press(&e, Key::KP_Up);
    let up_wraps = selected();
    r.check(
        "property suggestions: nothing selected at first, Up selects the bottom row, and Up and Down wrap",
        n == 3
            && at_first == Some(None)
            && up_from_none == Some(Some(2))
            && down_wraps == Some(Some(0))
            && up_wraps == Some(Some(2)),
        || {
            format!(
                "{n} rows; at first {at_first:?}, Up {up_from_none:?}, Down {down_wraps:?}, Up {up_wraps:?}"
            )
        },
    );
    ed.view().grab_focus();
    settle(ed, r);
    block.widget().set_visible(false);
}

/// PROP-02: a link typed into a list's chip
/// entry, key by key, goes in as one item on Enter, a separator inside the
/// `[[…]]` included (a space in Tags, a comma in a List).
fn chip_links(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
    let block = PropertiesBlock::new();
    header.append_row(block.widget());
    let b = block.downgrade();
    ed.connect_front_matter(move |parsed| {
        if let Some(b) = b.upgrade() {
            b.show(parsed, &|_| None);
        }
    });
    let w = ed.downgrade();
    block.connect_edit(move |edit| {
        let Some(ed) = w.upgrade() else { return false };
        let applied = apply_property_edit(&ed, &edit);
        if let Err(refusal) = &applied {
            println!("info property edit refused: {refusal:?}");
        }
        applied.is_ok()
    });
    let start = "---\ntags: [a]\nsee: [x]\n---\nBody\n";
    for (key, typed, want) in [
        (
            "tags",
            "[[My note]]",
            "---\ntags: [a, \"[[My note]]\"]\nsee: [x]\n---\nBody\n",
        ),
        (
            "see",
            "[[Salt, pepper]]",
            "---\ntags: [a]\nsee: [x, \"[[Salt, pepper]]\"]\n---\nBody\n",
        ),
    ] {
        ed.load(start);
        block.show(&burrow_core::frontmatter::parse(start), &|_| None);
        let entry = (block.rows_for_checks().into_iter())
            .find(|(k, _)| k == key)
            .and_then(|(_, row)| row_entry(&row));
        let Some(entry) = entry else {
            r.check(
                &format!("a link typed into {key} is one item"),
                false,
                || "no chip entry".into(),
            );
            continue;
        };
        entry.grab_focus();
        // Key by key, as typing inserts it.
        for c in typed.chars() {
            let at = entry.position();
            let mut pos = at;
            entry.insert_text(&c.to_string(), &mut pos);
            entry.set_position(pos);
        }
        entry.emit_activate();
        settle(ed, r);
        r.check(
            &format!("a link typed into {key} is one item"),
            ed.text() == want && entry.text().is_empty(),
            || format!("text {:?}, entry {:?}", ed.text(), entry.text()),
        );
    }

    // ED-16 in values: `[[` in a List's entry opens the editor's link list;
    // Tags hold names, not links, so theirs doesn't.
    use crate::editor::complete::{Notes, Source, Suggestion};
    block.set_lookup(crate::properties::Lookup {
        resolves: Box::new(|_| true),
        values: Box::new(|_| Some(vec![("[[Weekly review]]".to_string(), 1)])),
        follow: Box::new(|_| {}),
        tag: Box::new(|_| {}),
        names: Box::new(Vec::new),
        stored_type: Box::new(|_| None),
        set_type: Box::new(|_, _| Ok(None)),
        links: Source {
            notes: Box::new(|_| {
                Some(Notes {
                    items: vec![Suggestion {
                        label: "Weekly review".into(),
                        positions: vec![0, 1, 2],
                        detail: String::new(),
                        insert: "Weekly review".into(),
                        alias: None,
                    }],
                    create: None,
                })
            }),
            resolves: Box::new(|_| true),
            headings: Box::new(|_| None),
            create: Box::new(|_| None),
        },
    });
    // The visible popovers of a CSS class in the block.
    let open = |class: &str| -> usize {
        let mut stack = vec![block.widget().clone()];
        let mut n = 0;
        while let Some(w) = stack.pop() {
            if w.is::<gtk::Popover>() && w.has_css_class(class) && w.is_visible() {
                n += 1;
            }
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                stack.push(c);
            }
        }
        n
    };
    let bad = crate::popover_anchor::audit(block.widget().upcast_ref());
    r.check(
        "every arrowed popover in the property block is start-aligned with no x offset (A1)",
        bad.is_empty(),
        || bad.join("; "),
    );
    // NAV-06 (§20): a tag chip's name is its click target; beside it is
    // the chip's (which selects it). Its name shows without links.
    ed.load(start);
    block.show(&burrow_core::frontmatter::parse(start), &|_| None);
    settle(ed, r);
    let texts: Vec<crate::properties::links::LinkText> = (block.rows_for_checks().into_iter())
        .filter(|(k, _)| k == "tags")
        .flat_map(|(_, row)| {
            let mut out = Vec::new();
            let mut stack = vec![row.clone()];
            while let Some(w) = stack.pop() {
                if let Ok(t) = w.clone().downcast::<crate::properties::links::LinkText>() {
                    out.push(t);
                }
                let mut child = w.first_child();
                while let Some(c) = child {
                    child = c.next_sibling();
                    stack.push(c);
                }
            }
            out
        })
        .collect();
    let on_text = texts.first().map(|t| {
        let (w, h) = (f64::from(t.width()), f64::from(t.height()));
        (
            t.label().label(),
            t.text_at(w / 2.0, h / 2.0),
            t.text_at(-4.0, h / 2.0),
        )
    });
    r.check(
        "a tag chip's name takes the tag click, beside it doesn't",
        on_text
            .as_ref()
            .is_some_and(|(l, mid, beside)| l == "a" && *mid && !*beside),
        || format!("{on_text:?}"),
    );
    for (key, opens) in [("see", true), ("tags", false)] {
        ed.load(start);
        block.show(&burrow_core::frontmatter::parse(start), &|_| None);
        let entry = (block.rows_for_checks().into_iter())
            .find(|(k, _)| k == key)
            .and_then(|(_, row)| row_entry(&row));
        let Some(entry) = entry else { continue };
        entry.grab_focus();
        for c in "[[Wee".chars() {
            let mut pos = entry.position();
            entry.insert_text(&c.to_string(), &mut pos);
            entry.set_position(pos);
        }
        settle(ed, r);
        let (links, values) = (
            open("wikilink-complete") - open("chip-suggest"),
            open("chip-suggest"),
        );
        r.check(
            &format!("[[ in {key} opens the link list: {opens}"),
            (links == 1) == opens && (!opens || values == 0),
            || format!("link lists open {links}, value lists open {values}"),
        );
        ed.view().grab_focus();
        settle(ed, r);
    }

    // §20 (R6): `]` steps over only the `]]` Burrow added, as in the
    // editor: not brackets the user wrote, nor a closer after Esc.
    ed.load(start);
    block.show(&burrow_core::frontmatter::parse(start), &|_| None);
    let entry = (block.rows_for_checks().into_iter())
        .find(|(k, _)| k == "see")
        .and_then(|(_, row)| row_entry(&row));
    if let Some(entry) = entry {
        entry.grab_focus();
        // Key by key: the controllers first, then the entry's own insert.
        let type_in = |text: &str| {
            for c in text.chars() {
                let key = {
                    use gtk::glib::translate::FromGlib;
                    // SAFETY: any keyval is a valid `Key`.
                    unsafe { gtk::gdk::Key::from_glib(gtk::gdk::unicode_to_keyval(c as u32)) }
                };
                if !press(entry.upcast_ref(), key) {
                    let mut pos = entry.position();
                    entry.insert_text(&c.to_string(), &mut pos);
                    entry.set_position(pos);
                }
            }
        };
        type_in("[[Wee]]");
        let stepped = (entry.text().to_string(), entry.position());
        entry.set_text("");
        type_in("[[Wee");
        press(entry.upcast_ref(), gtk::gdk::Key::Escape);
        type_in("]]");
        let after_esc = entry.text().to_string();
        entry.set_text("[[a]]");
        entry.set_position(3);
        type_in("]");
        let written = (entry.text().to_string(), entry.position());
        entry.set_text("");
        r.check(
            "a value's link: ] steps over only the ]] Burrow added",
            stepped == ("[[Wee]]".into(), 7)
                && after_esc == "[[Wee]]]]"
                && written == ("[[a]]]".into(), 4),
            || format!("typed {stepped:?}, after Esc {after_esc:?}, written {written:?}"),
        );
        ed.view().grab_focus();
        settle(ed, r);
    }
    block.widget().set_visible(false);
}
