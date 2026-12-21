//! The sidebar tree (NAV-01, NAV-03).
//!
//! - [`TreeStore`] (`tree`) is the vault's folder tree as nested
//!   `gio::ListStore`s of [`SidebarItem`]s, one store per folder, each kept
//!   sorted (folders first, then natural order). One store is shared by
//!   every window of the vault, so a file that appears is inserted once and
//!   every window shows it.
//! - [`SidebarView`] is one window's view of it, a Relm4 component: a
//!   `gtk::ListView` over its own `gtk::TreeListModel`, so expansion and
//!   selection are per window. [`Sidebar`] is its handle, which the window
//!   and the vault call.
//! - The Tags section (NAV-01, A1, `tags`) is the same list's second
//!   section: a `gtk::FlattenListModel` of the tree's rows, then a "Tags"
//!   heading item and one item per tag (`tag_view::TagEntry`). The tree's
//!   rows keep their positions (they come first), so every position the
//!   tree code uses is the list's; and the tags scroll with the tree, in one
//!   list that stays virtualized.
//! - The list's parts: its rows (`rows`), drag and drop (`dnd`), context
//!   menus (`menus`) and keys (`keys`), each a named controller.

mod dnd;
mod keys;
mod menus;
mod rows;
mod tags;
mod tree;

use super::tag_view::TagEntry;
use crate::i18n::gettext;
use dnd::Dnd;
pub use dnd::can_drop;
use keys::Keys;
use menus::{ContextMenus, Menus};
use relm4::gtk::prelude::*;
use relm4::gtk::{self, gio, glib};
use relm4::{ComponentParts, ComponentSender, SimpleComponent};
use rows::{RowFactory, Rows};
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
    /// `SidebarView`'s root.
    shell: gtk::Overlay,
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

impl Sidebar {
    /// A tree over `store`, with `expanded` open, shown in `shell`
    /// (`SidebarView`'s root): its model, its list with the rows and
    /// controllers, and the drag and drop the shell's root drop target
    /// uses. `on_event` is called from the main loop.
    fn new(
        store: &TreeStore,
        expanded: &BTreeSet<PathBuf>,
        shell: &gtk::Overlay,
        on_event: impl Fn(SidebarEvent) + 'static,
    ) -> (Sidebar, Dnd) {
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

        // NAV-03: Enter, Shift+Enter, F2, Delete and the Menu key while the
        // tree has focus; the focus leaving it takes the highlight back to
        // the open note.
        let open: Rc<RefCell<Option<PathBuf>>> = Rc::default();
        let context = ContextMenus {
            menus: menus.clone(),
            model: model.clone(),
            rows: rows.clone(),
            tags: tags.clone(),
        };
        let keys = Keys {
            model: model.clone(),
            selection: selection.clone(),
            flat: flat.clone(),
            open: open.clone(),
            context: context.clone(),
            on: on_event.clone(),
        };
        list.add_controller(keys.clone().controller(&list));
        list.add_controller(keys.focus_controller());

        // NAV-02: a right click opens a context menu.
        list.add_controller(context.gesture(&list));

        // Any change the sidebar didn't make itself is the user's pick.
        let cleared: Rc<std::cell::Cell<bool>> = Rc::default();
        let c = cleared.clone();
        selection.connect_selection_changed(move |_, _, _| c.set(false));
        let sidebar = Sidebar {
            cleared,
            shell: shell.clone(),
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
        (sidebar, dnd)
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
        self.shell.upcast_ref()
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

/// What a window's sidebar starts from.
pub struct SidebarInit {
    pub store: TreeStore,
    /// The folders open in it.
    pub expanded: BTreeSet<PathBuf>,
}

/// One window's sidebar tree (NAV-01): the list (its rows are dynamic, see
/// `Sidebar::new`) in a scroller, the empty state over it (E5), and the
/// vault root's drop target on it. It tells the window what the user asks
/// for (`SidebarEvent`). The window and the vault call `Sidebar`, its
/// shared handle (`SidebarView::sidebar`), directly: they need answers, and
/// the vault's calls across every window run in an order that matters.
pub struct SidebarView {
    sidebar: Sidebar,
    dnd: Dnd,
}

impl SidebarView {
    /// The tree's handle, for the window and the vault.
    pub fn sidebar(&self) -> &Sidebar {
        &self.sidebar
    }
}

#[relm4::component(pub)]
impl SimpleComponent for SidebarView {
    type Init = SidebarInit;
    type Input = ();
    type Output = SidebarEvent;

    view! {
        gtk::Overlay {
            #[wrap(Some)]
            set_child = &gtk::ScrolledWindow {
                set_hscrollbar_policy: gtk::PolicyType::Never,
                set_vexpand: true,

                #[local_ref]
                list -> gtk::ListView {
                    // NOTE-06: a drop on the empty area moves to the vault
                    // root. A row takes its own drops (or refuses them).
                    // What is left of the list, a row's padding and the gaps
                    // between rows, belongs to the nearest row, so the
                    // highlight holds still across them.
                    add_controller = gtk::DropTarget {
                        set_actions: gtk::gdk::DragAction::MOVE,
                        set_types: &[SidebarItem::static_type()],
                        connect_enter[dnd = model.dnd.clone()] => move |t, x, y| dnd.root_over(t, x, y),
                        connect_motion[dnd = model.dnd.clone()] => move |t, x, y| dnd.root_over(t, x, y),
                        connect_leave[dnd = model.dnd.clone()] => move |t| dnd.root_leave(t),
                        connect_drop[dnd = model.dnd.clone()] => move |t, value, x, y| {
                            dnd.root_drop(t, value, x, y)
                        },
                    },
                },
            },

            // E5: an empty tree says so.
            #[name = "empty"]
            add_overlay = &gtk::Label {
                set_label: &gettext("No notes yet"),
                add_css_class: "dim-label",
                set_halign: gtk::Align::Center,
                set_valign: gtk::Align::Start,
                set_margin_top: 23,
                set_can_target: false,
                set_visible: init_empty,
            },
        }
    }

    fn init(
        init: SidebarInit,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let out = sender.output_sender().clone();
        let (sidebar, dnd) = Sidebar::new(&init.store, &init.expanded, &root, move |ev| {
            out.send(ev).ok();
        });
        let init_empty = init.store.root().n_items() == 0;
        let model = SidebarView { sidebar, dnd };
        let list = &model.sidebar.list;
        let widgets = view_output!();

        let weak = widgets.empty.downgrade();
        let store_root = init.store.root().clone();
        let id = store_root.connect_items_changed(move |s, _, _, _| {
            if let Some(l) = weak.upgrade() {
                l.set_visible(s.n_items() == 0);
            }
        });
        // The store outlives the window: leave it alone once this goes.
        let id = RefCell::new(Some(id));
        root.connect_destroy(move |_| {
            if let Some(id) = id.take() {
                store_root.disconnect(id);
            }
        });
        ComponentParts { model, widgets }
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
        let shell = gtk::Overlay::new();
        let (side, _) = Sidebar::new(&t, &BTreeSet::new(), &shell, move |e| {
            sink.borrow_mut().push(e)
        });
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
        let (side, _) = Sidebar::new(&t, &BTreeSet::new(), &gtk::Overlay::new(), |_| {});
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
