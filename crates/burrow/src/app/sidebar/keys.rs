//! The tree's keys (NAV-01, NAV-02, NAV-03): Enter, Shift+Enter, F2 and
//! Delete go through a key controller on the list, so they only count while
//! the tree has focus. Enter is here because the list items aren't
//! activatable (`rows::row_click`). Delete is never a window shortcut: it
//! would delete notes while you type. The Menu key and Shift+F10 open the
//! row's context menu. And the focus leaving the tree takes the highlight
//! back to the open note.

use super::menus::ContextMenus;
use super::tags::tag_entry;
use super::tree::{SidebarItem, find_row, row_item};
use super::{Handler, SidebarEvent};
use relm4::gtk::gdk::{Key, ModifierType};
use relm4::gtk::prelude::*;
use relm4::gtk::{self, glib};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// The selected list item, as the keys see it.
#[derive(Debug, Clone, PartialEq)]
enum Selected {
    /// No row, or the Tags heading.
    Nothing,
    /// A New Folder row.
    NewFolder,
    /// A Tags section row.
    Tag(String),
    /// A tree row.
    Row { rel: PathBuf, folder: bool },
}

/// What a key pressed with the tree focused does.
#[derive(Debug, Clone, PartialEq)]
enum KeyAction {
    /// Not ours: the key goes on.
    Pass,
    /// Swallowed, doing nothing.
    Stop,
    /// Focus and select the list item at this position.
    Hop(u32),
    /// The selected row's context menu (or the root's).
    Menu,
    /// Open or close the selected folder, as GTK's "activate" does.
    Toggle,
    /// Ask the window.
    Event(SidebarEvent),
}

/// What `key` with `mods` (the default modifier mask applied) does, with
/// `tree_n` tree rows and `list_n` list items (the Tags section after the
/// tree), the list item at `at` selected and being `selected`. `open_row`
/// is where the open note's row is, if it is showing.
fn key_action(
    key: Key,
    mods: ModifierType,
    (tree_n, list_n, at): (u32, u32, u32),
    selected: &Selected,
    open_row: impl FnOnce() -> Option<u32>,
) -> KeyAction {
    let menu_key = key == Key::Menu || (key == Key::F10 && mods == ModifierType::SHIFT_MASK);
    let enter = matches!(key, Key::Return | Key::KP_Enter | Key::ISO_Enter);
    // The Tags heading isn't a row to pick, so it can't take focus, and the
    // keys step over it (NAV-01): Down on the tree's last row and Tab in the
    // tree go to the first tag; Up on the first tag goes to the tree's last
    // row, and Shift+Tab on a tag to the open note's row (else the first).
    if list_n > tree_n + 1 {
        let first_tag = tree_n + 1;
        let in_tree = at == gtk::INVALID_LIST_POSITION || at < tree_n;
        let shift_tab = key == Key::ISO_Left_Tab
            || (matches!(key, Key::Tab | Key::KP_Tab) && mods == ModifierType::SHIFT_MASK);
        let to = match key {
            Key::Down | Key::KP_Down if mods.is_empty() && at.wrapping_add(1) == tree_n => {
                Some(first_tag)
            }
            Key::Tab | Key::KP_Tab if mods.is_empty() && in_tree => Some(first_tag),
            Key::Up | Key::KP_Up if mods.is_empty() && at == first_tag => tree_n.checked_sub(1),
            _ if shift_tab && !in_tree && tree_n > 0 => Some(open_row().unwrap_or(0)),
            _ => None,
        };
        if let Some(to) = to {
            return KeyAction::Hop(to);
        }
    }
    let (rel, folder) = match selected {
        // A Tags section row: Enter opens its filter (NAV-06); it has no
        // menu, and nothing else here is for it.
        Selected::Tag(name) => {
            return if enter && (mods.is_empty() || mods == ModifierType::SHIFT_MASK) {
                KeyAction::Event(SidebarEvent::Tag(name.clone()))
            } else if menu_key {
                KeyAction::Stop
            } else {
                KeyAction::Pass
            };
        }
        _ if menu_key => return KeyAction::Menu,
        Selected::Nothing | Selected::NewFolder => return KeyAction::Pass,
        Selected::Row { rel, folder } => (rel.clone(), *folder),
    };
    if matches!(key, Key::Delete | Key::KP_Delete) && mods.is_empty() {
        return KeyAction::Event(SidebarEvent::Trash(rel));
    }
    if enter && mods.is_empty() {
        return if folder {
            KeyAction::Toggle
        } else {
            KeyAction::Event(SidebarEvent::Open(rel))
        };
    }
    // F2 on a folder row renames the folder (NAV-03). Always stopped here: it
    // would otherwise bubble up to the window's own F2 and rename the open
    // note.
    if folder {
        return if key == Key::F2 && mods.is_empty() {
            KeyAction::Event(SidebarEvent::RenameFolder(rel))
        } else {
            KeyAction::Pass
        };
    }
    match (key, mods) {
        (_, ModifierType::SHIFT_MASK) if enter => {
            KeyAction::Event(SidebarEvent::OpenInNewWindow(rel))
        }
        (Key::F2, m) if m.is_empty() => KeyAction::Event(SidebarEvent::Rename(rel)),
        _ => KeyAction::Pass,
    }
}

/// Whether the tree itself has keyboard focus: the list or one of its rows,
/// and not an entry or popover inside a row (the rename popover's name
/// field takes Delete as a character, never as "trash").
fn plain_tree_focus(list: &gtk::ListView) -> bool {
    let list: &gtk::Widget = list.upcast_ref();
    let mut w = list.root().and_then(|r| r.focus());
    while let Some(cur) = w {
        if cur.is::<gtk::Popover>() || cur.is::<gtk::Editable>() {
            return false;
        }
        if &cur == list {
            return true;
        }
        w = cur.parent();
    }
    false
}

/// The tree's key and focus controllers.
#[derive(Clone)]
pub(super) struct Keys {
    pub(super) model: gtk::TreeListModel,
    pub(super) selection: gtk::SingleSelection,
    /// The tree's rows, then the Tags section's.
    pub(super) flat: gtk::FlattenListModel,
    /// The window's open note: the row the highlight returns to.
    pub(super) open: Rc<RefCell<Option<PathBuf>>>,
    pub(super) context: ContextMenus,
    pub(super) on: Handler,
}

impl Keys {
    /// The key controller for `list`.
    pub(super) fn controller(self, list: &gtk::ListView) -> gtk::EventControllerKey {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let list = list.downgrade();
        keys.connect_key_pressed(move |_, key, _, mods| {
            let mods = mods & gtk::accelerator_get_default_mod_mask();
            match list.upgrade().filter(plain_tree_focus) {
                Some(list) => self.key_pressed(&list, key, mods),
                None => glib::Propagation::Proceed,
            }
        });
        keys
    }

    fn key_pressed(&self, list: &gtk::ListView, key: Key, mods: ModifierType) -> glib::Propagation {
        let at = self.selection.selected();
        let row = self.model.row(at);
        let item = row.as_ref().and_then(row_item);
        let selected = self.selected(at, item.as_ref());
        let span = (self.model.n_items(), self.flat.n_items(), at);
        let open_row = || {
            self.open
                .borrow()
                .as_deref()
                .and_then(|rel| find_row(&self.model, rel))
                .map(|r| r.position())
        };
        match key_action(key, mods, span, &selected, open_row) {
            KeyAction::Pass => return glib::Propagation::Proceed,
            KeyAction::Stop => {}
            KeyAction::Hop(to) => {
                let flags = gtk::ListScrollFlags::FOCUS | gtk::ListScrollFlags::SELECT;
                list.scroll_to(to, flags, None);
            }
            KeyAction::Menu => self.context.key_menu(list, item),
            KeyAction::Toggle => {
                if let Some(row) = row {
                    row.set_expanded(!row.is_expanded());
                }
            }
            KeyAction::Event(ev) => (self.on)(ev),
        }
        glib::Propagation::Stop
    }

    /// What the list item at `at`, whose tree row (if any) is `item`, is.
    fn selected(&self, at: u32, item: Option<&SidebarItem>) -> Selected {
        if let Some(entry) = self.flat.item(at).as_ref().and_then(tag_entry) {
            return Selected::Tag(entry.name);
        }
        match item {
            None => Selected::Nothing,
            Some(i) if i.is_placeholder() => Selected::NewFolder,
            Some(i) => Selected::Row {
                rel: i.rel(),
                folder: i.is_folder(),
            },
        }
    }

    /// Arrowing through the tree moves the selection; once focus leaves it,
    /// the highlight goes back to the open note (NAV-01). A selected folder
    /// stays: it is where a new note goes (NOTE-02).
    pub(super) fn focus_controller(self) -> gtk::EventControllerFocus {
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(move |_| self.focus_left());
        focus
    }

    fn focus_left(&self) {
        let (m, sel) = (&self.model, &self.selection);
        let item = m.row(sel.selected()).as_ref().and_then(row_item);
        if item.is_some_and(|i| i.is_folder()) {
            return;
        }
        let want = self
            .open
            .borrow()
            .as_deref()
            .and_then(|rel| find_row(m, rel))
            .map_or(gtk::INVALID_LIST_POSITION, |r| r.position());
        if sel.selected() != want {
            sel.set_selected(want);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: u32 = gtk::INVALID_LIST_POSITION;

    fn note(rel: &str) -> Selected {
        Selected::Row {
            rel: rel.into(),
            folder: false,
        }
    }

    fn folder(rel: &str) -> Selected {
        Selected::Row {
            rel: rel.into(),
            folder: true,
        }
    }

    fn act(key: Key, mods: ModifierType, selected: &Selected) -> KeyAction {
        // Five tree rows, no tags, the third selected.
        key_action(key, mods, (5, 5, 2), selected, || None)
    }

    fn ev(e: SidebarEvent) -> KeyAction {
        KeyAction::Event(e)
    }

    const NO: ModifierType = ModifierType::empty();
    const SHIFT: ModifierType = ModifierType::SHIFT_MASK;
    const CTRL: ModifierType = ModifierType::CONTROL_MASK;

    #[test]
    fn keys_on_a_note_open_rename_and_trash_it() {
        let n = note("F/a.md");
        assert_eq!(
            act(Key::Return, NO, &n),
            ev(SidebarEvent::Open("F/a.md".into()))
        );
        assert_eq!(
            act(Key::KP_Enter, NO, &n),
            ev(SidebarEvent::Open("F/a.md".into()))
        );
        assert_eq!(
            act(Key::Return, SHIFT, &n),
            ev(SidebarEvent::OpenInNewWindow("F/a.md".into()))
        );
        assert_eq!(
            act(Key::F2, NO, &n),
            ev(SidebarEvent::Rename("F/a.md".into()))
        );
        assert_eq!(
            act(Key::Delete, NO, &n),
            ev(SidebarEvent::Trash("F/a.md".into()))
        );
        // With other modifiers, and other keys: not ours.
        assert_eq!(act(Key::Delete, CTRL, &n), KeyAction::Pass);
        assert_eq!(act(Key::Return, CTRL, &n), KeyAction::Pass);
        assert_eq!(act(Key::Down, NO, &n), KeyAction::Pass);
    }

    #[test]
    fn keys_on_a_folder_toggle_rename_and_trash_it() {
        let f = folder("F");
        assert_eq!(act(Key::Return, NO, &f), KeyAction::Toggle);
        assert_eq!(
            act(Key::F2, NO, &f),
            ev(SidebarEvent::RenameFolder("F".into()))
        );
        assert_eq!(
            act(Key::Delete, NO, &f),
            ev(SidebarEvent::Trash("F".into()))
        );
        // Shift+Enter opens no folder in a new window.
        assert_eq!(act(Key::Return, SHIFT, &f), KeyAction::Pass);
    }

    #[test]
    fn the_menu_key_and_shift_f10_open_a_menu_on_any_tree_row_or_none() {
        for s in [
            note("a.md"),
            folder("F"),
            Selected::NewFolder,
            Selected::Nothing,
        ] {
            assert_eq!(act(Key::Menu, NO, &s), KeyAction::Menu);
            assert_eq!(act(Key::F10, SHIFT, &s), KeyAction::Menu);
        }
        assert_eq!(act(Key::F10, NO, &note("a.md")), KeyAction::Pass);
    }

    #[test]
    fn nothing_and_a_new_folder_row_take_no_other_key() {
        for s in [Selected::NewFolder, Selected::Nothing] {
            for k in [Key::Return, Key::F2, Key::Delete] {
                assert_eq!(act(k, NO, &s), KeyAction::Pass);
            }
        }
    }

    #[test]
    fn a_tag_row_takes_enter_and_swallows_the_menu_key() {
        let t = Selected::Tag("homelab".into());
        let tag = ev(SidebarEvent::Tag("homelab".into()));
        assert_eq!(act(Key::Return, NO, &t), tag);
        assert_eq!(act(Key::Return, SHIFT, &t), tag);
        assert_eq!(act(Key::Menu, NO, &t), KeyAction::Stop);
        assert_eq!(act(Key::Delete, NO, &t), KeyAction::Pass);
        assert_eq!(act(Key::F2, NO, &t), KeyAction::Pass);
    }

    #[test]
    fn the_keys_step_over_the_tags_heading() {
        // Five tree rows, the heading at 5, tags at 6 and 7.
        let span = |at| (5, 8, at);
        let k = |key, mods, at, open: Option<u32>| {
            key_action(key, mods, span(at), &note("a.md"), || open)
        };
        assert_eq!(k(Key::Down, NO, 4, None), KeyAction::Hop(6));
        assert_eq!(k(Key::Tab, NO, 2, None), KeyAction::Hop(6));
        assert_eq!(k(Key::Tab, NO, NONE, None), KeyAction::Hop(6));
        assert_eq!(k(Key::Up, NO, 6, None), KeyAction::Hop(4));
        // Shift+Tab on a tag: the open note's row, else the first.
        assert_eq!(k(Key::ISO_Left_Tab, SHIFT, 7, Some(3)), KeyAction::Hop(3));
        assert_eq!(k(Key::Tab, SHIFT, 7, None), KeyAction::Hop(0));
        // Elsewhere the arrows are the list's.
        assert_eq!(k(Key::Down, NO, 3, None), KeyAction::Pass);
        assert_eq!(k(Key::Up, NO, 7, None), KeyAction::Pass);
        // No tags: Tab is the window's.
        assert_eq!(
            key_action(Key::Tab, NO, (5, 5, 4), &note("a.md"), || None),
            KeyAction::Pass
        );
    }
}
