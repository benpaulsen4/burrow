//! The vault's folder tree (NAV-01): [`TreeStore`], nested
//! `gio::ListStore`s of [`SidebarItem`]s shared by every window of the
//! vault, and the per-window `gtk::TreeListModel` over it.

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
        #[property(get, set, construct_only, name = "is-folder")]
        pub is_folder: std::cell::Cell<bool>,
        pub rel: RefCell<PathBuf>,
        /// The row New Folder shows where the folder will go. It is
        /// in the shared store but only its owner's sidebar shows it.
        pub placeholder: std::cell::Cell<bool>,
        pub owner: std::cell::Cell<u64>,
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
    pub(super) fn new(rel: &Path, is_dir: bool) -> SidebarItem {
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
    }

    pub(super) fn children(&self) -> Option<gio::ListStore> {
        self.imp().children.borrow().clone()
    }

    /// The stand-in for a folder being made (see `TreeStore::add_placeholder`).
    pub(super) fn new_placeholder(parent: &Path, owner: u64) -> SidebarItem {
        // A hidden name: no real row can have this path.
        let item = SidebarItem::new(&parent.join(PLACEHOLDER_NAME), true);
        // Nothing opens under it.
        *item.imp().children.borrow_mut() = None;
        item.imp().placeholder.set(true);
        item.imp().owner.set(owner);
        item.set_name(gettext("New Folder"));
        item
    }

    pub fn is_placeholder(&self) -> bool {
        self.imp().placeholder.get()
    }

    pub(super) fn owner(&self) -> u64 {
        self.imp().owner.get()
    }
}

/// The file name a placeholder row's path ends in. Hidden names never reach
/// the tree, so it can't clash with a real row.
pub(super) const PLACEHOLDER_NAME: &str = ".burrow-new-folder";

/// Folders first, then natural order by what the row shows (NAV-01).
fn item_cmp(a: &glib::Object, b: &glib::Object) -> Ordering {
    let (a, b) = (
        a.downcast_ref::<SidebarItem>().expect("sidebar item"),
        b.downcast_ref::<SidebarItem>().expect("sidebar item"),
    );
    // A folder being made goes first among the folders, where GNOME Files
    // puts it too.
    b.is_placeholder()
        .cmp(&a.is_placeholder())
        .then_with(|| b.is_folder().cmp(&a.is_folder()))
        .then_with(|| vault::natural_cmp(&a.name(), &b.name()))
        .then_with(|| a.rel().cmp(&b.rel()))
}

struct TreeInner {
    root: gio::ListStore,
    /// Every row by its path, so lookups don't walk the tree.
    index: RefCell<HashMap<PathBuf, SidebarItem>>,
    /// ED-18, §20: the vault's attachments folder, left out of the tree
    /// while it holds no notes.
    attachments: RefCell<Option<PathBuf>>,
    /// The attachments folder's row while it is left out: in `index` (what
    /// is made in it still finds its store) but in no store.
    parked: RefCell<Option<SidebarItem>>,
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
            attachments: RefCell::new(None),
            parked: RefCell::new(None),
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

    /// ED-18, §20 (milestone 3): `rel` is the vault's attachments folder
    /// (`attach::shared_folder`; None when attachments go beside each
    /// note). It is left out of the tree while it holds no notes, and shows
    /// again when one appears, as the watcher reports.
    pub fn set_attachments(&self, rel: Option<PathBuf>) {
        *self.0.attachments.borrow_mut() = rel;
        self.sync_attachments();
    }

    /// Whether a change at `rel` can change what the attachments rule
    /// shows: it is at, in or above the attachments folder, or the parked
    /// row's place now (moved with its parent). Only those changes scan the
    /// index, so a bulk watcher batch elsewhere costs nothing here.
    fn touches_attachments(&self, rel: &Path) -> bool {
        let related = |a: &Path| a.starts_with(rel) || rel.starts_with(a);
        self.0.attachments.borrow().as_deref().is_some_and(related)
            || self
                .0
                .parked
                .borrow()
                .as_ref()
                .is_some_and(|i| related(&i.rel()))
    }

    /// Park or unpark the attachments folder's row, as the rule says now.
    fn sync_attachments(&self) {
        let att = self.0.attachments.borrow().clone();
        let has_notes = |a: &Path| {
            self.0
                .index
                .borrow()
                .iter()
                .any(|(p, i)| p.starts_with(a) && !i.is_folder())
        };
        // A parked row that is no longer the empty attachments folder (it
        // moved, or a note appeared in it) goes back into its folder.
        let parked = self.0.parked.borrow().clone();
        if let Some(item) = parked {
            let rel = item.rel();
            let gone = self.item(&rel).is_none_or(|i| i != item);
            if gone || att.as_deref() != Some(rel.as_path()) || has_notes(&rel) {
                *self.0.parked.borrow_mut() = None;
                if !gone && let Some(store) = self.store_for(&rel) {
                    store.insert_sorted(&item, item_cmp);
                }
            } else {
                return;
            }
        }
        let Some(att) = att else { return };
        let Some(item) = self.item(&att).filter(SidebarItem::is_folder) else {
            return;
        };
        if has_notes(&att) {
            return;
        }
        if let Some(store) = self.store_for(&att)
            && let Some(pos) = store.find(&item)
        {
            store.remove(pos);
        }
        *self.0.parked.borrow_mut() = Some(item);
    }

    /// The root folder's children.
    pub fn root(&self) -> &gio::ListStore {
        &self.0.root
    }

    pub fn contains(&self, rel: &Path) -> bool {
        self.0.index.borrow().contains_key(rel)
    }

    pub(super) fn item(&self, rel: &Path) -> Option<SidebarItem> {
        self.0.index.borrow().get(rel).cloned()
    }

    /// Every folder of the vault, as paths, in tree order (a folder before
    /// what is in it, siblings naturally ordered): Move To…'s list.
    pub fn folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = self
            .0
            .index
            .borrow()
            .values()
            .filter(|i| i.is_folder())
            .map(SidebarItem::rel)
            .collect();
        folders.sort_by(|a, b| cmp_paths(a, b));
        folders
    }

    /// Show a stand-in row for a folder about to be made in `parent` (the
    /// root when empty), owned by the sidebar `owner`. It lives in the shared
    /// store, so it stays put when other windows change the tree; every other
    /// sidebar's filter hides it. None if `parent` isn't a folder here. Take
    /// it out with `remove_placeholder`.
    pub(super) fn add_placeholder(&self, parent: &Path, owner: u64) -> Option<Placeholder> {
        let (store, parent_item) = if parent.as_os_str().is_empty() {
            (self.0.root.clone(), None)
        } else {
            let p = self.item(parent).filter(SidebarItem::is_folder)?;
            (p.children()?, Some(p))
        };
        let item = SidebarItem::new_placeholder(parent, owner);
        store.insert_sorted(&item, item_cmp);
        Some(Placeholder {
            item,
            store,
            parent: parent_item,
        })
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
        if self.touches_attachments(rel) {
            self.sync_attachments();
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
        if self.touches_attachments(rel) {
            self.sync_attachments();
        }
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
            let Some(new) = vault::reprefix(&old, from, to) else {
                continue;
            };
            i.set_rel(&new);
            self.0.index.borrow_mut().insert(new, i);
        }
        // A parked attachments folder moved with its parent stays out of
        // every store until `sync_attachments` puts it back.
        let parked = self.0.parked.borrow().as_ref() == Some(&item);
        if !parked {
            store.insert_sorted(&item, item_cmp);
        }
        if self.touches_attachments(from) || self.touches_attachments(to) {
            self.sync_attachments();
        }
    }
}

/// A New Folder row on show (see `TreeStore::add_placeholder`).
pub struct Placeholder {
    pub(super) item: SidebarItem,
    store: gio::ListStore,
    /// The folder it is in, None for the root. Its path is read when needed:
    /// another window may rename the folder meanwhile.
    parent: Option<SidebarItem>,
}

impl Placeholder {
    /// The folder the new one goes in, as it is named now.
    pub fn parent(&self) -> PathBuf {
        self.parent
            .as_ref()
            .map(SidebarItem::rel)
            .unwrap_or_default()
    }

    /// Take the row out of the tree.
    pub(super) fn remove(&self) {
        if let Some(pos) = self.store.find(&self.item) {
            self.store.remove(pos);
        }
    }
}

/// Folders before what is in them, siblings in natural order.
fn cmp_paths(a: &Path, b: &Path) -> Ordering {
    let (mut ai, mut bi) = (a.components(), b.components());
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let o = vault::natural_cmp(
                    &x.as_os_str().to_string_lossy(),
                    &y.as_os_str().to_string_lossy(),
                );
                if o != Ordering::Equal {
                    return o;
                }
            }
        }
    }
}

/// What the sidebar `token` shows of a store: everything, except the New
/// Folder rows other sidebars made.
pub(super) fn visible_to(store: &impl IsA<gio::ListModel>, token: u64) -> gtk::FilterListModel {
    let filter = gtk::CustomFilter::new(move |o| {
        o.downcast_ref::<SidebarItem>()
            .is_none_or(|i| !i.is_placeholder() || i.owner() == token)
    });
    gtk::FilterListModel::new(Some(store.clone()), Some(filter))
}

pub(super) fn new_model(store: &TreeStore, token: u64) -> gtk::TreeListModel {
    gtk::TreeListModel::new(visible_to(store.root(), token), false, false, move |item| {
        item.downcast_ref::<SidebarItem>()
            .and_then(SidebarItem::children)
            .map(|c| visible_to(&c, token).upcast::<gio::ListModel>())
    })
}

/// Hands each sidebar its own token, to tell their New Folder rows apart.
pub(super) fn next_token() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Re-expand every folder in `expanded` that is showing and collapsed, going
/// down into the folders it opens (G15: GTK drops a row's expansion when the
/// row leaves the model, and when its parent collapses).
pub(super) fn apply_expanded(model: &gtk::TreeListModel, expanded: &BTreeSet<PathBuf>) {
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
pub(super) fn remap_paths(set: &mut BTreeSet<PathBuf>, from: &Path, to: &Path) {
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
pub(super) fn find_row(model: &gtk::TreeListModel, rel: &Path) -> Option<gtk::TreeListRow> {
    (0..model.n_items())
        .filter_map(|i| model.row(i))
        .find(|r| row_item(r).is_some_and(|it| it.rel() == rel))
}

/// The row whose item is `item` itself (placeholders share paths across
/// windows, so a path can't tell them apart).
pub(super) fn find_row_of(
    model: &gtk::TreeListModel,
    item: &SidebarItem,
) -> Option<gtk::TreeListRow> {
    (0..model.n_items())
        .filter_map(|i| model.row(i))
        .find(|r| row_item(r).as_ref() == Some(item))
}

pub(super) fn row_item(row: &gtk::TreeListRow) -> Option<SidebarItem> {
    row.item().and_downcast::<SidebarItem>()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in crate::app::sidebar) fn entry(path: &str, kind: EntryKind) -> Entry {
        Entry {
            path: PathBuf::from(path),
            kind,
            symlink: false,
        }
    }

    pub(in crate::app::sidebar) fn note(path: &str) -> Entry {
        entry(path, EntryKind::Note { large: false })
    }

    pub(in crate::app::sidebar) fn dir(path: &str) -> Entry {
        entry(path, EntryKind::Folder)
    }

    /// The names of a store's rows, in order.
    pub(in crate::app::sidebar) fn names(store: &gio::ListStore) -> Vec<String> {
        (0..store.n_items())
            .map(|i| store.item(i).and_downcast::<SidebarItem>().unwrap().name())
            .collect()
    }

    pub(in crate::app::sidebar) fn children_of(t: &TreeStore, rel: &str) -> gio::ListStore {
        t.item(Path::new(rel)).unwrap().children().unwrap()
    }

    pub(in crate::app::sidebar) fn sample() -> TreeStore {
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
    fn the_attachments_folder_shows_only_while_it_holds_notes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let t = TreeStore::new(&[dir("attachments"), dir("attachments/old"), note("a.md")]);
        t.set_attachments(Some(PathBuf::from("attachments")));
        assert_eq!(names(t.root()), ["a"]);
        // Still known: what the watcher reports in it finds its folder.
        assert!(t.contains(Path::new("attachments")));
        t.insert(root, Path::new("attachments/pic.png"), false);
        assert_eq!(names(t.root()), ["a"]);
        // A note in it, at any depth, shows it again; it goes once more
        // when the note does.
        t.insert(root, Path::new("attachments/old/Kept.md"), false);
        assert_eq!(names(t.root()), ["attachments", "a"]);
        assert_eq!(names(&children_of(&t, "attachments/old")), ["Kept"]);
        t.remove(Path::new("attachments/old/Kept.md"));
        assert_eq!(names(t.root()), ["a"]);
        // Without the rule it shows.
        t.set_attachments(None);
        assert_eq!(names(t.root()), ["attachments", "a"]);
    }

    #[test]
    fn the_attachments_rule_follows_renames_and_new_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let t = TreeStore::new(&[dir("Media"), dir("Media/img"), note("a.md")]);
        t.set_attachments(Some(PathBuf::from("Media/img")));
        assert_eq!(names(&children_of(&t, "Media")), Vec::<String>::new());
        // Its parent moves: it is no longer the attachments folder, so it shows.
        t.rename(Path::new("Media"), Path::new("Pics"));
        assert_eq!(names(&children_of(&t, "Pics")), ["img"]);
        // A folder made where the rule points is left out at once.
        std::fs::create_dir_all(root.join("Media/img")).unwrap();
        t.insert(root, Path::new("Media"), true);
        assert_eq!(names(t.root()), ["Media", "Pics", "a"]);
        assert_eq!(names(&children_of(&t, "Media")), Vec::<String>::new());
        // Renaming the hidden folder itself shows it under its new name.
        t.rename(Path::new("Media/img"), Path::new("Media/photos"));
        assert_eq!(names(&children_of(&t, "Media")), ["photos"]);
        // And a folder renamed to the attachments folder is left out.
        t.rename(Path::new("Media/photos"), Path::new("Media/img"));
        assert_eq!(names(&children_of(&t, "Media")), Vec::<String>::new());
        t.remove(Path::new("Media/img"));
        assert!(!t.contains(Path::new("Media/img")));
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
        assert_eq!(journal.rel(), Path::new("Homelab/Diary"));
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

    #[test]
    fn folders_come_in_tree_order() {
        let t = TreeStore::new(&[
            dir("Journal"),
            dir("Journal/2026"),
            dir("Journal/2 old"),
            dir("Homelab"),
            dir("Journal2"),
            note("Journal/a.md"),
        ]);
        let got: Vec<String> = t
            .folders()
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            got,
            [
                "Homelab",
                "Journal",
                "Journal/2 old",
                "Journal/2026",
                "Journal2"
            ]
        );
    }

    #[test]
    fn a_placeholder_sorts_first_among_folders_and_goes_without_a_trace() {
        let t = sample();
        let ph = t.add_placeholder(Path::new(""), 1).unwrap();
        assert_eq!(names(t.root())[0], "New Folder");
        assert_eq!(t.root().n_items(), 6);
        // Not a real row: no path lookup finds it, no folder list has it.
        assert!(t.folders().iter().all(|p| !p.ends_with(PLACEHOLDER_NAME)));
        assert!(!t.contains(&ph.item.rel()));
        assert_eq!(ph.parent(), PathBuf::new());
        ph.remove();
        assert_eq!(t.root().n_items(), 5);
        // In a folder; the folder's rename moves it along, and it reads the
        // folder's path as it is then.
        let inner = t.add_placeholder(Path::new("Journal"), 1).unwrap();
        assert_eq!(names(&children_of(&t, "Journal"))[0], "New Folder");
        t.rename(Path::new("Journal"), Path::new("Log"));
        assert_eq!(inner.parent(), Path::new("Log"));
        inner.remove();
        assert_eq!(names(&children_of(&t, "Log")), ["Day 2", "Day 10"]);
        // Not in a note, not in a folder that isn't there.
        assert!(t.add_placeholder(Path::new("Zed.md"), 1).is_none());
        assert!(t.add_placeholder(Path::new("Nowhere"), 1).is_none());
    }

    /// `TreeListModel` needs GTK initialised: these run from the crate's one
    /// GTK test, through `sidebar::tests::with_display`.
    pub(in crate::app::sidebar) fn with_display() {
        a_placeholder_shows_in_its_own_window_only();
        expansion_survives_a_drop_into_a_folder_and_back_to_the_root();
        reapply_restores_expansion_lost_to_a_move();
        nested_folders_reopen_with_their_parent();
    }

    /// Two windows (two models over one store): only the one that made the
    /// New Folder row shows it, and nothing about it collapses a folder.
    fn a_placeholder_shows_in_its_own_window_only() {
        let t = sample();
        let (mine, other) = (new_model(&t, 1), new_model(&t, 2));
        let open: BTreeSet<PathBuf> = ["Journal".into(), "Homelab".into()].into();
        apply_expanded(&mine, &open);
        apply_expanded(&other, &open);
        assert_eq!((mine.n_items(), other.n_items()), (8, 8));
        let ph = t.add_placeholder(Path::new("Journal"), 1).unwrap();
        assert_eq!(mine.n_items(), 9);
        assert_eq!(other.n_items(), 8);
        let at = |m: &gtk::TreeListModel, i| row_item(&m.row(i).unwrap()).unwrap();
        // Homelab, NAS, Journal, <New Folder>, Day 2, ...
        assert!(at(&mine, 3).is_placeholder());
        assert!(at(&mine, 3).children().is_none());
        // Another window's rename of a folder collapses rows (G15); the
        // placeholder stays where it was made.
        let root_ph = t.add_placeholder(Path::new(""), 2).unwrap();
        assert_eq!((mine.n_items(), other.n_items()), (9, 9));
        t.rename(Path::new("Homelab"), Path::new("Lab"));
        apply_expanded(&mine, &BTreeSet::from(["Journal".into(), "Lab".into()]));
        apply_expanded(&other, &BTreeSet::from(["Journal".into(), "Lab".into()]));
        assert_eq!((mine.n_items(), other.n_items()), (9, 9));
        ph.remove();
        root_ph.remove();
        assert_eq!((mine.n_items(), other.n_items()), (8, 8));
    }

    /// A drop is a rename of the row: it collapses (G15) and the window's
    /// set, remapped, opens it again, wherever it went.
    fn expansion_survives_a_drop_into_a_folder_and_back_to_the_root() {
        let t = TreeStore::new(&[
            dir("A"),
            dir("A/B"),
            note("A/B/n.md"),
            dir("C"),
            note("C/m.md"),
        ]);
        let model = new_model(&t, 0);
        let mut open: BTreeSet<PathBuf> = ["A".into(), "A/B".into(), "C".into()].into();
        apply_expanded(&model, &open);
        // A, B, n, C, m
        assert_eq!(model.n_items(), 5);
        // B into C.
        remap_paths(&mut open, Path::new("A/B"), Path::new("C/B"));
        t.rename(Path::new("A/B"), Path::new("C/B"));
        apply_expanded(&model, &open);
        // A, C, B, n, m
        assert_eq!(model.n_items(), 5);
        // C back to the root's ... C/B to the root.
        remap_paths(&mut open, Path::new("C/B"), Path::new("B"));
        t.rename(Path::new("C/B"), Path::new("B"));
        apply_expanded(&model, &open);
        // A, B, n, C, m
        assert_eq!(model.n_items(), 5);
    }

    fn reapply_restores_expansion_lost_to_a_move() {
        let t = sample();
        let model = new_model(&t, 0);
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
        let model = new_model(&t, 0);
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
