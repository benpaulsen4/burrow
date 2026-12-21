//! The popovers over the tree's rows (NAV-02): its context menus (D1, D2,
//! D5) and the folder name popovers (`Sidebar::popup_over`), one at a time.

use super::tree::{SidebarItem, find_row_of};
use crate::app::context_menu::popup_menu;
use relm4::gtk::prelude::*;
use relm4::gtk::{self, gio};
use std::cell::RefCell;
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
