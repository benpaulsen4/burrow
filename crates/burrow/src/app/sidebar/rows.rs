//! The tree's rows (NAV-01): the list's item factory, which makes, binds
//! and unbinds each row's widgets, and [`Rows`], the rows bound now by the
//! tree row they show.

use super::dnd::Dnd;
use super::menus::Menus;
use super::tags::Tags;
use super::tree::{SidebarItem, row_item};
use super::{Expansion, Handler, SidebarEvent};
use crate::app::click::{OpenKind, open_kind};
use crate::i18n::gettext;
use relm4::gtk::prelude::*;
use relm4::gtk::{self, glib};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// What a bound row holds on to until it is unbound.
struct Bound {
    widget: glib::WeakRef<gtk::TreeExpander>,
    name: glib::Binding,
    /// The list item's accessible label, following the name.
    spoken: glib::Binding,
    row: glib::WeakRef<gtk::TreeListRow>,
    handler: glib::SignalHandlerId,
}

impl Bound {
    /// Stop following the row.
    fn release(self) {
        self.name.unbind();
        self.spoken.unbind();
        if let Some(row) = self.row.upgrade() {
            row.disconnect(self.handler);
        }
    }
}

/// The tree's bound rows, by the tree row each shows, to find a row's
/// widget.
#[derive(Clone, Default)]
pub(super) struct Rows(Rc<RefCell<HashMap<SidebarItem, Bound>>>);

impl Rows {
    /// The widget of the bound row showing `item`.
    pub(super) fn widget(&self, item: &SidebarItem) -> Option<gtk::Widget> {
        let ex = self.0.borrow().get(item)?.widget.upgrade()?;
        let shown = ex.list_row().and_then(|r| row_item(&r));
        (shown.as_ref() == Some(item)).then(|| ex.upcast())
    }

    /// The bound rows' expanders.
    pub(super) fn expanders(&self) -> Vec<gtk::TreeExpander> {
        self.0
            .borrow()
            .values()
            .filter_map(|b| b.widget.upgrade())
            .collect()
    }

    /// The bound row at the list position `pos`.
    pub(super) fn at(&self, pos: u32) -> Option<gtk::TreeExpander> {
        self.expanders()
            .into_iter()
            .find(|ex| ex.list_row().is_some_and(|r| r.position() == pos))
    }

    fn insert(&self, item: SidebarItem, bound: Bound) {
        // A row shows in one list item at a time; one left behind by a
        // rebind lets go of its row here.
        if let Some(old) = self.0.borrow_mut().insert(item, bound) {
            old.release();
        }
    }

    /// The row of `ex` is unbound.
    fn remove(&self, ex: &gtk::TreeExpander) {
        let item = self
            .0
            .borrow()
            .iter()
            .find(|(_, b)| b.widget.upgrade().as_ref() == Some(ex))
            .map(|(item, _)| item.clone());
        if let Some(b) = item.and_then(|i| self.0.borrow_mut().remove(&i)) {
            b.release();
        }
    }
}

/// The list's item factory: a tree row's expander, or a Tags section row
/// (`Tags::bind`).
pub(super) struct RowFactory {
    pub(super) rows: Rows,
    pub(super) tags: Tags,
    pub(super) menus: Menus,
    pub(super) expansion: Expansion,
    pub(super) dnd: Dnd,
    pub(super) on: Handler,
}

impl RowFactory {
    pub(super) fn build(self) -> gtk::SignalListItemFactory {
        let this = Rc::new(self);
        let factory = gtk::SignalListItemFactory::new();
        let t = this.clone();
        factory.connect_setup(move |_, li| t.make_expander(list_item(li)));
        let t = this.clone();
        factory.connect_bind(move |_, li| t.bind(list_item(li)));
        factory.connect_unbind(move |_, li| this.unbind(list_item(li)));
        factory
    }

    /// A tree row's widget. Every list item starts as one; one that shows a
    /// tag gets a tag row instead (bind), and one rebound to the tree gets
    /// an expander again.
    fn make_expander(&self, li: &gtk::ListItem) {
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
        // The list item isn't activatable: the row's own gesture activates
        // it (`row_click`).
        li.set_activatable(false);
        ex.add_controller(row_click(&ex, self.on.clone()));
        self.dnd.attach_row(&ex);
        li.set_child(Some(&ex));
    }

    fn bind(&self, li: &gtk::ListItem) {
        if self.tags.bind(li) {
            return;
        }
        let Some(row) = li.item().and_downcast::<gtk::TreeListRow>() else {
            return;
        };
        let Some(item) = row_item(&row) else { return };
        match li.child().and_downcast::<gtk::TreeExpander>() {
            // Whatever it showed before is let go of, if unbind didn't.
            Some(ex) => self.rows.remove(&ex),
            None => self.make_expander(li),
        }
        // The row's name is its label's (ED-23): the list item, not the
        // label inside it, is what takes the focus and is read out. It
        // also replaces a tag row's label (`tags::bind_tag`).
        li.set_selectable(true);
        li.set_focusable(true);
        self.tags.mark_heading_row(li);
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
        let expansion = self.expansion.clone();
        let handler = row.connect_expanded_notify(move |r| expansion.record(r));
        self.rows.insert(
            item,
            Bound {
                widget: ex.downgrade(),
                name,
                spoken,
                row: row.downgrade(),
                handler,
            },
        );
    }

    fn unbind(&self, li: &gtk::ListItem) {
        self.tags.forget(li);
        // The row a popover points at leaves its widget (scrolled away,
        // removed, moved by another window): the popover can't follow it
        // and would be left over another row, or hidden but still
        // parented. It goes (NAV-02).
        let shown = li
            .item()
            .and_downcast::<gtk::TreeListRow>()
            .as_ref()
            .and_then(row_item);
        if let Some(shown) = shown {
            self.menus.row_left(&shown);
        }
        if let Some(ex) = li.child().and_downcast::<gtk::TreeExpander>() {
            self.rows.remove(&ex);
            ex.set_list_row(None);
        }
    }
}

fn list_item(o: &glib::Object) -> &gtk::ListItem {
    o.downcast_ref::<gtk::ListItem>().expect("list item")
}

/// Clicks (NAV-01). The row's own gesture activates it: a note opens, a
/// folder toggles. The list's `single-click-activate` would do this too, but
/// it also selects whatever row the pointer hovers, so the highlight left
/// the open note. The list item isn't activatable, so the list's own
/// double-click (and Enter, handled by the key controller) can't activate
/// it a second time; the expander's arrow keeps its own gesture, so two
/// quick clicks on it open and close the folder.
fn row_click(ex: &gtk::TreeExpander, on: Handler) -> gtk::GestureClick {
    let click = gtk::GestureClick::new();
    click.set_button(0);
    let weak = ex.downgrade();
    click.connect_pressed(move |g, _, _, _| {
        let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
        // A plain click is the release's; a modifier click or a middle
        // click is ours: the list would range-select (Shift) or toggle the
        // selection (Ctrl) otherwise.
        let kind = open_kind(g.current_button(), mods);
        let other_modifier = g.current_button() == gtk::gdk::BUTTON_PRIMARY && !mods.is_empty();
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
        // Shift+click is a plain click; the second click of a double click
        // does nothing more.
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
    click
}

/// The row's expander at `x`, `y` (in `list`'s coordinates), the row's own
/// padding around it included.
pub(super) fn expander_at(list: &gtk::ListView, x: f64, y: f64) -> Option<gtk::TreeExpander> {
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
pub(super) fn below_rows(
    list: &gtk::ListView,
    model: &gtk::TreeListModel,
    rows: &Rows,
    tags: &Tags,
    y: f64,
) -> bool {
    // The Tags section is below the tree: the empty space is below its last
    // row (a tag row is no folder's), and above its heading.
    let shown = tags.store.n_items();
    if shown > 0 {
        let first = model.n_items();
        let last = first + shown - 1;
        let strip = tags.shown_at(first).and_then(|(label, row)| {
            let top = row.compute_bounds(list)?.y();
            let text = label.compute_bounds(list)?.y();
            Some((f64::from(top), f64::from(text)))
        });
        let end = tags
            .shown_at(last)
            .and_then(|(_, row)| row.compute_bounds(list))
            .map(|b| f64::from(b.y() + b.height()));
        return in_root_area(y, strip, end);
    }
    let n = model.n_items();
    if n == 0 {
        return true;
    }
    let Some(ex) = rows.at(n - 1) else {
        return false;
    };
    // The list's own row (the expander's parent), with its padding.
    let row: gtk::Widget = ex.parent().unwrap_or_else(|| ex.upcast());
    row.compute_bounds(list)
        .is_some_and(|b| f64::from(b.y() + b.height()) <= y)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
