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

mod tags;
mod tree;

use super::click::{OpenKind, open_kind};
use super::context_menu::{self, menu_anchor, popup_menu};
use super::tag_view::TagEntry;
use crate::i18n::gettext;
use relm4::gtk::prelude::*;
use relm4::gtk::{self, gio, glib};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tags::{Tags, tag_entry};
pub use tree::{Placeholder, SidebarItem, TreeStore};
use tree::{apply_expanded, find_row, find_row_of, new_model, next_token, remap_paths, row_item};

/// Where the folder name popover's arrow points along its row.
const FOLDER_POPOVER_X: i32 = 48;

/// NOTE-06: whether dragging `from` onto the folder `into` (empty for the
/// vault root) moves anything: not into itself or something inside it, and
/// not into the folder it is in already.
pub fn can_drop(from: &Path, into: &Path) -> bool {
    !from.as_os_str().is_empty()
        && !into.starts_with(from)
        && from.parent().unwrap_or(Path::new("")) != into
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

/// The widget of the bound row showing `item`.
fn bound_widget(bound: &RefCell<HashMap<usize, Bound>>, item: &SidebarItem) -> Option<gtk::Widget> {
    bound.borrow().values().find_map(|b| {
        let ex = b.widget.upgrade()?;
        let shown = ex.list_row().and_then(|r| row_item(&r));
        (shown.as_ref() == Some(item)).then(|| ex.upcast())
    })
}

/// The drop highlight of one tree (NOTE-06). The rows and the list share
/// it, so the pointer crossing from a row to the gap beside it moves one
/// highlight rather than dropping one and raising another.
#[derive(Clone)]
struct DropMark {
    store: TreeStore,
    bound: Rc<RefCell<HashMap<usize, Bound>>>,
    /// The list row wearing the highlight.
    row: Rc<RefCell<Option<glib::WeakRef<gtk::Widget>>>>,
}

impl DropMark {
    /// Light the folder `into` (empty: the vault root, on `list`), or
    /// nothing.
    fn show(&self, list: &gtk::Widget, into: Option<&Path>) {
        let old = self.row.take().and_then(|o| o.upgrade());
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
            .and_then(|i| bound_widget(&self.bound, &i))
            .and_then(|w| w.parent());
        if let Some(row) = row {
            row.add_css_class(DROP_ROW);
            *self.row.borrow_mut() = Some(row.downgrade());
        }
    }
}

/// Where a drop on the row of `ex` goes; a placeholder row takes none.
fn row_drop_into(ex: &gtk::TreeExpander) -> Option<PathBuf> {
    ex.list_row()
        .as_ref()
        .and_then(row_item)
        .filter(|i| !i.is_placeholder())
        .map(|i| drop_into(&i.rel(), i.is_folder()))
}

/// How far from a row, in pixels, a drag still counts as over it: the gaps
/// between rows are 2 px, and the list's edge padding is a little more.
const DROP_REACH: f64 = 6.0;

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

/// The row a drag at `x`, `y` (in `list`'s coordinates) belongs to: the one
/// under it, its padding included, or the nearest across a gap.
fn drop_row_at(
    list: &gtk::ListView,
    bound: &RefCell<HashMap<usize, Bound>>,
    x: f64,
    y: f64,
) -> Option<gtk::TreeExpander> {
    if let Some(ex) = expander_at(list, x, y) {
        return Some(ex);
    }
    let rows: Vec<(gtk::TreeExpander, (f64, f64))> = bound
        .borrow()
        .values()
        .filter_map(|b| {
            let ex = b.widget.upgrade().filter(|e| e.is_mapped())?;
            let area = ex.parent()?.compute_bounds(list)?;
            let top = f64::from(area.y());
            Some((ex, (top, top + f64::from(area.height()))))
        })
        .collect();
    let bands: Vec<(f64, f64)> = rows.iter().map(|(_, band)| *band).collect();
    let at = nearest_band(&bands, y)?;
    rows.into_iter().nth(at).map(|(ex, _)| ex)
}

/// NOTE-06: the row is a drag source (a note or a folder) and a drop target:
/// a drop on a folder row moves into it, a drop on a note row into the note's
/// folder. `on` hears of a drop.
fn add_drag_and_drop(ex: &gtk::TreeExpander, on: Handler, store: TreeStore, marks: DropMark) {
    let item_of = |w: &glib::WeakRef<gtk::TreeExpander>| {
        w.upgrade()
            .and_then(|e| e.list_row())
            .as_ref()
            .and_then(row_item)
    };
    let drag = gtk::DragSource::new();
    drag.set_actions(gtk::gdk::DragAction::MOVE);
    let weak = ex.downgrade();
    drag.connect_prepare(move |_, _, _| {
        let item = item_of(&weak).filter(|i| !i.is_placeholder())?;
        Some(gtk::gdk::ContentProvider::for_value(&item.to_value()))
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
    ex.add_controller(drag);

    // Where a drop on this row goes: a folder takes it, a note's folder does
    // (empty: the vault root).
    let target_of =
        |w: &glib::WeakRef<gtk::TreeExpander>| w.upgrade().and_then(|e| row_drop_into(&e));
    // The highlight: the folder's row, or the list for the root.
    let mark = move |w: &glib::WeakRef<gtk::TreeExpander>, into: Option<&Path>| {
        let list = w
            .upgrade()
            .and_then(|ex| ex.ancestor(gtk::ListView::static_type()));
        if let Some(list) = list {
            marks.show(&list, into);
        }
    };
    let target = gtk::DropTarget::new(SidebarItem::static_type(), gtk::gdk::DragAction::MOVE);
    let weak = ex.downgrade();
    let st = store.clone();
    let mark_over = mark.clone();
    let over = move |_: &gtk::DropTarget, _: f64, _: f64| {
        let into = target_of(&weak)
            .zip(dragged().filter(|f| is_live(&st, f)))
            .filter(|(into, from)| can_drop(&from.rel(), into))
            .map(|(into, _)| into);
        mark_over(&weak, into.as_deref());
        if into.is_some() {
            gtk::gdk::DragAction::MOVE
        } else {
            gtk::gdk::DragAction::empty()
        }
    };
    let over = Rc::new(over);
    let o = over.clone();
    target.connect_enter(move |t, x, y| o(t, x, y));
    target.connect_motion(move |t, x, y| over(t, x, y));
    let (weak, m) = (ex.downgrade(), mark.clone());
    target.connect_leave(move |_| m(&weak, None));
    let weak = ex.downgrade();
    target.connect_drop(move |_, value, _, _| {
        mark(&weak, None);
        let (Ok(from), Some(into)) = (value.get::<SidebarItem>(), target_of(&weak)) else {
            return false;
        };
        if !is_live(&store, &from) {
            return false;
        }
        let from = from.rel();
        let ok = can_drop(&from, &into);
        if ok {
            on(SidebarEvent::MoveInto { from, into });
        }
        ok
    });
    ex.add_controller(target);
}

/// The row's expander at `x`, `y` (in `list`'s coordinates), the row's own
/// padding around it included.
fn expander_at(list: &gtk::ListView, x: f64, y: f64) -> Option<gtk::TreeExpander> {
    let list: &gtk::Widget = list.upcast_ref();
    let mut w = list.pick(x, y, gtk::PickFlags::DEFAULT)?;
    loop {
        if &w == list {
            return None;
        }
        if let Some(ex) = w.downcast_ref::<gtk::TreeExpander>() {
            return Some(ex.clone());
        }
        let parent = w.parent()?;
        if &parent == list {
            // The list's row itself: its expander is its child.
            return w.first_child().and_downcast();
        }
        w = parent;
    }
}

/// Whether `y` is the vault root's: in `strip` (top, bottom: the band
/// between the tree and the Tags heading) or at or below `end` (the bottom
/// of the list's last row, when it is on show).
fn in_root_area(y: f64, strip: Option<(f64, f64)>, end: Option<f64>) -> bool {
    strip.is_some_and(|(top, bottom)| y >= top && y < bottom) || end.is_some_and(|e| e <= y)
}

/// Whether `y` (in `list`'s coordinates) is the sidebar's empty space: the
/// vault root's drop area and menu (NOTE-06, NAV-02). That is the space
/// below the list's last row and, with tags shown, the strip above the Tags
/// heading (at least a row tall, `style.css`), so the root stays in reach
/// however many tags there are. The gaps between the rows and beside
/// them are not, so a drag crossing them doesn't light the root up for a
/// moment. A list longer than the sidebar has no space below it on show.
fn below_rows(
    list: &gtk::ListView,
    model: &gtk::TreeListModel,
    bound: &RefCell<HashMap<usize, Bound>>,
    tags: &Tags,
    y: f64,
) -> bool {
    // The Tags section is below the tree: the empty space is below its last
    // row (a tag row is no folder's), and above its heading.
    let shown = tags.store.n_items();
    if shown > 0 {
        let first = model.n_items();
        let last = first + shown - 1;
        // A bound item's child and its list row, if mapped (§6.1 G22: a
        // mapped child's row is in the list).
        let at = |pos: u32| tags.shown_at(pos);
        let strip = at(first).and_then(|(label, row)| {
            let top = row.compute_bounds(list)?.y();
            let text = label.compute_bounds(list)?.y();
            Some((f64::from(top), f64::from(text)))
        });
        let end = at(last)
            .and_then(|(_, row)| row.compute_bounds(list))
            .map(|b| f64::from(b.y() + b.height()));
        return in_root_area(y, strip, end);
    }
    let n = model.n_items();
    if n == 0 {
        return true;
    }
    let last = bound.borrow().values().find_map(|b| {
        let ex = b.widget.upgrade()?;
        (ex.list_row()?.position() == n - 1).then_some(ex)
    });
    let Some(ex) = last else { return false };
    // The list's own row (the expander's parent), with its padding.
    let row: gtk::Widget = ex.parent().unwrap_or_else(|| ex.upcast());
    row.compute_bounds(list)
        .is_some_and(|b| f64::from(b.y() + b.height()) <= y)
}

/// What a bound list item holds on to until it is unbound.
struct Bound {
    widget: glib::WeakRef<gtk::TreeExpander>,
    name: glib::Binding,
    /// The list item's accessible label, following the name.
    spoken: glib::Binding,
    row: glib::WeakRef<gtk::TreeListRow>,
    handler: glib::SignalHandlerId,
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
    bound: Rc<RefCell<HashMap<usize, Bound>>>,
    /// The popover over a row (rename, New Folder), while one is up.
    anchored: Rc<RefCell<Option<Anchored>>>,
    /// Set by `clear_selection`: the tree keeps no selection (whatever the
    /// window shows) until the user picks a row.
    cleared: Rc<std::cell::Cell<bool>>,
    /// The Tags section under the tree.
    tags: Tags,
}

/// A popover over the row showing `item`.
struct Anchored {
    item: SidebarItem,
    popover: gtk::Popover,
}

/// Close the popover over a row and forget it. A popover whose parent was
/// hidden under it never says "closed" by itself, so it is told to
/// (`folder_popover::build` runs its close handling once, whichever comes
/// first).
fn dismiss(anchored: &RefCell<Option<Anchored>>) {
    let Some(a) = anchored.take() else { return };
    a.popover.popdown();
    // Now, not later: the row's widget may be disposed any moment.
    if a.popover.parent().is_some() {
        a.popover.unparent();
    }
    a.popover.emit_by_name::<()>("closed", &[]);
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

/// Pop `menu` up over `parent`, pointing at `at` (a rectangle in `parent`'s
/// coordinates) or, with none, at the whole widget. `item` is the row it
/// belongs to, so the menu goes if the row's widget is recycled or removed
/// (the same rule as the rename popover, `Anchored`).
fn show_context_menu(
    parent: &gtk::Widget,
    at: Option<gtk::gdk::Rectangle>,
    menu: gio::Menu,
    item: Option<&SidebarItem>,
    anchored: &Rc<RefCell<Option<Anchored>>>,
) {
    // One popover at a time.
    dismiss(anchored);
    // The row keeps its claim on the popover until the menu has closed, so a
    // row that goes in between (Move to Trash removes it) still dismisses it
    // (`Anchored`, `dismiss`).
    let claim = anchored.clone();
    let popover = popup_menu(parent, at, &menu, move |p| {
        let ours = claim
            .borrow()
            .as_ref()
            .is_some_and(|a| a.popover == *p.upcast_ref::<gtk::Popover>());
        if ours {
            claim.take();
        }
    });
    if let Some(item) = item {
        *anchored.borrow_mut() = Some(Anchored {
            item: item.clone(),
            popover: popover.upcast(),
        });
    }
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
        let anchored: Rc<RefCell<Option<Anchored>>> = Rc::default();
        let marks = DropMark {
            store: store.clone(),
            bound: bound.clone(),
            row: Rc::default(),
        };
        let (for_store, for_marks) = (store.clone(), marks.clone());
        let factory = gtk::SignalListItemFactory::new();
        let on = on_event.clone();
        // A tree row's widget. Every list item starts as one; one that shows
        // a tag gets a tag row instead (bind), and one rebound to the tree
        // gets an expander again.
        let make_expander = Rc::new(move |li: &gtk::ListItem| {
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
            click.set_button(0);
            let for_drag = on.clone();
            let (weak, on) = (ex.downgrade(), on.clone());
            click.connect_pressed(move |g, _, _, _| {
                let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
                // A plain click is the release's; a modifier click or a
                // middle click is ours: the list would range-select (Shift)
                // or toggle the selection (Ctrl) otherwise.
                let kind = open_kind(g.current_button(), mods);
                let other_modifier =
                    g.current_button() == gtk::gdk::BUTTON_PRIMARY && !mods.is_empty();
                if kind != Some(OpenKind::NewWindow) && !other_modifier {
                    return;
                }
                g.set_state(gtk::EventSequenceState::Claimed);
                // A new-window click on a note opens it there (WIN-01).
                if kind == Some(OpenKind::NewWindow)
                    && let Some(item) = weak
                        .upgrade()
                        .and_then(|ex| ex.list_row())
                        .as_ref()
                        .and_then(row_item)
                        .filter(|i| !i.is_folder())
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
                if n_press != 1
                    || g.current_button() != gtk::gdk::BUTTON_PRIMARY
                    || !(mods.is_empty() || mods == ModifierType::SHIFT_MASK)
                {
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
            add_drag_and_drop(&ex, for_drag, for_store.clone(), for_marks.clone());
            li.set_child(Some(&ex));
        });
        let make = make_expander.clone();
        factory.connect_setup(move |_, li| {
            make(li.downcast_ref::<gtk::ListItem>().expect("list item"));
        });
        let (bound_b, record_b, tags_b) = (bound.clone(), record.clone(), tags.clone());
        factory.connect_bind(move |_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().expect("list item");
            if tags_b.bind(li) {
                return;
            }
            let Some(row) = li.item().and_downcast::<gtk::TreeListRow>() else {
                return;
            };
            let Some(item) = row_item(&row) else { return };
            if li.child().and_downcast::<gtk::TreeExpander>().is_none() {
                make_expander(li);
            }
            // The row's name is its label's (ED-23): the list item, not the
            // label inside it, is what takes the focus and is read out. It
            // also replaces a tag row's label (bind_tag).
            li.set_selectable(true);
            li.set_focusable(true);
            tags_b.mark_heading_row(li);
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
            let spoken = item
                .bind_property("name", li, "accessible-label")
                .sync_create()
                .build();
            li.set_accessible_description(&if item.is_folder() {
                gettext("Folder")
            } else {
                String::new()
            });
            let record = record_b.clone();
            let handler = row.connect_expanded_notify(move |r| record(r));
            bound_b.borrow_mut().insert(
                li.as_ptr() as usize,
                Bound {
                    widget: ex.downgrade(),
                    name,
                    spoken,
                    row: row.downgrade(),
                    handler,
                },
            );
        });
        let (bound_u, anchored_u, tags_u) = (bound.clone(), anchored.clone(), tags.clone());
        factory.connect_unbind(move |_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().expect("list item");
            tags_u.forget(li);
            // The row a popover points at leaves its widget (scrolled away,
            // removed, moved by another window): the popover can't follow it
            // and would be left over another row, or hidden but still
            // parented. It goes (NAV-02).
            let item = li.item().and_downcast::<gtk::TreeListRow>();
            let anchored_here = item
                .as_ref()
                .and_then(row_item)
                .zip(anchored_u.borrow().as_ref().map(|a| a.item.clone()))
                .is_some_and(|(shown, anchor)| shown == anchor);
            if anchored_here {
                dismiss(&anchored_u);
            }
            if let Some(b) = bound_u.borrow_mut().remove(&(li.as_ptr() as usize)) {
                b.name.unbind();
                b.spoken.unbind();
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
        let (list_weak, bound_k, anchored_k) = (list.downgrade(), bound.clone(), anchored.clone());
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
                match item.as_ref().and_then(|i| bound_widget(&bound_k, i)) {
                    Some(w) => {
                        let item = item.expect("a bound row has an item");
                        show_context_menu(&w, None, menu_for(&item), Some(&item), &anchored_k);
                    }
                    // Nothing selected: the vault's own menu (D5), near the
                    // top of the tree.
                    None => show_context_menu(
                        list.upcast_ref(),
                        Some(menu_anchor(12, 12, 1)),
                        context_menu::root_menu(),
                        None,
                        &anchored_k,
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
        let (list_weak, anchored_c) = (list.downgrade(), anchored.clone());
        let (model_c, bound_c, tags_c) = (model.clone(), bound.clone(), tags.clone());
        menu_click.connect_pressed(move |g, _, x, y| {
            let Some(list) = list_weak.upgrade() else {
                return;
            };
            g.set_state(gtk::EventSequenceState::Claimed);
            let Some(ex) = expander_at(&list, x, y) else {
                // A gap between rows is no row's, and not the empty space.
                if !below_rows(&list, &model_c, &bound_c, &tags_c, y) {
                    return;
                }
                show_context_menu(
                    list.upcast_ref(),
                    Some(menu_anchor(x as i32, y as i32, 1)),
                    context_menu::root_menu(),
                    None,
                    &anchored_c,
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
            show_context_menu(
                ex.upcast_ref(),
                at,
                menu_for(&item),
                Some(&item),
                &anchored_c,
            );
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
        let into_at = {
            let (l, m, bound, tags) =
                (list.downgrade(), model.clone(), bound.clone(), tags.clone());
            move |x: f64, y: f64| {
                let l = l.upgrade()?;
                if below_rows(&l, &m, &bound, &tags, y) {
                    return Some(PathBuf::new());
                }
                row_drop_into(&drop_row_at(&l, &bound, x, y)?)
            }
        };
        let over = {
            let (l, st, marks, into_at) = (
                list.downgrade(),
                store.clone(),
                marks.clone(),
                into_at.clone(),
            );
            move |_: &gtk::DropTarget, x: f64, y: f64| {
                let into = into_at(x, y).filter(|into| {
                    dragged().is_some_and(|f| is_live(&st, &f) && can_drop(&f.rel(), into))
                });
                if let Some(l) = l.upgrade() {
                    marks.show(l.upcast_ref(), into.as_deref());
                }
                if into.is_some() {
                    gtk::gdk::DragAction::MOVE
                } else {
                    gtk::gdk::DragAction::empty()
                }
            }
        };
        let over = Rc::new(over);
        let o = over.clone();
        root_drop.connect_enter(move |t, x, y| o(t, x, y));
        root_drop.connect_motion(move |t, x, y| over(t, x, y));
        let (l, m) = (list.downgrade(), marks.clone());
        root_drop.connect_leave(move |_| {
            if let Some(l) = l.upgrade() {
                m.show(l.upcast_ref(), None);
            }
        });
        let (l, on, m) = (list.downgrade(), on_event.clone(), marks.clone());
        let st = store.clone();
        root_drop.connect_drop(move |_, value, x, y| {
            if let Some(l) = l.upgrade() {
                m.show(l.upcast_ref(), None);
            }
            let Ok(from) = value.get::<SidebarItem>() else {
                return false;
            };
            let live = is_live(&st, &from);
            let from = from.rel();
            let Some(into) = into_at(x, y).filter(|into| live && can_drop(&from, into)) else {
                return false;
            };
            on(SidebarEvent::MoveInto { from, into });
            true
        });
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
            bound,
            anchored,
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
        let gone = self.anchored.borrow().as_ref().is_some_and(|a| {
            a.popover.parent().is_none() || find_row_of(&self.model, &a.item).is_none()
        });
        if gone {
            dismiss(&self.anchored);
        }
    }

    /// The folder row showing `rel`, if the vault has such a folder.
    pub fn folder_item(&self, rel: &Path) -> Option<SidebarItem> {
        self.store.item(rel).filter(SidebarItem::is_folder)
    }

    /// The widget of the row showing `item`, while it is bound.
    fn row_widget(&self, item: &SidebarItem) -> Option<gtk::Widget> {
        self.bound.borrow().values().find_map(|b| {
            let ex = b.widget.upgrade()?;
            let shown = ex.list_row().and_then(|r| row_item(&r));
            (shown.as_ref() == Some(item)).then(|| ex.upcast())
        })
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
        dismiss(&self.anchored);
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
                *this.anchored.borrow_mut() = Some(Anchored {
                    item: item.clone(),
                    popover: popover.clone(),
                });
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
        self.anchored.take();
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

    #[test]
    fn the_vault_root_is_the_strip_above_the_tags_and_the_space_below() {
        let strip = Some((100.0, 140.0));
        assert!(in_root_area(100.0, strip, Some(400.0)));
        assert!(in_root_area(139.0, strip, Some(400.0)));
        // The heading's text, the tag rows: not the root.
        assert!(!in_root_area(140.0, strip, Some(400.0)));
        assert!(!in_root_area(300.0, strip, Some(400.0)));
        assert!(in_root_area(400.0, strip, Some(400.0)));
        // Tags filling the sidebar: the strip is still there.
        assert!(in_root_area(120.0, strip, None));
        assert!(!in_root_area(500.0, strip, None));
        assert!(!in_root_area(120.0, None, None));
    }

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
