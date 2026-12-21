//! The popovers over the tree's rows (NAV-02): its context menus (D1, D2,
//! D5) and the folder name popovers (`Sidebar::popup_over`), one at a time.

use super::rows::{Rows, below_rows, expander_at};
use super::tags::Tags;
use super::tree::{SidebarItem, find_row_of, row_item};
use crate::app::context_menu::{self, menu_anchor, popup_menu};
use relm4::gtk::prelude::*;
use relm4::gtk::{self, gio};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// A popover over the row showing `item`.
struct Anchored {
    item: SidebarItem,
    popover: gtk::Popover,
}

/// The popover over a row, while one is up. A row keeps its claim on it
/// until it has closed, so the popover goes with the row's widget if that
/// is recycled or removed.
#[derive(Clone, Default)]
pub(super) struct Menus(Rc<RefCell<Option<Anchored>>>);

impl Menus {
    /// Close the popover over a row and forget it. A popover whose parent
    /// was hidden under it never says "closed" by itself, so it is told to
    /// (`folder_popover::build` runs its close handling once, whichever
    /// comes first).
    pub(super) fn dismiss(&self) {
        let Some(a) = self.0.take() else { return };
        a.popover.popdown();
        // Now, not later: the row's widget may be disposed any moment.
        if a.popover.parent().is_some() {
            a.popover.unparent();
        }
        a.popover.emit_by_name::<()>("closed", &[]);
    }

    /// The row showing `item` leaves its widget: a popover over it goes.
    pub(super) fn row_left(&self, item: &SidebarItem) {
        let here = self.0.borrow().as_ref().is_some_and(|a| &a.item == item);
        if here {
            self.dismiss();
        }
    }

    /// `popover` is up over the row showing `item`.
    pub(super) fn claim(&self, item: &SidebarItem, popover: &gtk::Popover) {
        *self.0.borrow_mut() = Some(Anchored {
            item: item.clone(),
            popover: popover.clone(),
        });
    }

    /// The popover closed: forget it.
    pub(super) fn forget(&self) {
        self.0.take();
    }

    /// The row a popover points at is gone from `model` (another window
    /// removed or moved it, or its folder is closed), or the popover lost
    /// its parent: close it rather than leave it over another row.
    pub(super) fn check(&self, model: &gtk::TreeListModel) {
        let gone =
            self.0.borrow().as_ref().is_some_and(|a| {
                a.popover.parent().is_none() || find_row_of(model, &a.item).is_none()
            });
        if gone {
            self.dismiss();
        }
    }

    /// Pop `menu` up over `parent`, pointing at `at` (a rectangle in
    /// `parent`'s coordinates) or, with none, at the whole widget. `item` is
    /// the row it belongs to, so the menu goes if the row's widget is
    /// recycled or removed (the same rule as the rename popover).
    pub(super) fn show(
        &self,
        parent: &gtk::Widget,
        at: Option<gtk::gdk::Rectangle>,
        menu: gio::Menu,
        item: Option<&SidebarItem>,
    ) {
        // One popover at a time.
        self.dismiss();
        // The row keeps its claim on the popover until the menu has closed,
        // so a row that goes in between (Move to Trash removes it) still
        // dismisses it.
        let claim = self.clone();
        let popover = popup_menu(parent, at, &menu, move |p| {
            let ours = claim
                .0
                .borrow()
                .as_ref()
                .is_some_and(|a| a.popover == *p.upcast_ref::<gtk::Popover>());
            if ours {
                claim.forget();
            }
        });
        if let Some(item) = item {
            self.claim(item, popover.upcast_ref());
        }
    }
}

/// Which menu a row offers: a note's (D1) or a folder's (D2).
#[derive(Debug, Clone, PartialEq, Eq)]
enum RowMenu {
    Note(PathBuf),
    Folder(PathBuf),
}

impl RowMenu {
    fn of(item: &SidebarItem) -> RowMenu {
        if item.is_folder() {
            RowMenu::Folder(item.rel())
        } else {
            RowMenu::Note(item.rel())
        }
    }

    fn menu(&self) -> gio::Menu {
        match self {
            RowMenu::Note(rel) => context_menu::note_menu(rel),
            RowMenu::Folder(rel) => context_menu::folder_menu(rel),
        }
    }
}

/// Where a right click landed in the list.
enum Spot {
    /// On a row (its padding included).
    Row(SidebarItem),
    /// On the empty space: the vault root's (`below_rows`).
    Empty,
    /// On a gap between rows: no row's, and not the empty space.
    Gap,
}

/// What a context menu is for: a row (D1, D2), or the vault root (D5).
#[derive(Debug, PartialEq)]
enum MenuFor {
    Row(SidebarItem),
    Root,
}

/// What a right click on `spot` offers: a New Folder row offers nothing,
/// nor does a gap.
fn clicked(spot: Spot) -> Option<MenuFor> {
    match spot {
        Spot::Row(item) if item.is_placeholder() => None,
        Spot::Row(item) => Some(MenuFor::Row(item)),
        Spot::Empty => Some(MenuFor::Root),
        Spot::Gap => None,
    }
}

/// What the Menu key (or Shift+F10) offers with `selected` the selected
/// row, `bound` whether its widget is on show: its menu, else (nothing
/// selected, a New Folder row, a row scrolled away) the vault's own.
fn keyed(selected: Option<SidebarItem>, bound: impl Fn(&SidebarItem) -> bool) -> MenuFor {
    match selected.filter(|i| !i.is_placeholder()) {
        Some(item) if bound(&item) => MenuFor::Row(item),
        _ => MenuFor::Root,
    }
}

/// The tree's context menus (NAV-02): by right click, and by the Menu key
/// and Shift+F10 (the key controller asks, `key_menu`).
#[derive(Clone)]
pub(super) struct ContextMenus {
    pub(super) menus: Menus,
    pub(super) model: gtk::TreeListModel,
    pub(super) rows: Rows,
    pub(super) tags: Tags,
}

impl ContextMenus {
    /// The right click gesture for `list`: the context menu of the row under
    /// the pointer (D1, D2), or of the vault root on the empty space (D5).
    /// The row is selected first, as Files does.
    pub(super) fn gesture(self, list: &gtk::ListView) -> gtk::GestureClick {
        let click = gtk::GestureClick::new();
        click.set_button(gtk::gdk::BUTTON_SECONDARY);
        let list = list.downgrade();
        click.connect_pressed(move |g, _, x, y| {
            let Some(list) = list.upgrade() else { return };
            g.set_state(gtk::EventSequenceState::Claimed);
            self.right_click(&list, x, y);
        });
        click
    }

    fn right_click(&self, list: &gtk::ListView, x: f64, y: f64) {
        let ex = expander_at(list, x, y);
        let spot = match &ex {
            Some(ex) => {
                let Some(item) = ex.list_row().as_ref().and_then(row_item) else {
                    return;
                };
                Spot::Row(item)
            }
            None if below_rows(list, &self.model, &self.rows, &self.tags, y) => Spot::Empty,
            None => Spot::Gap,
        };
        match (clicked(spot), ex) {
            (Some(MenuFor::Root), _) => self.menus.show(
                list.upcast_ref(),
                Some(menu_anchor(x as i32, y as i32, 1)),
                context_menu::root_menu(),
                None,
            ),
            (Some(MenuFor::Row(item)), Some(ex)) => {
                let Some(tree_row) = ex.list_row() else {
                    return;
                };
                ex.activate_action(
                    "list.select-item",
                    Some(&(tree_row.position(), false, false).to_variant()),
                )
                .ok();
                list.grab_focus();
                // The menu hangs from the row's bottom edge under the
                // pointer, as the keyboard's does from the whole row (D1,
                // D2): pointing at the pointer's own spot put the arrow
                // inside the row and the menu over its lower half and the
                // rows around it.
                let at = list
                    .compute_point(&ex, &gtk::graphene::Point::new(x as f32, y as f32))
                    .map(|p| menu_anchor(p.x() as i32, 0, ex.height()));
                self.menus
                    .show(ex.upcast_ref(), at, RowMenu::of(&item).menu(), Some(&item));
            }
            _ => {}
        }
    }

    /// The Menu key or Shift+F10 in `list`, with `selected` the selected
    /// row: its menu, from the whole row; else the vault's own (D5), near
    /// the top of the tree.
    pub(super) fn key_menu(&self, list: &gtk::ListView, selected: Option<SidebarItem>) {
        match keyed(selected, |i| self.rows.widget(i).is_some()) {
            MenuFor::Row(item) => {
                let w = self.rows.widget(&item).expect("a bound row");
                self.menus
                    .show(&w, None, RowMenu::of(&item).menu(), Some(&item));
            }
            MenuFor::Root => self.menus.show(
                list.upcast_ref(),
                Some(menu_anchor(12, 12, 1)),
                context_menu::root_menu(),
                None,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tree::tests::sample;
    use super::*;
    use std::path::Path;

    #[test]
    fn a_row_offers_its_kinds_menu() {
        let t = sample();
        let note = t.item(Path::new("Journal/Day 2.md")).unwrap();
        let folder = t.item(Path::new("Journal")).unwrap();
        assert_eq!(RowMenu::of(&note), RowMenu::Note("Journal/Day 2.md".into()));
        assert_eq!(RowMenu::of(&folder), RowMenu::Folder("Journal".into()));
    }

    #[test]
    fn a_right_click_offers_the_rows_menu_or_the_roots() {
        let t = sample();
        let note = t.item(Path::new("Zed.md")).unwrap();
        let ph = t.add_placeholder(Path::new(""), 1).unwrap();
        assert_eq!(clicked(Spot::Row(note.clone())), Some(MenuFor::Row(note)));
        assert_eq!(clicked(Spot::Empty), Some(MenuFor::Root));
        // A New Folder row and a gap between rows offer nothing.
        assert_eq!(clicked(Spot::Row(ph.item.clone())), None);
        assert_eq!(clicked(Spot::Gap), None);
    }

    #[test]
    fn the_menu_key_offers_the_selected_rows_menu_else_the_roots() {
        let t = sample();
        let note = t.item(Path::new("Zed.md")).unwrap();
        let ph = t.add_placeholder(Path::new(""), 1).unwrap();
        let shown = |_: &SidebarItem| true;
        assert_eq!(keyed(Some(note.clone()), shown), MenuFor::Row(note.clone()));
        assert_eq!(keyed(None, shown), MenuFor::Root);
        assert_eq!(keyed(Some(ph.item.clone()), shown), MenuFor::Root);
        // Its row scrolled away: the root's.
        assert_eq!(keyed(Some(note), |_| false), MenuFor::Root);
    }
}
