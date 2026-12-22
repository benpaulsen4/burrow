//! The modal pickers' checks (NAV-04, NAV-02, NOTE-06; developer check, not a
//! user feature): the quick switcher and Move To… driven the way the keyboard
//! drives them, as steps of the layout probe (`layout::steps`), on the copy of
//! the sample vault the probe runs on. They read what the user sees (the rows,
//! which one is chosen, what has the focus, which note shows) and so hold for
//! any build of the dialogs.
//!
//! Keys reach the quick switcher as its key controller gets them
//! (`key-pressed`); Move To… takes its filter's own signals (`next-match`,
//! `previous-match`, `activate`), as the entry emits them for the arrows and
//! Enter.

use super::harness::{Report, all, find, pump};
use crate::app::vault::Vault;
use crate::app::window::{MoveMsg, WinMsg};
use relm4::adw::prelude::*;
use relm4::gtk::gdk;
use relm4::gtk::glib::translate::IntoGlib;
use relm4::{adw, gtk};
use std::path::PathBuf;

pub type Step = Box<dyn FnOnce(&Vault, &adw::ApplicationWindow, &mut Report)>;

/// The window the checks drive is window 1.
fn send(vault: &Vault, msg: WinMsg) {
    vault.send(crate::app::vault::WinId(1), msg);
}

/// The dialog up over the window.
fn dialog(win: &adw::ApplicationWindow) -> Option<adw::Dialog> {
    win.visible_dialog()
}

fn list_of(d: &adw::Dialog) -> Option<gtk::ListBox> {
    d.child().and_then(|c| find::<gtk::ListBox>(&c))
}

fn entry_of(d: &adw::Dialog) -> Option<gtk::SearchEntry> {
    d.child().and_then(|c| find::<gtk::SearchEntry>(&c))
}

/// The list's rows that show, in order.
fn rows(d: &adw::Dialog) -> Vec<gtk::ListBoxRow> {
    let Some(list) = list_of(d) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut child = list.first_child();
    while let Some(c) = child {
        if let Some(r) = c.downcast_ref::<gtk::ListBoxRow>()
            && r.is_visible()
        {
            out.push(r.clone());
        }
        child = c.next_sibling();
    }
    out
}

/// What a row says: its first label's text.
fn text_of(row: &gtk::ListBoxRow) -> String {
    all(row.upcast_ref())
        .into_iter()
        .find_map(|w| w.downcast::<gtk::Label>().ok())
        .map(|l| l.text().to_string())
        .unwrap_or_default()
}

/// The shown rows' texts.
fn texts(d: &adw::Dialog) -> Vec<String> {
    rows(d).iter().map(text_of).collect()
}

/// The chosen row's position among the shown rows.
fn chosen(d: &adw::Dialog) -> Option<usize> {
    let sel = list_of(d)?.selected_row()?;
    rows(d).iter().position(|r| *r == sel)
}

/// The chosen row's text.
fn chosen_text(d: &adw::Dialog) -> Option<String> {
    list_of(d)?.selected_row().as_ref().map(text_of)
}

/// The focus is in the dialog's entry.
fn entry_focused(d: &adw::Dialog) -> bool {
    let (Some(f), Some(e)) = (d.focus(), entry_of(d)) else {
        return false;
    };
    f == *e.upcast_ref::<gtk::Widget>() || f.is_ancestor(&e)
}

/// The focus is in the note page of the window.
fn focus_in_note(win: &adw::ApplicationWindow) -> bool {
    let page = find::<adw::NavigationSplitView>(win.upcast_ref()).and_then(|s| s.content());
    gtk::prelude::GtkWindowExt::focus(win)
        .is_some_and(|f| page.as_ref().is_some_and(|p| f.is_ancestor(p)))
}

/// Press `key` as the keyboard does: through the key controllers on the
/// dialog. Whether one took it.
fn press(d: &adw::Dialog, key: gdk::Key, mods: gdk::ModifierType) -> bool {
    let controllers = d.observe_controllers();
    let mut taken = false;
    for i in 0..controllers.n_items() {
        let Some(k) = controllers
            .item(i)
            .and_then(|o| o.downcast::<gtk::EventControllerKey>().ok())
        else {
            continue;
        };
        let keyval: u32 = key.into_glib();
        taken |= k.emit_by_name::<bool>("key-pressed", &[&keyval, &0u32, &mods]);
    }
    // What the dialog does with the key is done when the main loop has
    // run.
    pump(50);
    taken
}

/// Close what is up and open the quick switcher.
fn open_switcher(vault: &Vault, win: &adw::ApplicationWindow) {
    close_all(win);
    send(vault, WinMsg::QuickSwitcher);
}

fn close_all(win: &adw::ApplicationWindow) {
    while let Some(d) = win.visible_dialog() {
        if !d.close() {
            d.force_close();
        }
    }
}

/// Type `text` into the dialog's entry, replacing what is there.
fn type_into(win: &adw::ApplicationWindow, text: &str) {
    if let Some(e) = dialog(win).as_ref().and_then(entry_of) {
        e.set_text(text);
        e.set_position(-1);
    }
}

/// The note the window shows, by its title.
fn shown(win: &adw::ApplicationWindow) -> String {
    win.title().map(|t| t.to_string()).unwrap_or_default()
}

/// Windows other than `win`, closed; how many there were.
fn close_others(win: &adw::ApplicationWindow) -> usize {
    let others: Vec<gtk::Window> = relm4::main_application()
        .windows()
        .into_iter()
        .filter(|w| w.is::<adw::ApplicationWindow>() && w != win.upcast_ref::<gtk::Window>())
        .collect();
    for w in &others {
        w.close();
    }
    others.len()
}

/// The quick switcher's steps.
fn switcher(steps: &mut Vec<Step>) {
    // Opens over the window with the entry focused and no Create row for an
    // empty query.
    steps.push(Box::new(|v, w, _| open_switcher(v, w)));
    steps.push(Box::new(|_, w, r| {
        let d = dialog(w);
        r.check(
            "quick switcher: Ctrl+O opens it",
            d.as_ref()
                .is_some_and(|d| d.has_css_class("quick-switcher")),
            || format!("{:?}", d.as_ref().map(|d| d.type_().name())),
        );
        let Some(d) = d else { return };
        r.check(
            "quick switcher: the entry has the focus",
            entry_focused(&d),
            || format!("{:?}", d.focus().map(|f| f.type_().name())),
        );
        r.check(
            "quick switcher: an empty query offers no Create row",
            !rows(&d).iter().any(|r| r.widget_name() == "create"),
            || format!("{:?}", texts(&d)),
        );
        type_into(w, "e");
    }));
    // Arrows: the first result is chosen; Down and Up move, and wrap at
    // either end (§20).
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else { return };
        let all_rows = rows(&d);
        let n = all_rows.len();
        let create_last = all_rows.last().is_some_and(|r| r.widget_name() == "create");
        r.check(
            "quick switcher: a query lists notes and Create note last",
            n >= 3 && create_last,
            || format!("{:?}", texts(&d)),
        );
        r.check(
            "quick switcher: the first result is chosen",
            chosen(&d) == Some(0),
            || format!("{:?}", chosen(&d)),
        );
        let none = gdk::ModifierType::empty();
        press(&d, gdk::Key::Down, none);
        r.check(
            "quick switcher: Down chooses the next row",
            chosen(&d) == Some(1),
            || format!("{:?}", chosen(&d)),
        );
        press(&d, gdk::Key::Up, none);
        r.check(
            "quick switcher: Up chooses the one before",
            chosen(&d) == Some(0),
            || format!("{:?}", chosen(&d)),
        );
        press(&d, gdk::Key::Up, none);
        r.check(
            "quick switcher: Up at the top wraps to Create note",
            chosen(&d) == Some(n - 1) && chosen_text(&d).is_some_and(|t| t.contains("Create")),
            || format!("{:?} {:?}", chosen(&d), chosen_text(&d)),
        );
        press(&d, gdk::Key::KP_Down, none);
        r.check(
            "quick switcher: Down at the end wraps to the first row",
            chosen(&d) == Some(0),
            || format!("{:?}", chosen(&d)),
        );
        // Esc closes it and the focus goes back to the note.
        let esc = press(&d, gdk::Key::Escape, gdk::ModifierType::empty());
        r.check("quick switcher: Esc takes the key", esc, String::new);
    }));
    steps.push(Box::new(|_, w, r| {
        r.check(
            "quick switcher: Esc closes it",
            dialog(w).is_none(),
            String::new,
        );
        r.check(
            "quick switcher: after Esc the focus is in the note",
            focus_in_note(w),
            || {
                format!(
                    "{:?}",
                    gtk::prelude::GtkWindowExt::focus(w).map(|f| f.type_().name())
                )
            },
        );
    }));
    // Enter opens the chosen note, here.
    steps.push(Box::new(|v, w, _| {
        open_switcher(v, w);
    }));
    steps.push(Box::new(|_, w, _| type_into(w, "nas")));
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else { return };
        r.check(
            "quick switcher: a title matches as typed",
            texts(&d).first().is_some_and(|t| t == "NAS"),
            || format!("{:?}", texts(&d)),
        );
        r.check(
            "quick switcher: no Create row for a title that exists",
            !rows(&d).iter().any(|r| r.widget_name() == "create"),
            || format!("{:?}", texts(&d)),
        );
        let taken = press(&d, gdk::Key::Return, gdk::ModifierType::empty());
        r.check("quick switcher: Enter takes the key", taken, String::new);
    }));
    steps.push(Box::new(|_, w, r| {
        r.check(
            "quick switcher: Enter closes it",
            dialog(w).is_none(),
            String::new,
        );
        r.check(
            "quick switcher: Enter opens the chosen note here",
            shown(w) == "NAS",
            || shown(w),
        );
        r.check(
            "quick switcher: after Enter the focus is in the note",
            focus_in_note(w),
            || {
                format!(
                    "{:?}",
                    gtk::prelude::GtkWindowExt::focus(w).map(|f| f.type_().name())
                )
            },
        );
    }));
    // Shift+Enter opens it in a new window.
    steps.push(Box::new(|v, w, _| open_switcher(v, w)));
    steps.push(Box::new(|_, w, _| type_into(w, "network")));
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else { return };
        let taken = press(&d, gdk::Key::Return, gdk::ModifierType::SHIFT_MASK);
        r.check(
            "quick switcher: Shift+Enter takes the key",
            taken,
            String::new,
        );
    }));
    steps.push(Box::new(|_, w, r| {
        r.check(
            "quick switcher: Shift+Enter closes it",
            dialog(w).is_none(),
            String::new,
        );
        r.check(
            "quick switcher: Shift+Enter leaves this window's note",
            shown(w) == "NAS",
            || shown(w),
        );
        let n = close_others(w);
        r.check(
            "quick switcher: Shift+Enter opens a new window",
            n == 1,
            || format!("{n} other windows"),
        );
    }));
    // Create: Enter on the Create row, and Ctrl+Enter whatever is chosen.
    steps.push(Box::new(|v, w, _| open_switcher(v, w)));
    steps.push(Box::new(|_, w, _| type_into(w, "Brand new idea")));
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else { return };
        r.check(
            "quick switcher: a name that matches nothing offers Create note",
            chosen_text(&d).is_some_and(|t| t.contains("Create note")),
            || format!("{:?}", texts(&d)),
        );
        press(&d, gdk::Key::Return, gdk::ModifierType::empty());
    }));
    steps.push(Box::new(|_, w, r| {
        r.check(
            "quick switcher: Enter on Create note makes the note",
            shown(w) == "Brand new idea",
            || shown(w),
        );
    }));
    steps.push(Box::new(|v, w, _| open_switcher(v, w)));
    steps.push(Box::new(|_, w, _| type_into(w, "nas")));
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else { return };
        // A note is chosen; Ctrl+Enter makes the typed name all the same,
        // and a name that exists opens its note.
        r.check(
            "quick switcher: a note is chosen before Ctrl+Enter",
            chosen_text(&d).is_some_and(|t| t == "NAS"),
            || format!("{:?}", chosen_text(&d)),
        );
        press(&d, gdk::Key::Return, gdk::ModifierType::CONTROL_MASK);
    }));
    steps.push(Box::new(|_, w, r| {
        r.check(
            "quick switcher: Ctrl+Enter on a name that exists opens its note",
            shown(w) == "NAS" && dialog(w).is_none(),
            || shown(w),
        );
    }));
    steps.push(Box::new(|v, w, _| open_switcher(v, w)));
    steps.push(Box::new(|_, w, _| type_into(w, "Fresh idea")));
    steps.push(Box::new(|_, w, _| {
        let Some(d) = dialog(w) else { return };
        press(&d, gdk::Key::Return, gdk::ModifierType::CONTROL_MASK);
    }));
    steps.push(Box::new(|_, w, r| {
        r.check(
            "quick switcher: Ctrl+Enter makes the typed name",
            shown(w) == "Fresh idea",
            || shown(w),
        );
    }));
}

/// A note's file on disk, in the vault.
fn on_disk(v: &Vault, rel: &str) -> bool {
    v.root().join(rel).exists()
}

/// The filter's own signal, as the arrows and Enter emit it, and what the
/// dialog does with it.
fn emit(d: &adw::Dialog, signal: &str) {
    if let Some(e) = entry_of(d) {
        e.emit_by_name::<()>(signal, &[]);
    }
    pump(50);
}

/// A button of the dialog by its label.
fn button(d: &adw::Dialog, label: &str) -> Option<gtk::Button> {
    d.child().and_then(|c| {
        all(&c)
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Button>().ok())
            .find(|b| b.label().as_deref() == Some(label))
    })
}

/// The "already has an item" line, when it shows.
fn taken_line(d: &adw::Dialog) -> Option<String> {
    d.child().and_then(|c| {
        all(&c)
            .into_iter()
            .filter_map(|w| w.downcast::<gtk::Label>().ok())
            .find(|l| l.has_css_class("error") && l.is_visible())
            .map(|l| l.text().to_string())
    })
}

/// Move To…'s steps.
fn move_to(steps: &mut Vec<Step>) {
    // A clash for the name: Work has an NAS already.
    steps.push(Box::new(|v, _, _| {
        std::fs::write(v.root().join("Work/NAS.md"), "x\n").ok();
    }));
    steps.push(Box::new(|v, w, _| {
        close_all(w);
        send(
            v,
            WinMsg::Move(MoveMsg::MoveTo(PathBuf::from("Homelab/NAS.md"))),
        );
    }));
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else {
            r.check("move: Move To… opens", false, String::new);
            return;
        };
        r.check(
            "move: the title names the item",
            d.title() == "Move “NAS”",
            || d.title().to_string(),
        );
        let t = texts(&d);
        r.check(
            "move: the folders are listed, the root first",
            t.first().is_some_and(|t| t == "Vault root")
                && t.iter().any(|t| t == "Journal")
                && t.iter().any(|t| t == "Work/Clients"),
            || format!("{t:?}"),
        );
        r.check(
            "move: the first folder that can be chosen is chosen",
            chosen_text(&d).is_some_and(|t| t == "Vault root"),
            || format!("{:?}", chosen_text(&d)),
        );
        let here = rows(&d)
            .into_iter()
            .find(|r| text_of(r) == "Homelab")
            .is_some_and(|r| r.has_css_class("dim-label") && !r.is_selectable());
        r.check(
            "move: the item's own folder is dimmed and can't be chosen",
            here,
            String::new,
        );
        r.check("move: the filter has the focus", entry_focused(&d), || {
            format!("{:?}", d.focus().map(|f| f.type_().name()))
        });
        r.check(
            "move: Move can be pressed",
            button(&d, "Move").is_some_and(|b| b.is_sensitive()),
            String::new,
        );
        type_into(w, "work");
    }));
    // The filter keeps what matches and chooses its first; a name that is
    // taken there blocks Move and says so.
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else { return };
        r.check(
            "move: the filter keeps the folders that match",
            texts(&d) == ["Work", "Work/Clients", "Work/Clients/Acme Corporation"],
            || format!("{:?}", texts(&d)),
        );
        r.check(
            "move: the first folder that shows is chosen",
            chosen_text(&d).is_some_and(|t| t == "Work"),
            || format!("{:?}", chosen_text(&d)),
        );
        r.check(
            "move: a taken name blocks Move",
            button(&d, "Move").is_some_and(|b| !b.is_sensitive()),
            String::new,
        );
        r.check(
            "move: a taken name is said",
            taken_line(&d).is_some_and(|t| t == "“Work” already has an item with this name"),
            || format!("{:?}", taken_line(&d)),
        );
        // Down, as the filter's key does.
        emit(&d, "next-match");
        r.check(
            "move: Down chooses the next folder that shows",
            chosen_text(&d).is_some_and(|t| t == "Work/Clients"),
            || format!("{:?}", chosen_text(&d)),
        );
        r.check(
            "move: a free name allows Move",
            button(&d, "Move").is_some_and(|b| b.is_sensitive()) && taken_line(&d).is_none(),
            String::new,
        );
        emit(&d, "next-match");
        emit(&d, "next-match");
        r.check(
            "move: Down at the end wraps to the first folder that shows",
            chosen_text(&d).is_some_and(|t| t == "Work"),
            || format!("{:?}", chosen_text(&d)),
        );
        emit(&d, "previous-match");
        r.check(
            "move: Up at the top wraps to the last folder that shows",
            chosen_text(&d).is_some_and(|t| t == "Work/Clients/Acme Corporation"),
            || format!("{:?}", chosen_text(&d)),
        );
        emit(&d, "previous-match");
        r.check(
            "move: Up chooses the one before",
            chosen_text(&d).is_some_and(|t| t == "Work/Clients"),
            || format!("{:?}", chosen_text(&d)),
        );
        // Up and Enter in one turn, before the dialog has caught up with the
        // choice: Enter must not move into a folder where the name is taken.
        if let Some(e) = entry_of(&d) {
            e.emit_by_name::<()>("previous-match", &[]);
            e.emit_by_name::<()>("activate", &[]);
        }
        pump(50);
        r.check(
            "move: Enter right after Up doesn't confirm a taken name",
            dialog(w).is_some() && chosen_text(&d).is_some_and(|t| t == "Work"),
            || format!("{:?}", chosen_text(&d)),
        );
        emit(&d, "next-match");
        // Clearing the filter keeps the choice while it shows.
        type_into(w, "");
    }));
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else { return };
        r.check(
            "move: clearing the filter lists every folder and keeps the choice",
            texts(&d).len() == 7 && chosen_text(&d).is_some_and(|t| t == "Work/Clients"),
            || format!("{:?} {:?}", texts(&d), chosen_text(&d)),
        );
        type_into(w, "zzz");
    }));
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else { return };
        r.check(
            "move: a filter that matches nothing lists nothing and chooses nothing",
            texts(&d).is_empty()
                && chosen_text(&d).is_none()
                && button(&d, "Move").is_some_and(|b| !b.is_sensitive()),
            || format!("{:?} {:?}", texts(&d), chosen_text(&d)),
        );
        type_into(w, "clients");
    }));
    // Enter in the filter moves it.
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else { return };
        r.check(
            "move: the first match is chosen again",
            chosen_text(&d).is_some_and(|t| t == "Work/Clients"),
            || format!("{:?}", chosen_text(&d)),
        );
        emit(&d, "activate");
    }));
    steps.push(Box::new(|_, w, r| {
        r.check("move: Enter closes it", dialog(w).is_none(), String::new);
        r.check(
            "move: after Enter the focus is in the note",
            focus_in_note(w),
            || {
                format!(
                    "{:?}",
                    gtk::prelude::GtkWindowExt::focus(w).map(|f| f.type_().name())
                )
            },
        );
    }));
    // The move runs on a worker.
    steps.push(Box::new(|_, _, _| {}));
    steps.push(Box::new(|v, _, r| {
        r.check(
            "move: Enter moves the note into the folder",
            on_disk(v, "Work/Clients/NAS.md") && !on_disk(v, "Homelab/NAS.md"),
            String::new,
        );
    }));
    // The Move button.
    steps.push(Box::new(|v, w, _| {
        close_all(w);
        send(
            v,
            WinMsg::Move(MoveMsg::MoveTo(PathBuf::from("Homelab/Network notes.md"))),
        );
    }));
    steps.push(Box::new(|_, w, _| type_into(w, "journal")));
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else { return };
        r.check(
            "move: the filter chose Journal",
            chosen_text(&d).is_some_and(|t| t == "Journal"),
            || format!("{:?}", chosen_text(&d)),
        );
        if let Some(b) = button(&d, "Move") {
            b.emit_clicked();
        }
    }));
    steps.push(Box::new(|_, w, r| {
        r.check("move: Move closes it", dialog(w).is_none(), String::new);
    }));
    steps.push(Box::new(|v, _, r| {
        r.check(
            "move: Move moves the note into the folder",
            on_disk(v, "Journal/Network notes.md") && !on_disk(v, "Homelab/Network notes.md"),
            String::new,
        );
    }));
    // A double click, or Enter on a line, is the same.
    steps.push(Box::new(|v, w, _| {
        close_all(w);
        send(
            v,
            WinMsg::Move(MoveMsg::MoveTo(PathBuf::from("Shopping list.md"))),
        );
    }));
    steps.push(Box::new(|_, w, _| type_into(w, "recipes")));
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else { return };
        let row = list_of(&d).and_then(|l| l.selected_row());
        r.check(
            "move: the filter chose Recipes",
            row.as_ref().is_some_and(|r| text_of(r) == "Recipes"),
            || format!("{:?}", chosen_text(&d)),
        );
        if let (Some(l), Some(row)) = (list_of(&d), row) {
            l.emit_by_name::<()>("row-activated", &[&row]);
        }
    }));
    steps.push(Box::new(|_, w, r| {
        r.check(
            "move: activating a line closes it",
            dialog(w).is_none(),
            String::new,
        );
    }));
    steps.push(Box::new(|v, _, r| {
        r.check(
            "move: activating a line moves the note",
            on_disk(v, "Recipes/Shopping list.md") && !on_disk(v, "Shopping list.md"),
            String::new,
        );
    }));
    // Cancel moves nothing and closes it.
    steps.push(Box::new(|v, w, _| {
        close_all(w);
        send(
            v,
            WinMsg::Move(MoveMsg::MoveTo(PathBuf::from("Book recommendations.md"))),
        );
    }));
    steps.push(Box::new(|_, w, _| {
        let Some(d) = dialog(w) else { return };
        if let Some(b) = button(&d, "Cancel") {
            b.emit_clicked();
        }
    }));
    steps.push(Box::new(|v, w, r| {
        r.check("move: Cancel closes it", dialog(w).is_none(), String::new);
        r.check(
            "move: after Cancel the focus is in the note",
            focus_in_note(w),
            || {
                format!(
                    "{:?}",
                    gtk::prelude::GtkWindowExt::focus(w).map(|f| f.type_().name())
                )
            },
        );
        r.check(
            "move: Cancel moves nothing",
            on_disk(v, "Book recommendations.md"),
            String::new,
        );
    }));
    // A second request while one dialog is up is ignored: it must not
    // replace the first dialog's controller, or closing the first would send
    // to a component that is gone and abort.
    steps.push(Box::new(|v, w, _| {
        close_all(w);
        send(
            v,
            WinMsg::Move(MoveMsg::MoveTo(PathBuf::from("Book recommendations.md"))),
        );
    }));
    steps.push(Box::new(|v, _, _| {
        send(
            v,
            WinMsg::Move(MoveMsg::MoveTo(PathBuf::from("Work/NAS.md"))),
        );
    }));
    steps.push(Box::new(|_, w, r| {
        let Some(d) = dialog(w) else {
            r.check("move: the first dialog stays up", false, String::new);
            return;
        };
        r.check(
            "move: a second request leaves the first dialog",
            d.title() == "Move “Book recommendations”",
            || d.title().to_string(),
        );
        if let Some(b) = button(&d, "Cancel") {
            b.emit_clicked();
        }
    }));
    steps.push(Box::new(|_, w, r| {
        r.check(
            "move: a second request opens no second dialog",
            dialog(w).is_none(),
            String::new,
        );
    }));
}

/// Every step of the pickers' checks, in order.
pub fn steps() -> Vec<Step> {
    let mut s: Vec<Step> = Vec::new();
    switcher(&mut s);
    move_to(&mut s);
    s
}
