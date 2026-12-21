//! The sidebar tree (NAV-01, NAV-03).
//!
//! - [`TreeStore`] is the vault's folder tree as nested `gio::ListStore`s of
//!   [`SidebarItem`]s, one store per folder, each kept sorted (folders first,
//!   then natural order). One store is shared by every window of the vault,
//!   so a file that appears is inserted once and every window shows it.
//! - [`Sidebar`] is one window's view of it: a `gtk::ListView` over its own
//!   `gtk::TreeListModel`, so expansion and selection are per window.
//! - The Tags section (NAV-01, A1) is the same list's second section: a
//!   `gtk::FlattenListModel` of the tree's rows, then a "Tags" heading item
//!   and one item per tag (`tag_view::TagEntry`). The tree's rows keep
//!   their positions (they come first), so every position the tree code
//!   uses is the list's; and the tags scroll with the tree, in one list
//!   that stays virtualized.

mod dnd;
mod menus;
mod rows;
mod tags;
mod tree;

use super::context_menu::{self, menu_anchor};
use super::tag_view::TagEntry;
use crate::i18n::gettext;
use dnd::Dnd;
pub use dnd::can_drop;
use menus::Menus;
use relm4::gtk::prelude::*;
use relm4::gtk::{self, gio, glib};
use rows::{RowFactory, Rows, below_rows, expander_at};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tags::{Tags, tag_entry};
pub use tree::{Placeholder, SidebarItem, TreeStore};
use tree::{apply_expanded, find_row, find_row_of, new_model, next_token, remap_paths, row_item};

/// Where the folder name popover's arrow points along its row.
const FOLDER_POPOVER_X: i32 = 48;

/// What the tree asks its window to do (NAV-03). Raised only by keys that
/// arrive while the tree has focus, by clicks, and by activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarEvent {
    Open(PathBuf),
    OpenInNewWindow(PathBuf),
    /// F2 with the tree focused: the window opens the note and focuses its
    /// title.
    Rename(PathBuf),
    /// F2 with a folder row focused (NAV-03): the window opens the folder's
    /// rename popover.
    RenameFolder(PathBuf),
    /// NOTE-06: `from` (a note or a folder) was dropped on the folder `into`,
    /// or on the empty area (empty: the vault root). Already checked with
    /// `can_drop`.
    MoveInto {
        from: PathBuf,
        into: PathBuf,
    },
    /// A folder opened or closed: the window writes the set through to the
    /// vault.
    ExpandedChanged,
    /// Delete with the tree focused (NAV-03): move the row's note or folder
    /// to the trash (NOTE-07).
    Trash(PathBuf),
    /// NAV-06: a Tags section row was clicked, or Enter pressed on it: the
    /// tag filter for this tag.
    Tag(String),
}

type Handler = Rc<dyn Fn(SidebarEvent)>;

/// Folders the user opens or closes go into `expanded`; opening one also
/// re-opens what was open under it. Closing a folder makes GTK close the
/// folders under it too (and tell us), but those stay in the set so they
/// come back with it: a close counts only if the folder is still showing
/// once things have settled.
#[derive(Clone)]
struct Expansion {
    model: gtk::TreeListModel,
    expanded: Rc<RefCell<BTreeSet<PathBuf>>>,
    on: Handler,
}

impl Expansion {
    /// `row` opened or closed.
    fn record(&self, row: &gtk::TreeListRow) {
        let Some(item) = row_item(row) else { return };
        let rel = item.rel();
        if row.is_expanded() {
            let changed = self.expanded.borrow_mut().insert(rel);
            let set = self.expanded.borrow().clone();
            apply_expanded(&self.model, &set);
            if changed {
                (self.on)(SidebarEvent::ExpandedChanged);
            }
            return;
        }
        let this = self.clone();
        glib::idle_add_local_once(move || {
            let showing_closed = find_row(&this.model, &rel).is_some_and(|r| !r.is_expanded());
            if showing_closed && this.expanded.borrow_mut().remove(&rel) {
                (this.on)(SidebarEvent::ExpandedChanged);
            }
        });
    }
}

/// One window's tree. Cloning shares the widgets: the vault keeps a clone
/// per window, so a rename can reach every sidebar.
#[derive(Clone)]
pub struct Sidebar {
    overlay: gtk::Overlay,
    list: gtk::ListView,
    model: gtk::TreeListModel,
    selection: gtk::SingleSelection,
    store: TreeStore,
    expanded: Rc<RefCell<BTreeSet<PathBuf>>>,
    /// The window's open note: the row the highlight returns to.
    open: Rc<RefCell<Option<PathBuf>>>,
    /// Tells this sidebar's New Folder row from the other windows'.
    token: u64,
    /// The bound rows, to find a row's widget.
    rows: Rows,
    /// The popover over a row (a menu, rename, New Folder), while one is up.
    menus: Menus,
    /// Set by `clear_selection`: the tree keeps no selection (whatever the
    /// window shows) until the user picks a row.
    cleared: Rc<std::cell::Cell<bool>>,
    /// The Tags section under the tree.
    tags: Tags,
}

/// The menu for a row: a folder's (D2) or a note's (D1).
fn menu_for(item: &SidebarItem) -> gio::Menu {
    if item.is_folder() {
        context_menu::folder_menu(&item.rel())
    } else {
        context_menu::note_menu(&item.rel())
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

impl Sidebar {
    /// A tree over `store`, with `expanded` open. `on_event` is called from
    /// the main loop.
    pub fn new(
        store: &TreeStore,
        expanded: &BTreeSet<PathBuf>,
        on_event: impl Fn(SidebarEvent) + 'static,
    ) -> Sidebar {
        let on_event: Handler = Rc::new(on_event);
        let expanded = Rc::new(RefCell::new(expanded.clone()));
        let token = next_token();
        let model = new_model(store, token);
        // The tree's rows, then the Tags section's (see the module comment).
        let tags = Tags::new();
        let sections = gio::ListStore::new::<gio::ListModel>();
        sections.append(&model);
        sections.append(&tags.store);
        let flat = gtk::FlattenListModel::new(Some(sections));
        let selection = gtk::SingleSelection::new(Some(flat.clone()));
        selection.set_autoselect(false);
        selection.set_can_unselect(true);
        // Built over a full model it starts on the first row.
        selection.set_selected(gtk::INVALID_LIST_POSITION);

        let expansion = Expansion {
            model: model.clone(),
            expanded: expanded.clone(),
            on: on_event.clone(),
        };
        let rows = Rows::default();
        let menus = Menus::default();
        let dnd = Dnd {
            store: store.clone(),
            model: model.clone(),
            rows: rows.clone(),
            tags: tags.clone(),
            on: on_event.clone(),
            lit: Rc::default(),
        };
        let factory = RowFactory {
            rows: rows.clone(),
            tags: tags.clone(),
            menus: menus.clone(),
            expansion,
            dnd: dnd.clone(),
            on: on_event.clone(),
        }
        .build();

        let list = gtk::ListView::new(Some(selection.clone()), Some(factory));
        list.add_css_class("navigation-sidebar");
        // The rows aren't activatable (factory setup), and Adwaita tints
        // only `row.activatable` on hover; `style.css` gives these rows the
        // same tints.
        list.add_css_class("vault-tree");
        // Not `single-click-activate`: it selects on hover. A click
        // activates through the row's own gesture (factory setup).
        list.set_single_click_activate(false);
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&list)
            .build();

        // Enter and a click: GTK's "activate". A folder toggles, a note opens,
        // a tag opens its filter (NAV-06).
        let (m, on, f) = (model.clone(), on_event.clone(), flat.clone());
        list.connect_activate(move |_, pos| {
            if let Some(entry) = f.item(pos).as_ref().and_then(tag_entry) {
                on(SidebarEvent::Tag(entry.name));
                return;
            }
            let Some(row) = m.row(pos) else { return };
            let Some(item) = row_item(&row) else { return };
            if item.is_folder() {
                row.set_expanded(!row.is_expanded());
            } else {
                on(SidebarEvent::Open(item.rel()));
            }
        });

        // Enter, Shift+Enter, F2 and Delete go through a key controller on
        // the list, so they only count while the tree has focus (NAV-03).
        // Enter is here because the list items aren't activatable (the click
        // gesture above). Delete is never a window shortcut: it would delete
        // notes while you type. The Menu key and Shift+F10 open the row's
        // context menu (NAV-02).
        let open: Rc<RefCell<Option<PathBuf>>> = Rc::default();
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (m, sel, on) = (model.clone(), selection.clone(), on_event.clone());
        let (list_weak, rows_k, menus_k) = (list.downgrade(), rows.clone(), menus.clone());
        let (f, o) = (flat.clone(), open.clone());
        keys.connect_key_pressed(move |_, key, _, mods| {
            use gtk::gdk::{Key, ModifierType};
            let mods = mods & gtk::accelerator_get_default_mod_mask();
            let row = m.row(sel.selected());
            let item = row.as_ref().and_then(row_item);
            let menu_key =
                key == Key::Menu || (key == Key::F10 && mods == ModifierType::SHIFT_MASK);
            let Some(list) = list_weak.upgrade().filter(plain_tree_focus) else {
                return glib::Propagation::Proceed;
            };
            // The Tags heading isn't a row to pick, so it can't take focus,
            // and the keys step over it (NAV-01): Down on the tree's last
            // row and Tab in the tree go to the first tag; Up on the first
            // tag goes to the tree's last row, and Shift+Tab on a tag to
            // the open note's row (else the first).
            let (tree_n, at) = (m.n_items(), sel.selected());
            if f.n_items() > tree_n + 1 {
                let first_tag = tree_n + 1;
                let in_tree = at == gtk::INVALID_LIST_POSITION || at < tree_n;
                let shift_tab = key == Key::ISO_Left_Tab
                    || (matches!(key, Key::Tab | Key::KP_Tab) && mods == ModifierType::SHIFT_MASK);
                let to = match key {
                    Key::Down | Key::KP_Down if mods.is_empty() && at + 1 == tree_n => {
                        Some(first_tag)
                    }
                    Key::Tab | Key::KP_Tab if mods.is_empty() && in_tree => Some(first_tag),
                    Key::Up | Key::KP_Up if mods.is_empty() && at == first_tag => {
                        tree_n.checked_sub(1)
                    }
                    _ if shift_tab && !in_tree && tree_n > 0 => Some(
                        o.borrow()
                            .as_deref()
                            .and_then(|rel| find_row(&m, rel))
                            .map_or(0, |r| r.position()),
                    ),
                    _ => None,
                };
                if let Some(to) = to {
                    let flags = gtk::ListScrollFlags::FOCUS | gtk::ListScrollFlags::SELECT;
                    list.scroll_to(to, flags, None);
                    return glib::Propagation::Stop;
                }
            }
            // A Tags section row: Enter opens its filter (NAV-06); it has no
            // menu, and nothing else here is for it.
            if let Some(entry) = f.item(sel.selected()).as_ref().and_then(tag_entry) {
                let enter = matches!(key, Key::Return | Key::KP_Enter | Key::ISO_Enter);
                if enter && (mods.is_empty() || mods == ModifierType::SHIFT_MASK) {
                    on(SidebarEvent::Tag(entry.name));
                    return glib::Propagation::Stop;
                }
                return if menu_key {
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                };
            }
            if menu_key {
                let item = item.filter(|i| !i.is_placeholder());
                match item.as_ref().and_then(|i| rows_k.widget(i)) {
                    Some(w) => {
                        let item = item.expect("a bound row has an item");
                        menus_k.show(&w, None, menu_for(&item), Some(&item));
                    }
                    // Nothing selected: the vault's own menu (D5), near the
                    // top of the tree.
                    None => menus_k.show(
                        list.upcast_ref(),
                        Some(menu_anchor(12, 12, 1)),
                        context_menu::root_menu(),
                        None,
                    ),
                }
                return glib::Propagation::Stop;
            }
            let Some(item) = item.filter(|i| !i.is_placeholder()) else {
                return glib::Propagation::Proceed;
            };
            if matches!(key, Key::Delete | Key::KP_Delete) && mods.is_empty() {
                on(SidebarEvent::Trash(item.rel()));
                return glib::Propagation::Stop;
            }
            let enter = matches!(key, Key::Return | Key::KP_Enter | Key::ISO_Enter);
            if enter && mods.is_empty() {
                // GTK's "activate", as a click does.
                if let Some(row) = row.filter(|_| item.is_folder()) {
                    row.set_expanded(!row.is_expanded());
                } else {
                    on(SidebarEvent::Open(item.rel()));
                }
                return glib::Propagation::Stop;
            }
            // F2 on a folder row renames the folder (NAV-03). Always stopped
            // here: it would otherwise bubble up to the window's own F2 and
            // rename the open note.
            if item.is_folder() {
                return if key == Key::F2 && mods.is_empty() {
                    on(SidebarEvent::RenameFolder(item.rel()));
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                };
            }
            let rel = item.rel();
            let ev = match (key, mods) {
                (_, ModifierType::SHIFT_MASK) if enter => SidebarEvent::OpenInNewWindow(rel),
                (Key::F2, m) if m.is_empty() => SidebarEvent::Rename(rel),
                _ => return glib::Propagation::Proceed,
            };
            on(ev);
            glib::Propagation::Stop
        });
        list.add_controller(keys);

        // Arrowing through the tree moves the selection; once focus leaves
        // it, the highlight goes back to the open note (NAV-01). A selected
        // folder stays: it is where a new note goes (NOTE-02).
        let focus = gtk::EventControllerFocus::new();
        let (m, sel, o) = (model.clone(), selection.clone(), open.clone());
        focus.connect_leave(move |_| {
            let item = m.row(sel.selected()).as_ref().and_then(row_item);
            if item.is_some_and(|i| i.is_folder()) {
                return;
            }
            let want = o
                .borrow()
                .as_deref()
                .and_then(|rel| find_row(&m, rel))
                .map_or(gtk::INVALID_LIST_POSITION, |r| r.position());
            if sel.selected() != want {
                sel.set_selected(want);
            }
        });
        list.add_controller(focus);

        // NAV-02: a right click opens the context menu of the row under the
        // pointer (D1, D2), or of the vault root on the empty space (D5).
        // The row is selected first, as Files does.
        let menu_click = gtk::GestureClick::new();
        menu_click.set_button(gtk::gdk::BUTTON_SECONDARY);
        let (list_weak, menus_c) = (list.downgrade(), menus.clone());
        let (model_c, rows_c, tags_c) = (model.clone(), rows.clone(), tags.clone());
        menu_click.connect_pressed(move |g, _, x, y| {
            let Some(list) = list_weak.upgrade() else {
                return;
            };
            g.set_state(gtk::EventSequenceState::Claimed);
            let Some(ex) = expander_at(&list, x, y) else {
                // A gap between rows is no row's, and not the empty space.
                if !below_rows(&list, &model_c, &rows_c, &tags_c, y) {
                    return;
                }
                menus_c.show(
                    list.upcast_ref(),
                    Some(menu_anchor(x as i32, y as i32, 1)),
                    context_menu::root_menu(),
                    None,
                );
                return;
            };
            let Some(tree_row) = ex.list_row() else {
                return;
            };
            let Some(item) = row_item(&tree_row).filter(|i| !i.is_placeholder()) else {
                return;
            };
            ex.activate_action(
                "list.select-item",
                Some(&(tree_row.position(), false, false).to_variant()),
            )
            .ok();
            list.grab_focus();
            // The menu hangs from the row's bottom edge under the pointer,
            // as the keyboard's does from the whole row (D1, D2): pointing
            // at the pointer's own spot put the arrow inside the row and the
            // menu over its lower half and the rows around it.
            let at = list
                .compute_point(&ex, &gtk::graphene::Point::new(x as f32, y as f32))
                .map(|p| menu_anchor(p.x() as i32, 0, ex.height()));
            menus_c.show(ex.upcast_ref(), at, menu_for(&item), Some(&item));
        });
        list.add_controller(menu_click);

        // E5: an empty tree says so.
        let empty = gtk::Label::builder()
            .label(gettext("No notes yet"))
            .css_classes(["dim-label"])
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .margin_top(23)
            .can_target(false)
            .visible(store.root().n_items() == 0)
            .build();
        // NOTE-06: a drop on the empty area moves to the vault root. A row
        // takes its own drops (or refuses them). What is left of the list,
        // a row's padding and the gaps between rows, belongs to the nearest
        // row, so the highlight holds still across them.
        let root_drop =
            gtk::DropTarget::new(SidebarItem::static_type(), gtk::gdk::DragAction::MOVE);
        let d = dnd.clone();
        root_drop.connect_enter(move |t, x, y| d.root_over(t, x, y));
        let d = dnd.clone();
        root_drop.connect_motion(move |t, x, y| d.root_over(t, x, y));
        let d = dnd.clone();
        root_drop.connect_leave(move |t| d.root_leave(t));
        root_drop.connect_drop(move |t, value, x, y| dnd.root_drop(t, value, x, y));
        list.add_controller(root_drop);

        let overlay = gtk::Overlay::builder().child(&scroller).build();
        overlay.add_overlay(&empty);
        let weak = empty.downgrade();
        let root = store.root().clone();
        let id = root.connect_items_changed(move |s, _, _, _| {
            if let Some(l) = weak.upgrade() {
                l.set_visible(s.n_items() == 0);
            }
        });
        // The store outlives the window: leave it alone once this goes.
        let id = RefCell::new(Some(id));
        overlay.connect_destroy(move |_| {
            if let Some(id) = id.take() {
                root.disconnect(id);
            }
        });

        // Any change the sidebar didn't make itself is the user's pick.
        let cleared: Rc<std::cell::Cell<bool>> = Rc::default();
        let c = cleared.clone();
        selection.connect_selection_changed(move |_, _, _| c.set(false));
        let sidebar = Sidebar {
            cleared,
            overlay,
            list,
            model,
            selection,
            store: store.clone(),
            expanded,
            open,
            token,
            rows,
            menus,
            tags,
        };
        sidebar.reapply_expanded();
        sidebar
    }

    /// NAV-01: the Tags section shows these tags (`Index::tags()`), in this
    /// order, under its heading; none hides it, heading and all. An
    /// unchanged list is left alone.
    pub fn set_tags(&self, entries: Vec<TagEntry>) {
        let top = self.list.vadjustment().map(|a| a.value());
        if !self.tags.set(entries) {
            return;
        }
        // A tree at its top stays there. The list keeps its anchor where
        // the open note's row was put (`select`), and a list that grows past
        // the window would otherwise scroll to it.
        if top == Some(0.0) {
            self.list
                .scroll_to(0, gtk::ListScrollFlags::NONE, None::<gtk::ScrollInfo>);
        }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.overlay.upcast_ref()
    }

    /// Focus the tree: its focused row, as GTK's list keeps it.
    pub fn grab_focus(&self) -> bool {
        self.list.grab_focus()
    }

    /// Open `dir` and the folders above it.
    pub fn expand_to(&self, dir: &Path) {
        let mut acc = PathBuf::new();
        for comp in dir.components() {
            acc.push(comp);
            let Some(row) = find_row(&self.model, &acc) else {
                return;
            };
            if !row.is_expanded() {
                row.set_expanded(true);
            }
        }
    }

    /// Select `note`, the window's open note (expanding its folders and
    /// scrolling to it), or clear the selection. Selecting never opens
    /// anything.
    pub fn select(&self, note: Option<&Path>) {
        *self.open.borrow_mut() = note.map(Path::to_path_buf);
        let Some(note) = note else {
            self.selection.set_selected(gtk::INVALID_LIST_POSITION);
            return;
        };
        if let Some(dir) = note.parent() {
            self.expand_to(dir);
        }
        let Some(pos) = find_row(&self.model, note).map(|r| r.position()) else {
            self.selection.set_selected(gtk::INVALID_LIST_POSITION);
            return;
        };
        if self.cleared.get() {
            return;
        }
        self.selection.set_selected(pos);
        self.list
            .scroll_to(pos, gtk::ListScrollFlags::NONE, None::<gtk::ScrollInfo>);
    }

    /// After a trash started from the tree (NAV-03): select nothing, and
    /// keep it so while the window shows the next note, until the user picks
    /// a row. A second Delete (or key repeat) then has no row to trash.
    pub fn clear_selection(&self) {
        self.selection.set_selected(gtk::INVALID_LIST_POSITION);
        self.cleared.set(true);
    }

    /// The open note was renamed or moved to `note`: select its row again
    /// (the rename re-inserted it), without scrolling, so a title that
    /// follows the first line (NOTE-03) doesn't jump the tree as you type.
    pub fn set_open(&self, note: &Path) {
        *self.open.borrow_mut() = Some(note.to_path_buf());
        if let Some(dir) = note.parent() {
            self.expand_to(dir);
        }
        let pos = find_row(&self.model, note).map_or(gtk::INVALID_LIST_POSITION, |r| r.position());
        if self.selection.selected() != pos && !self.cleared.get() {
            self.selection.set_selected(pos);
        }
    }

    /// The open folders, for `state.json` (folders that are gone left out).
    pub fn expanded(&self) -> BTreeSet<PathBuf> {
        self.expanded
            .borrow()
            .iter()
            .filter(|p| self.store.contains(p))
            .cloned()
            .collect()
    }

    /// After a structural change (a rename, a move, a folder that appeared):
    /// open the folders that should be open again (G15).
    pub fn reapply_expanded(&self) {
        let set = self.expanded.borrow().clone();
        apply_expanded(&self.model, &set);
        self.check_popover();
    }

    /// The row a popover points at is gone (another window removed or moved
    /// it, or its folder is closed): close the popover rather than leave it
    /// over another row.
    fn check_popover(&self) {
        self.menus.check(&self.model);
    }

    /// The folder row showing `rel`, if the vault has such a folder.
    pub fn folder_item(&self, rel: &Path) -> Option<SidebarItem> {
        self.store.item(rel).filter(SidebarItem::is_folder)
    }

    /// The widget of the row showing `item`, while it is bound.
    fn row_widget(&self, item: &SidebarItem) -> Option<gtk::Widget> {
        self.rows.widget(item)
    }

    /// Select the row for `rel`, a folder or a note, without making it the
    /// window's open note (a new folder is where the next New Note goes).
    pub fn select_row(&self, rel: &Path) {
        if let Some(pos) = find_row(&self.model, rel).map(|r| r.position()) {
            self.selection.set_selected(pos);
            self.list
                .scroll_to(pos, gtk::ListScrollFlags::NONE, None::<gtk::ScrollInfo>);
        }
    }

    /// Show `popover` over the row for `item` (NAV-02): the row is scrolled
    /// into view first, and the popover waits for the list to have made its
    /// widget. `give_up` runs if the row never shows. The popover is
    /// unparented when it closes (`closed`), by whoever built it.
    pub fn popup_over(
        &self,
        item: &SidebarItem,
        popover: &gtk::Popover,
        give_up: impl FnOnce() + 'static,
    ) {
        // One popover at a time.
        self.menus.dismiss();
        if let Some(dir) = item.rel().parent() {
            self.expand_to(dir);
        }
        if let Some(pos) = find_row_of(&self.model, item).map(|r| r.position()) {
            self.list
                .scroll_to(pos, gtk::ListScrollFlags::NONE, None::<gtk::ScrollInfo>);
        }
        let (this, item, popover) = (self.clone(), item.clone(), popover.clone());
        let give_up = RefCell::new(Some(give_up));
        let mut tries = 0;
        glib::timeout_add_local(std::time::Duration::from_millis(16), move || {
            // The list makes widgets as it lays out; "allocated" says the
            // row has a place to point at.
            if let Some(w) = this.row_widget(&item).filter(|w| w.width() > 0) {
                popover.set_parent(&w);
                // The arrow near the row's start, under its icon.
                crate::popover_anchor::point_at(&popover, FOLDER_POPOVER_X, 0, w.height());
                popover.popup();
                this.menus.claim(&item, &popover);
                return glib::ControlFlow::Break;
            }
            tries += 1;
            if tries > 60 {
                if let Some(f) = give_up.take() {
                    f();
                }
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    /// NAV-02: put a stand-in row for the folder to be made in `parent`
    /// (empty: the vault root) into the tree, in this window only. The
    /// folder opens so the row shows. Hand the result to `end_new_folder`.
    pub fn begin_new_folder(&self, parent: &Path) -> Option<Placeholder> {
        if !parent.as_os_str().is_empty() {
            self.expand_to(parent);
        }
        let p = self.store.add_placeholder(parent, self.token)?;
        self.reapply_expanded();
        Some(p)
    }

    /// A popover of `popup_over` closed: forget it.
    pub fn popover_closed(&self) {
        self.menus.forget();
    }

    /// The row of `begin_new_folder` goes again (cancelled, or made).
    pub fn end_new_folder(&self, p: &Placeholder) {
        p.remove();
        self.reapply_expanded();
    }

    /// The row for a placeholder, to point a popover at.
    pub fn placeholder_item(&self, p: &Placeholder) -> SidebarItem {
        p.item.clone()
    }

    /// `from` is being renamed to `to`: its open folders follow. Call before
    /// `TreeStore::rename`, then `reapply_expanded` after it.
    pub fn remap_expanded(&self, from: &Path, to: &Path) {
        remap_paths(&mut self.expanded.borrow_mut(), from, to);
    }

    /// NOTE-02: the folder new notes go in: the selected folder, or the
    /// selected note's folder. None at the vault root or with no selection.
    pub fn selected_folder(&self) -> Option<PathBuf> {
        let item = self
            .model
            .row(self.selection.selected())
            .as_ref()
            .and_then(row_item)?;
        let rel = item.rel();
        if item.is_folder() {
            Some(rel)
        } else {
            rel.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::tags::tag_item;
    use super::tree::tests::sample;
    use super::*;

    /// `TreeListModel` needs GTK initialised: these run from the crate's one
    /// GTK test (`widgets_with_a_display` in `main.rs`).
    pub(crate) fn with_display() {
        a_cleared_selection_stays_empty_until_the_user_picks_a_row();
        tree::tests::with_display();
        the_tags_section_follows_the_tree();
    }

    /// NAV-01: the Tags section comes after the tree's rows, which keep
    /// their positions; no tags is no section, heading and all; an
    /// unchanged list isn't touched; activating a tag row asks for its
    /// filter, and the heading is no row to pick.
    fn the_tags_section_follows_the_tree() {
        let t = sample();
        let events: Rc<RefCell<Vec<SidebarEvent>>> = Rc::default();
        let sink = events.clone();
        let side = Sidebar::new(&t, &BTreeSet::new(), move |e| sink.borrow_mut().push(e));
        let tree_n = side.model.n_items();
        let first = side.model.row(0).as_ref().and_then(row_item).unwrap();
        let entry = |n: &str, c| TagEntry {
            name: n.into(),
            count: c,
        };
        let changes = Rc::new(std::cell::Cell::new(0));
        let c = changes.clone();
        side.tags
            .store
            .connect_items_changed(move |_, _, _, _| c.set(c.get() + 1));
        side.set_tags(vec![entry("homelab", 3), entry("todo", 1)]);
        let flat = side.selection.model().unwrap();
        // The heading, then the tags, after the tree.
        assert_eq!(flat.n_items(), tree_n + 3);
        assert_eq!(flat.item(tree_n).as_ref().and_then(tag_item), Some(None));
        assert_eq!(
            flat.item(tree_n + 2).as_ref().and_then(tag_entry),
            Some(entry("todo", 1))
        );
        // The tree's rows are where they were.
        assert_eq!(side.model.row(0).as_ref().and_then(row_item), Some(first));
        // The same list again: nothing changes.
        side.set_tags(vec![entry("homelab", 3), entry("todo", 1)]);
        assert_eq!(changes.get(), 1);
        // Activating a tag row asks for its filter; the heading asks nothing.
        side.list.emit_by_name::<()>("activate", &[&(tree_n + 1)]);
        side.list.emit_by_name::<()>("activate", &[&tree_n]);
        assert_eq!(*events.borrow(), [SidebarEvent::Tag("homelab".into())]);
        // No tags: no section.
        side.set_tags(Vec::new());
        assert_eq!(flat.n_items(), tree_n);
    }

    /// After Delete the next note shows but the tree selects nothing, so a
    /// second Delete (or key repeat) can't trash it too (NAV-03). Only the
    /// user picking a row selects again.
    fn a_cleared_selection_stays_empty_until_the_user_picks_a_row() {
        let t = sample();
        let side = Sidebar::new(&t, &BTreeSet::new(), |_| {});
        side.select(Some(Path::new("Zed.md")));
        assert_ne!(side.selection.selected(), gtk::INVALID_LIST_POSITION);
        side.clear_selection();
        assert_eq!(side.selection.selected(), gtk::INVALID_LIST_POSITION);
        // The window shows another note, and the tree is told as usual.
        side.select(Some(Path::new("Zed.md")));
        side.set_open(Path::new("Zed.md"));
        assert_eq!(side.selection.selected(), gtk::INVALID_LIST_POSITION);
        // The user picks a row: selection works again.
        side.selection.set_selected(0);
        side.select(Some(Path::new("Zed.md")));
        assert_ne!(side.selection.selected(), gtk::INVALID_LIST_POSITION);
    }
}
