//! The tree's drag and drop (NOTE-06): every row is a drag source (a note
//! or a folder) and a drop target, and the list's empty space is the vault
//! root's drop target. A drop on a folder row moves into it, a drop on a
//! note row into the note's folder.

use super::rows::{Rows, below_rows, expander_at};
use super::tags::Tags;
use super::tree::{SidebarItem, TreeStore, row_item};
use super::{Handler, SidebarEvent};
use relm4::gtk::prelude::*;
use relm4::gtk::{self, gdk, glib};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

thread_local! {
    /// The row being dragged. The drop targets read it while the pointer
    /// moves (the drag's value only arrives with the drop), and it is shared
    /// by every window's sidebar, since a drag may cross windows.
    static DRAGGED: RefCell<Option<SidebarItem>> = const { RefCell::new(None) };
}

fn dragged() -> Option<SidebarItem> {
    DRAGGED.with(|d| d.borrow().clone())
}

/// The CSS classes of the drop highlights (`style.css`).
const DROP_ROW: &str = "drop-target";
const DROP_ROOT: &str = "drop-root";

/// How far from a row, in pixels, a drag still counts as over it: the gaps
/// between rows are 2 px, and the list's edge padding is a little more.
const DROP_REACH: f64 = 6.0;

/// NOTE-06: whether dragging `from` onto the folder `into` (empty for the
/// vault root) moves anything: not into itself or something inside it, and
/// not into the folder it is in already.
pub fn can_drop(from: &Path, into: &Path) -> bool {
    !from.as_os_str().is_empty()
        && !into.starts_with(from)
        && from.parent().unwrap_or(Path::new("")) != into
}

/// Where a drop of `from` (`live`: a row of this tree, `is_live`) on a
/// target that takes it `into` a folder goes: there, if that moves
/// anything.
fn drop_to(from: &Path, live: bool, into: Option<PathBuf>) -> Option<PathBuf> {
    into.filter(|into| live && can_drop(from, into))
}

/// Where a drop on the row `rel` goes: into a folder row's folder, into a
/// note row's folder (empty: the vault root).
fn drop_into(rel: &Path, is_folder: bool) -> PathBuf {
    if is_folder {
        rel.to_path_buf()
    } else {
        rel.parent().map(Path::to_path_buf).unwrap_or_default()
    }
}

/// Whether `from` is a row of `store` itself (the same object, not only the
/// same path). A drag can cross to another vault's window (`App::retiring`
/// keeps an old vault's window open), where the same path is another file.
fn is_live(store: &TreeStore, from: &SidebarItem) -> bool {
    store.item(&from.rel()).as_ref() == Some(from)
}

/// Which of the vertical `bands` (top, bottom) `y` is in or nearest to,
/// within `DROP_REACH`. Ties go to the band above.
fn nearest_band(bands: &[(f64, f64)], y: f64) -> Option<usize> {
    let distance = |&(top, bottom): &(f64, f64)| (top - y).max(y - bottom).max(0.0);
    let mut order: Vec<usize> = (0..bands.len()).collect();
    order.sort_by(|&a, &b| bands[a].0.total_cmp(&bands[b].0));
    order
        .into_iter()
        .filter(|&i| distance(&bands[i]) <= DROP_REACH)
        .min_by(|&a, &b| distance(&bands[a]).total_cmp(&distance(&bands[b])))
}

/// Where a drop on the row of `ex` goes; a placeholder row takes none.
fn row_drop_into(ex: &gtk::TreeExpander) -> Option<PathBuf> {
    ex.list_row()
        .as_ref()
        .and_then(row_item)
        .filter(|i| !i.is_placeholder())
        .map(|i| drop_into(&i.rel(), i.is_folder()))
}

/// The row of `ex`'s item.
fn item_of(ex: &glib::WeakRef<gtk::TreeExpander>) -> Option<SidebarItem> {
    ex.upgrade()
        .and_then(|e| e.list_row())
        .as_ref()
        .and_then(row_item)
}

/// What a drop target answers while a drag is over it.
fn action(into: Option<&PathBuf>) -> gdk::DragAction {
    if into.is_some() {
        gdk::DragAction::MOVE
    } else {
        gdk::DragAction::empty()
    }
}

/// One tree's drag and drop. Its rows and its list share the drop
/// highlight, so the pointer crossing from a row to the gap beside it moves
/// one highlight rather than dropping one and raising another.
#[derive(Clone)]
pub(super) struct Dnd {
    pub(super) store: TreeStore,
    pub(super) model: gtk::TreeListModel,
    pub(super) rows: Rows,
    pub(super) tags: Tags,
    pub(super) on: Handler,
    /// The list row wearing the highlight.
    pub(super) lit: Rc<RefCell<Option<glib::WeakRef<gtk::Widget>>>>,
}

impl Dnd {
    /// Light the folder `into` (empty: the vault root, on `list`), or
    /// nothing.
    fn light(&self, list: &gtk::Widget, into: Option<&Path>) {
        let old = self.lit.take().and_then(|o| o.upgrade());
        if let Some(old) = old {
            old.remove_css_class(DROP_ROW);
        }
        list.remove_css_class(DROP_ROOT);
        let Some(into) = into else { return };
        if into.as_os_str().is_empty() {
            list.add_css_class(DROP_ROOT);
            return;
        }
        // The list's own row (the expander's parent), so the whole width
        // tints. A folder that isn't bound (scrolled away) isn't shown.
        let row = self
            .store
            .item(into)
            .and_then(|i| self.rows.widget(&i))
            .and_then(|w| w.parent());
        if let Some(row) = row {
            row.add_css_class(DROP_ROW);
            *self.lit.borrow_mut() = Some(row.downgrade());
        }
    }

    /// The row of `ex` is a drag source and a drop target.
    pub(super) fn attach_row(&self, ex: &gtk::TreeExpander) {
        ex.add_controller(drag_source(ex));
        let target = gtk::DropTarget::new(SidebarItem::static_type(), gdk::DragAction::MOVE);
        let (this, weak) = (self.clone(), ex.downgrade());
        target.connect_enter(move |_, _, _| this.row_over(&weak));
        let (this, weak) = (self.clone(), ex.downgrade());
        target.connect_motion(move |_, _, _| this.row_over(&weak));
        let (this, weak) = (self.clone(), ex.downgrade());
        target.connect_leave(move |_| this.light_row(&weak, None));
        let (this, weak) = (self.clone(), ex.downgrade());
        target.connect_drop(move |_, value, _, _| this.row_drop(&weak, value));
        ex.add_controller(target);
    }

    /// The highlight for a drag over the row of `ex`: the folder's row, or
    /// the list for the root.
    fn light_row(&self, ex: &glib::WeakRef<gtk::TreeExpander>, into: Option<&Path>) {
        let list = ex
            .upgrade()
            .and_then(|ex| ex.ancestor(gtk::ListView::static_type()));
        if let Some(list) = list {
            self.light(&list, into);
        }
    }

    fn row_over(&self, ex: &glib::WeakRef<gtk::TreeExpander>) -> gdk::DragAction {
        let into = ex.upgrade().and_then(|e| row_drop_into(&e));
        let into = dragged().and_then(|f| drop_to(&f.rel(), is_live(&self.store, &f), into));
        self.light_row(ex, into.as_deref());
        action(into.as_ref())
    }

    fn row_drop(&self, ex: &glib::WeakRef<gtk::TreeExpander>, value: &glib::Value) -> bool {
        self.light_row(ex, None);
        let (Ok(from), Some(into)) = (
            value.get::<SidebarItem>(),
            ex.upgrade().and_then(|e| row_drop_into(&e)),
        ) else {
            return false;
        };
        self.drop(&from, Some(into))
    }

    /// Ask for the move of `from` `into` a folder, if it moves anything.
    fn drop(&self, from: &SidebarItem, into: Option<PathBuf>) -> bool {
        let live = is_live(&self.store, from);
        let from = from.rel();
        let Some(into) = drop_to(&from, live, into) else {
            return false;
        };
        (self.on)(SidebarEvent::MoveInto { from, into });
        true
    }

    /// Where a drop at `x`, `y` on the list (not on a row) goes: the vault
    /// root on the empty space; what is left of the list, a row's padding
    /// and the gaps between rows, belongs to the nearest row, so the
    /// highlight holds still across them.
    fn root_into(&self, list: &gtk::ListView, x: f64, y: f64) -> Option<PathBuf> {
        if below_rows(list, &self.model, &self.rows, &self.tags, y) {
            return Some(PathBuf::new());
        }
        row_drop_into(&self.drop_row_at(list, x, y)?)
    }

    /// The row a drag at `x`, `y` (in `list`'s coordinates) belongs to: the
    /// one under it, its padding included, or the nearest across a gap.
    fn drop_row_at(&self, list: &gtk::ListView, x: f64, y: f64) -> Option<gtk::TreeExpander> {
        if let Some(ex) = expander_at(list, x, y) {
            return Some(ex);
        }
        let rows: Vec<(gtk::TreeExpander, (f64, f64))> = self
            .rows
            .expanders()
            .into_iter()
            .filter(|ex| ex.is_mapped())
            .filter_map(|ex| {
                let area = ex.parent()?.compute_bounds(list)?;
                let top = f64::from(area.y());
                Some((ex, (top, top + f64::from(area.height()))))
            })
            .collect();
        let bands: Vec<(f64, f64)> = rows.iter().map(|(_, band)| *band).collect();
        let at = nearest_band(&bands, y)?;
        rows.into_iter().nth(at).map(|(ex, _)| ex)
    }

    /// The list's drop target (NOTE-06) heard a drag at `x`, `y`.
    pub(super) fn root_over(&self, target: &gtk::DropTarget, x: f64, y: f64) -> gdk::DragAction {
        let Some(list) = target.widget().and_downcast::<gtk::ListView>() else {
            return gdk::DragAction::empty();
        };
        let into = self.root_into(&list, x, y);
        let into = dragged().and_then(|f| drop_to(&f.rel(), is_live(&self.store, &f), into));
        self.light(list.upcast_ref(), into.as_deref());
        action(into.as_ref())
    }

    /// The drag left the list.
    pub(super) fn root_leave(&self, target: &gtk::DropTarget) {
        if let Some(list) = target.widget() {
            self.light(&list, None);
        }
    }

    /// A drop on the list, not on a row.
    pub(super) fn root_drop(
        &self,
        target: &gtk::DropTarget,
        value: &glib::Value,
        x: f64,
        y: f64,
    ) -> bool {
        let Some(list) = target.widget().and_downcast::<gtk::ListView>() else {
            return false;
        };
        self.light(list.upcast_ref(), None);
        let Ok(from) = value.get::<SidebarItem>() else {
            return false;
        };
        let into = self.root_into(&list, x, y);
        self.drop(&from, into)
    }
}

/// The row of `ex` as a drag source: a note or a folder, not a New Folder
/// row.
fn drag_source(ex: &gtk::TreeExpander) -> gtk::DragSource {
    let drag = gtk::DragSource::new();
    drag.set_actions(gdk::DragAction::MOVE);
    let weak = ex.downgrade();
    drag.connect_prepare(move |_, _, _| {
        let item = item_of(&weak).filter(|i| !i.is_placeholder())?;
        Some(gdk::ContentProvider::for_value(&item.to_value()))
    });
    let weak = ex.downgrade();
    drag.connect_drag_begin(move |src, _| {
        let Some(ex) = weak.upgrade() else { return };
        DRAGGED.with(|d| *d.borrow_mut() = item_of(&weak));
        // A still picture: the row's widget may be recycled for another
        // item mid-drag.
        let icon = gtk::WidgetPaintable::new(Some(&ex)).current_image();
        src.set_icon(Some(&icon), 0, 0);
    });
    drag.connect_drag_end(|_, _, _| DRAGGED.with(|d| *d.borrow_mut() = None));
    drag
}

#[cfg(test)]
mod tests {
    use super::super::tree::tests::sample;
    use super::*;

    #[test]
    fn a_gap_between_rows_belongs_to_the_nearest_row() {
        let rows = [(40.0, 72.0), (0.0, 32.0), (34.0, 38.0)];
        // Inside a row.
        assert_eq!(nearest_band(&rows, 10.0), Some(1));
        // In a gap: the nearer row, and the upper one on a tie.
        assert_eq!(nearest_band(&rows, 32.5), Some(1));
        assert_eq!(nearest_band(&rows, 33.0), Some(1));
        assert_eq!(nearest_band(&rows, 33.5), Some(2));
        // Too far from any row.
        assert_eq!(nearest_band(&rows, 79.0), None);
        assert_eq!(nearest_band(&[], 5.0), None);
    }

    #[test]
    fn a_drop_must_move_something() {
        let ok = |from: &str, into: &str| can_drop(Path::new(from), Path::new(into));
        assert!(ok("a.md", "F"));
        assert!(ok("F/a.md", ""));
        assert!(ok("F", "G"));
        assert!(ok("F/Sub", "G/H"));
        // Into itself, below itself, where it is already.
        assert!(!ok("F", "F"));
        assert!(!ok("F", "F/Sub"));
        assert!(!ok("a.md", ""));
        assert!(!ok("F/a.md", "F"));
        assert!(!ok("F/Sub", "F"));
        // A name that only starts like it is another folder.
        assert!(ok("F", "F2"));
        assert!(!ok("", "F"));
    }

    #[test]
    fn a_drop_on_a_note_goes_to_its_folder() {
        assert_eq!(drop_into(Path::new("F/a.md"), false), Path::new("F"));
        assert_eq!(drop_into(Path::new("a.md"), false), Path::new(""));
        assert_eq!(drop_into(Path::new("F/Sub"), true), Path::new("F/Sub"));
        // Onto a note in the folder the item is in: nothing to move.
        let into = drop_into(Path::new("F/b.md"), false);
        assert!(!can_drop(Path::new("F/a.md"), &into));
        assert!(can_drop(Path::new("a.md"), &into));
    }

    #[test]
    fn a_drop_goes_where_its_target_says_only_for_a_live_row_that_moves() {
        let to = |from: &str, live, into: Option<&str>| {
            drop_to(Path::new(from), live, into.map(PathBuf::from))
        };
        assert_eq!(to("a.md", true, Some("F")), Some(PathBuf::from("F")));
        assert_eq!(to("F/a.md", true, Some("")), Some(PathBuf::new()));
        // Another vault's row, a target that takes nothing, no move.
        assert_eq!(to("a.md", false, Some("F")), None);
        assert_eq!(to("a.md", true, None), None);
        assert_eq!(to("F/a.md", true, Some("F")), None);
    }

    #[test]
    fn a_dragged_row_must_belong_to_this_tree() {
        let (mine, other) = (sample(), sample());
        let row = mine.item(Path::new("Zed.md")).unwrap();
        assert!(is_live(&mine, &row));
        // The same path in another vault's tree is another file.
        assert!(!is_live(&other, &row));
        // A row that left the tree isn't live either.
        mine.remove(Path::new("Zed.md"));
        assert!(!is_live(&mine, &row));
    }
}
