//! The sidebar tree (NAV-01, NAV-03).
//!
//! - [`TreeStore`] is the vault's folder tree as nested `gio::ListStore`s of
//!   [`SidebarItem`]s, one store per folder, each kept sorted (folders first,
//!   then natural order). One store is shared by every window of the vault,
//!   so a file that appears is inserted once and every window shows it.
//! - [`Sidebar`] is one window's view of it: a `gtk::ListView` over its own
//!   `gtk::TreeListModel`, so expansion and selection are per window.

use crate::i18n::gettext;
use burrow_core::vault::{self, Entry, EntryKind};
use relm4::gtk::glib::subclass::prelude::*;
use relm4::gtk::prelude::*;
use relm4::gtk::{self, gio, glib};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

mod imp {
    use super::*;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::SidebarItem)]
    pub struct SidebarItem {
        /// What the row shows: a note's stem, a folder's name.
        #[property(get, set)]
        pub name: RefCell<String>,
        /// The vault-relative path, for display and bindings. `rel` is the
        /// real one (a file name need not be UTF-8).
        #[property(get, set)]
        pub path: RefCell<String>,
        #[property(get, set, construct_only, name = "is-folder")]
        pub is_folder: std::cell::Cell<bool>,
        pub rel: RefCell<PathBuf>,
        /// A folder's children.
        pub children: RefCell<Option<gio::ListStore>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SidebarItem {
        const NAME: &'static str = "BurrowSidebarItem";
        type Type = super::SidebarItem;
    }

    #[glib::derived_properties]
    impl ObjectImpl for SidebarItem {}
}

glib::wrapper! {
    /// One row of the tree: a folder or a note.
    pub struct SidebarItem(ObjectSubclass<imp::SidebarItem>);
}

/// What a row shows for `rel`: notes drop their `.md`.
fn display_name(rel: &Path, is_dir: bool) -> String {
    let name = if is_dir {
        rel.file_name()
    } else {
        rel.file_stem()
    };
    name.map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl SidebarItem {
    fn new(rel: &Path, is_dir: bool) -> SidebarItem {
        let item: SidebarItem = glib::Object::builder()
            .property("is-folder", is_dir)
            .build();
        item.set_rel(rel);
        if is_dir {
            *item.imp().children.borrow_mut() = Some(gio::ListStore::new::<SidebarItem>());
        }
        item
    }

    /// The vault-relative path.
    pub fn rel(&self) -> PathBuf {
        self.imp().rel.borrow().clone()
    }

    fn set_rel(&self, rel: &Path) {
        *self.imp().rel.borrow_mut() = rel.to_path_buf();
        self.set_name(display_name(rel, self.is_folder()));
        self.set_path(rel.to_string_lossy().into_owned());
    }

    fn children(&self) -> Option<gio::ListStore> {
        self.imp().children.borrow().clone()
    }
}

/// Folders first, then natural order by what the row shows (NAV-01).
fn item_cmp(a: &glib::Object, b: &glib::Object) -> Ordering {
    let (a, b) = (
        a.downcast_ref::<SidebarItem>().expect("sidebar item"),
        b.downcast_ref::<SidebarItem>().expect("sidebar item"),
    );
    b.is_folder()
        .cmp(&a.is_folder())
        .then_with(|| vault::natural_cmp(&a.name(), &b.name()))
        .then_with(|| a.rel().cmp(&b.rel()))
}

struct TreeInner {
    root: gio::ListStore,
    /// Every row by its path, so lookups don't walk the tree.
    index: RefCell<HashMap<PathBuf, SidebarItem>>,
}

/// The vault's tree, shared by every window of the vault (main thread only).
#[derive(Clone)]
pub struct TreeStore(Rc<TreeInner>);

impl TreeStore {
    /// From the vault scan: folders and notes only, whatever their size or
    /// readability (NAV-01).
    pub fn new(entries: &[Entry]) -> TreeStore {
        let tree = TreeStore(Rc::new(TreeInner {
            root: gio::ListStore::new::<SidebarItem>(),
            index: RefCell::new(HashMap::new()),
        }));
        // The scan lists a folder before what is in it.
        for e in entries {
            tree.add_entry(e);
        }
        tree
    }

    fn add_entry(&self, e: &Entry) {
        match e.kind {
            EntryKind::Folder => self.add(&e.path, true),
            EntryKind::Note { .. } => self.add(&e.path, false),
            EntryKind::Image | EntryKind::Other => false,
        };
    }

    /// The root folder's children.
    pub fn root(&self) -> &gio::ListStore {
        &self.0.root
    }

    pub fn contains(&self, rel: &Path) -> bool {
        self.0.index.borrow().contains_key(rel)
    }

    fn item(&self, rel: &Path) -> Option<SidebarItem> {
        self.0.index.borrow().get(rel).cloned()
    }

    /// The store that lists `rel`'s siblings.
    fn store_for(&self, rel: &Path) -> Option<gio::ListStore> {
        match rel.parent().filter(|p| !p.as_os_str().is_empty()) {
            None => Some(self.0.root.clone()),
            Some(dir) => self.item(dir).and_then(|i| i.children()),
        }
    }

    /// Put one row in its folder's store. False if it is there already or
    /// its folder is not.
    fn add(&self, rel: &Path, is_dir: bool) -> bool {
        if self.contains(rel) {
            return false;
        }
        let Some(store) = self.store_for(rel) else {
            return false;
        };
        let item = SidebarItem::new(rel, is_dir);
        self.0
            .index
            .borrow_mut()
            .insert(rel.to_path_buf(), item.clone());
        store.insert_sorted(&item, item_cmp);
        true
    }

    /// A path appeared (the watcher, or Burrow made it). A folder is scanned,
    /// which also picks up files made in it before its watch existed
    /// (watcher gotcha 1). Hidden names and other file types stay out.
    pub fn insert(&self, root: &Path, rel: &Path, is_dir: bool) {
        let hidden = rel
            .components()
            .any(|c| vault::is_hidden_name(c.as_os_str()));
        if hidden || (!is_dir && !vault::is_note_path(rel)) || !self.add(rel, is_dir) {
            return;
        }
        if is_dir && let Ok(entries) = vault::scan_folder(root, rel) {
            for e in &entries {
                self.add_entry(e);
            }
        }
    }

    /// Forget `rel` and, for a folder, everything in it.
    pub fn remove(&self, rel: &Path) {
        let Some(item) = self.item(rel) else { return };
        if let Some(store) = self.store_for(rel)
            && let Some(pos) = store.find(&item)
        {
            store.remove(pos);
        }
        self.0.index.borrow_mut().retain(|p, _| !p.starts_with(rel));
    }

    /// `from` is now `to` (a rename or a move). The row keeps its object, and
    /// a folder its children; their paths are rewritten under the new prefix.
    /// The row leaves the model for a moment, so every window's folders under
    /// it collapse (G15): the caller re-applies each sidebar's expansion.
    pub fn rename(&self, from: &Path, to: &Path) {
        if from == to {
            return;
        }
        let Some(item) = self.item(from) else { return };
        // Whatever is at `to` is overwritten.
        self.remove(to);
        if let Some(store) = self.store_for(from)
            && let Some(pos) = store.find(&item)
        {
            store.remove(pos);
        }
        let moved: Vec<(PathBuf, SidebarItem)> = {
            let mut index = self.0.index.borrow_mut();
            let keys: Vec<PathBuf> = index
                .keys()
                .filter(|p| p.starts_with(from))
                .cloned()
                .collect();
            keys.into_iter()
                .filter_map(|k| index.remove(&k).map(|i| (k, i)))
                .collect()
        };
        let Some(store) = self.store_for(to) else {
            return; // the new folder is unknown: the row is gone
        };
        for (old, i) in moved {
            let new = match old.strip_prefix(from) {
                Ok(rest) if rest.as_os_str().is_empty() => to.to_path_buf(),
                Ok(rest) => to.join(rest),
                Err(_) => continue,
            };
            i.set_rel(&new);
            self.0.index.borrow_mut().insert(new, i);
        }
        store.insert_sorted(&item, item_cmp);
    }
}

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
    /// rename popover (Task 9B).
    RenameFolder(PathBuf),
    /// A folder opened or closed: the window writes the set through to the
    /// vault.
    ExpandedChanged,
}

type Handler = Rc<dyn Fn(SidebarEvent)>;

fn new_model(store: &TreeStore) -> gtk::TreeListModel {
    gtk::TreeListModel::new(store.root().clone(), false, false, |item| {
        item.downcast_ref::<SidebarItem>()
            .and_then(SidebarItem::children)
            .map(|c| c.upcast::<gio::ListModel>())
    })
}

/// Re-expand every folder in `expanded` that is showing and collapsed, going
/// down into the folders it opens (G15: GTK drops a row's expansion when the
/// row leaves the model, and when its parent collapses).
fn apply_expanded(model: &gtk::TreeListModel, expanded: &BTreeSet<PathBuf>) {
    let mut i = 0;
    while i < model.n_items() {
        if let Some(row) = model.row(i)
            && !row.is_expanded()
            && row.is_expandable()
            && let Some(item) = row_item(&row)
            && expanded.contains(&item.rel())
        {
            row.set_expanded(true);
        }
        i += 1;
    }
}

/// Every path in `set` at or under `from` moves under `to`.
fn remap_paths(set: &mut BTreeSet<PathBuf>, from: &Path, to: &Path) {
    let moved: Vec<PathBuf> = set
        .iter()
        .filter(|p| p.starts_with(from))
        .cloned()
        .collect();
    for p in moved {
        set.remove(&p);
        if let Some(n) = vault::reprefix(&p, from, to) {
            set.insert(n);
        }
    }
}

/// The row showing `rel`, if every folder above it is open.
fn find_row(model: &gtk::TreeListModel, rel: &Path) -> Option<gtk::TreeListRow> {
    (0..model.n_items())
        .filter_map(|i| model.row(i))
        .find(|r| row_item(r).is_some_and(|it| it.rel() == rel))
}

fn row_item(row: &gtk::TreeListRow) -> Option<SidebarItem> {
    row.item().and_downcast::<SidebarItem>()
}

/// What a bound list item holds on to until it is unbound.
struct Bound {
    name: glib::Binding,
    row: glib::WeakRef<gtk::TreeListRow>,
    handler: glib::SignalHandlerId,
}

/// One window's tree. Cloning shares the widgets: the vault keeps a clone
/// per window, so a rename can reach every sidebar (Task 10).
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
        let model = new_model(store);
        let selection = gtk::SingleSelection::new(Some(model.clone()));
        selection.set_autoselect(false);
        selection.set_can_unselect(true);
        // Built over a full model it starts on the first row.
        selection.set_selected(gtk::INVALID_LIST_POSITION);

        // Folders the user opens or closes go into `expanded`; opening one
        // also re-opens what was open under it. Closing a folder makes GTK
        // close the folders under it too (and tell us), but those stay in
        // the set so they come back with it: a close counts only if the
        // folder is still showing once things have settled.
        let record: Rc<dyn Fn(&gtk::TreeListRow)> = {
            let (model, expanded, on_event) = (model.clone(), expanded.clone(), on_event.clone());
            Rc::new(move |row| {
                let Some(item) = row_item(row) else { return };
                let rel = item.rel();
                if row.is_expanded() {
                    let changed = expanded.borrow_mut().insert(rel);
                    let set = expanded.borrow().clone();
                    apply_expanded(&model, &set);
                    if changed {
                        on_event(SidebarEvent::ExpandedChanged);
                    }
                    return;
                }
                let (model, expanded, on_event) =
                    (model.clone(), expanded.clone(), on_event.clone());
                glib::idle_add_local_once(move || {
                    let showing_closed = find_row(&model, &rel).is_some_and(|r| !r.is_expanded());
                    if showing_closed && expanded.borrow_mut().remove(&rel) {
                        on_event(SidebarEvent::ExpandedChanged);
                    }
                });
            })
        };

        let bound: Rc<RefCell<HashMap<usize, Bound>>> = Rc::default();
        let factory = gtk::SignalListItemFactory::new();
        let on = on_event.clone();
        factory.connect_setup(move |_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().expect("list item");
            // The row's layout; bind finds the icon and label by position.
            relm4::view! {
                ex = gtk::TreeExpander {
                    #[wrap(Some)]
                    set_child = &gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 8,
                        gtk::Image {},
                        gtk::Label {
                            set_xalign: 0.0,
                            set_ellipsize: gtk::pango::EllipsizeMode::End,
                        },
                    },
                }
            }
            // Clicks (NAV-01). The row's own gesture activates it: a note
            // opens, a folder toggles. The list's `single-click-activate`
            // would do this too, but it also selects whatever row the
            // pointer hovers, so the highlight left the open note. The list
            // item isn't activatable, so the list's own double-click (and
            // Enter, handled by the key controller below) can't activate it
            // a second time; the expander's arrow keeps its own gesture, so
            // two quick clicks on it open and close the folder.
            li.set_activatable(false);
            let click = gtk::GestureClick::new();
            click.set_button(1);
            let (weak, on) = (ex.downgrade(), on.clone());
            click.connect_pressed(move |g, _, _, _| {
                use gtk::gdk::ModifierType;
                let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
                if mods.is_empty() {
                    return;
                }
                // A modifier click is ours: the list would range-select
                // (Shift) or toggle the selection (Ctrl) otherwise.
                g.set_state(gtk::EventSequenceState::Claimed);
                let item = weak
                    .upgrade()
                    .and_then(|ex| ex.list_row())
                    .as_ref()
                    .and_then(row_item);
                // Ctrl+click on a note opens it in a new window (WIN-01).
                if mods == ModifierType::CONTROL_MASK
                    && let Some(item) = item.filter(|i| !i.is_folder())
                {
                    on(SidebarEvent::OpenInNewWindow(item.rel()));
                }
            });
            let weak = ex.downgrade();
            click.connect_released(move |g, n_press, _, _| {
                use gtk::gdk::ModifierType;
                let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
                // Shift+click is a plain click; the second click of a double
                // click does nothing more.
                if n_press != 1 || !(mods.is_empty() || mods == ModifierType::SHIFT_MASK) {
                    return;
                }
                let Some(ex) = weak.upgrade() else { return };
                let Some(row) = ex.list_row() else { return };
                let pos = row.position();
                if !mods.is_empty() {
                    // Claimed at the press, so the list didn't select it.
                    ex.activate_action("list.select-item", Some(&(pos, false, false).to_variant()))
                        .ok();
                }
                ex.activate_action("list.activate-item", Some(&pos.to_variant()))
                    .ok();
            });
            ex.add_controller(click);
            li.set_child(Some(&ex));
        });
        let (bound_b, record_b) = (bound.clone(), record.clone());
        factory.connect_bind(move |_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().expect("list item");
            let Some(row) = li.item().and_downcast::<gtk::TreeListRow>() else {
                return;
            };
            let Some(item) = row_item(&row) else { return };
            let ex = li
                .child()
                .and_downcast::<gtk::TreeExpander>()
                .expect("expander");
            ex.set_list_row(Some(&row));
            let content = ex.child().and_downcast::<gtk::Box>().expect("row box");
            let icon = content
                .first_child()
                .and_downcast::<gtk::Image>()
                .expect("icon");
            let label = icon
                .next_sibling()
                .and_downcast::<gtk::Label>()
                .expect("label");
            icon.set_icon_name(Some(if item.is_folder() {
                "folder-symbolic"
            } else {
                "text-x-generic-symbolic"
            }));
            // A rename of the row relabels it in place.
            let name = item
                .bind_property("name", &label, "label")
                .sync_create()
                .build();
            let record = record_b.clone();
            let handler = row.connect_expanded_notify(move |r| record(r));
            bound_b.borrow_mut().insert(
                li.as_ptr() as usize,
                Bound {
                    name,
                    row: row.downgrade(),
                    handler,
                },
            );
        });
        let bound_u = bound.clone();
        factory.connect_unbind(move |_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().expect("list item");
            if let Some(b) = bound_u.borrow_mut().remove(&(li.as_ptr() as usize)) {
                b.name.unbind();
                if let Some(row) = b.row.upgrade() {
                    row.disconnect(b.handler);
                }
            }
            if let Some(ex) = li.child().and_downcast::<gtk::TreeExpander>() {
                ex.set_list_row(None);
            }
        });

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

        // Enter and a click: GTK's "activate". A folder toggles, a note opens.
        let (m, on) = (model.clone(), on_event.clone());
        list.connect_activate(move |_, pos| {
            let Some(row) = m.row(pos) else { return };
            let Some(item) = row_item(&row) else { return };
            if item.is_folder() {
                row.set_expanded(!row.is_expanded());
            } else {
                on(SidebarEvent::Open(item.rel()));
            }
        });

        // Enter, Shift+Enter and F2 go through a key controller on the list,
        // so they only count while the tree has focus (NAV-03). Enter is
        // here because the list items aren't activatable (the click gesture
        // above). Delete is M4's and stays unbound.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (m, sel, on) = (model.clone(), selection.clone(), on_event.clone());
        keys.connect_key_pressed(move |_, key, _, mods| {
            use gtk::gdk::{Key, ModifierType};
            let mods = mods & gtk::accelerator_get_default_mod_mask();
            let row = m.row(sel.selected());
            let item = row.as_ref().and_then(row_item);
            let Some(item) = item else {
                return glib::Propagation::Proceed;
            };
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
        let open: Rc<RefCell<Option<PathBuf>>> = Rc::default();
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

        let sidebar = Sidebar {
            overlay,
            list,
            model,
            selection,
            store: store.clone(),
            expanded,
            open,
        };
        sidebar.reapply_expanded();
        sidebar
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.overlay.upcast_ref()
    }

    /// Open `dir` and the folders above it.
    fn expand_to(&self, dir: &Path) {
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
        self.selection.set_selected(pos);
        self.list
            .scroll_to(pos, gtk::ListScrollFlags::NONE, None::<gtk::ScrollInfo>);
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
        if self.selection.selected() != pos {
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
mod tests {
    use super::*;

    fn entry(path: &str, kind: EntryKind) -> Entry {
        Entry {
            path: PathBuf::from(path),
            kind,
            symlink: false,
        }
    }

    fn note(path: &str) -> Entry {
        entry(path, EntryKind::Note { large: false })
    }

    fn dir(path: &str) -> Entry {
        entry(path, EntryKind::Folder)
    }

    /// The names of a store's rows, in order.
    fn names(store: &gio::ListStore) -> Vec<String> {
        (0..store.n_items())
            .map(|i| store.item(i).and_downcast::<SidebarItem>().unwrap().name())
            .collect()
    }

    fn children_of(t: &TreeStore, rel: &str) -> gio::ListStore {
        t.item(Path::new(rel)).unwrap().children().unwrap()
    }

    fn sample() -> TreeStore {
        TreeStore::new(&[
            dir("Journal"),
            note("Journal/Day 10.md"),
            note("Journal/Day 2.md"),
            dir("Homelab"),
            note("Homelab/NAS.md"),
            note("Zed.md"),
            note("apple.md"),
            entry("pic.png", EntryKind::Image),
            entry("data.bin", EntryKind::Other),
            note("Big.md"),
        ])
    }

    #[test]
    fn folders_first_then_notes_naturally_by_stem() {
        let t = sample();
        assert_eq!(
            names(t.root()),
            ["Homelab", "Journal", "apple", "Big", "Zed"]
        );
        assert_eq!(names(&children_of(&t, "Journal")), ["Day 2", "Day 10"]);
        assert!(!t.contains(Path::new("pic.png")));
        assert!(t.contains(Path::new("Homelab/NAS.md")));
    }

    #[test]
    fn a_large_note_is_listed() {
        let t = TreeStore::new(&[entry("huge.md", EntryKind::Note { large: true })]);
        assert_eq!(names(t.root()), ["huge"]);
    }

    #[test]
    fn insert_sorts_in_and_a_folder_is_scanned() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("New/Deep")).unwrap();
        std::fs::write(root.join("New/a.md"), "").unwrap();
        std::fs::write(root.join("New/Deep/b.md"), "").unwrap();
        std::fs::write(root.join("New/pic.png"), "").unwrap();
        std::fs::write(root.join("New/.hidden.md"), "").unwrap();
        let t = sample();
        t.insert(root, Path::new("New"), true);
        assert_eq!(names(t.root())[..3], ["Homelab", "Journal", "New"]);
        assert!(t.contains(Path::new("New/Deep/b.md")));
        assert_eq!(names(&children_of(&t, "New")), ["Deep", "a"]);
        // Again: nothing doubles. Hidden and non-notes stay out.
        t.insert(root, Path::new("New"), true);
        t.insert(root, Path::new("Zed.md"), false);
        t.insert(root, Path::new("x.png"), false);
        t.insert(root, Path::new(".trash/x.md"), false);
        assert_eq!(t.root().n_items(), 6);
        assert!(!t.contains(Path::new("New/pic.png")));
        assert!(!t.contains(Path::new("New/.hidden.md")));
        // A note whose folder is unknown is dropped.
        t.insert(root, Path::new("Nowhere/x.md"), false);
        assert!(!t.contains(Path::new("Nowhere/x.md")));
    }

    #[test]
    fn remove_takes_a_folders_subtree() {
        let t = sample();
        t.remove(Path::new("Journal"));
        assert_eq!(names(t.root()), ["Homelab", "apple", "Big", "Zed"]);
        assert!(!t.contains(Path::new("Journal/Day 2.md")));
        t.remove(Path::new("nothing.md")); // fine
        t.remove(Path::new("Zed.md"));
        assert_eq!(t.root().n_items(), 3);
    }

    #[test]
    fn remap_paths_moves_a_folder_and_what_is_under_it() {
        let mut set: BTreeSet<PathBuf> = ["A".into(), "A/B".into(), "AB".into(), "C".into()].into();
        remap_paths(&mut set, Path::new("A"), Path::new("X/Y"));
        let want: BTreeSet<PathBuf> =
            ["X/Y".into(), "X/Y/B".into(), "AB".into(), "C".into()].into();
        assert_eq!(set, want);
        // Nothing under the path: unchanged.
        remap_paths(&mut set, Path::new("Q"), Path::new("R"));
        assert_eq!(set, want);
    }

    #[test]
    fn rename_moves_a_row_and_its_subtree() {
        let t = sample();
        let journal = t.item(Path::new("Journal")).unwrap();
        t.rename(Path::new("Journal"), Path::new("Homelab/Diary"));
        // Same object, new place, children re-prefixed.
        assert_eq!(t.item(Path::new("Homelab/Diary")), Some(journal.clone()));
        assert_eq!(journal.name(), "Diary");
        assert_eq!(journal.path(), "Homelab/Diary");
        assert!(!t.contains(Path::new("Journal")));
        assert!(t.contains(Path::new("Homelab/Diary/Day 2.md")));
        assert_eq!(names(&children_of(&t, "Homelab")), ["Diary", "NAS"]);
        // A note renamed in place re-sorts and relabels.
        t.rename(Path::new("Zed.md"), Path::new("Aardvark.md"));
        assert_eq!(names(t.root()), ["Homelab", "Aardvark", "apple", "Big"]);
        // Onto an existing name: the old row goes.
        t.rename(Path::new("Big.md"), Path::new("apple.md"));
        assert_eq!(names(t.root()), ["Homelab", "Aardvark", "apple"]);
        // An unknown source changes nothing.
        t.rename(Path::new("nope.md"), Path::new("x.md"));
        assert!(!t.contains(Path::new("x.md")));
    }

    /// `TreeListModel` needs GTK initialised, so these run only where there
    /// is a display (the Xvfb container, `tools/xvfb/`); both in one test,
    /// since GTK can be initialised on one thread only.
    #[test]
    fn expansion_survives_moves_and_collapses() {
        if gtk::init().is_err() {
            eprintln!("no display: skipped");
            return;
        }
        reapply_restores_expansion_lost_to_a_move();
        nested_folders_reopen_with_their_parent();
    }

    fn reapply_restores_expansion_lost_to_a_move() {
        let t = sample();
        let model = new_model(&t);
        let open: BTreeSet<PathBuf> = ["Journal".into(), "Homelab".into()].into();
        apply_expanded(&model, &open);
        // Homelab, NAS, Journal, Day 2, Day 10, apple, Big, Zed
        assert_eq!(model.n_items(), 8);
        // Moving Journal collapses it (G15)...
        t.rename(Path::new("Journal"), Path::new("Log"));
        assert_eq!(model.n_items(), 6);
        // ...and the window's set, remapped, opens it again.
        let open: BTreeSet<PathBuf> = ["Log".into(), "Homelab".into()].into();
        apply_expanded(&model, &open);
        assert_eq!(model.n_items(), 8);
    }

    fn nested_folders_reopen_with_their_parent() {
        let t = TreeStore::new(&[dir("A"), dir("A/B"), note("A/B/n.md"), note("A/m.md")]);
        let model = new_model(&t);
        let open: BTreeSet<PathBuf> = ["A".into(), "A/B".into()].into();
        apply_expanded(&model, &open);
        assert_eq!(model.n_items(), 4); // A, B, n, m
        model.row(0).unwrap().set_expanded(false);
        assert_eq!(model.n_items(), 1);
        model.row(0).unwrap().set_expanded(true);
        // GTK forgot B's expansion; the set brings it back.
        assert_eq!(model.n_items(), 3);
        apply_expanded(&model, &open);
        assert_eq!(model.n_items(), 4);
    }
}
