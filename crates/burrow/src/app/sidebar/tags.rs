//! The Tags section (NAV-01, A1): the same list's second section, a "Tags"
//! heading item and one item per tag (`tag_view::TagEntry`), after the
//! tree's rows (see the module comment of `sidebar`).

use crate::app::tag_view::{self, TagEntry};
use crate::i18n::gettext;
use relm4::gtk::prelude::*;
use relm4::gtk::{self, gio, glib};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The CSS class on the list's row widget that holds the Tags heading: it
/// takes no hover or press tint (`style.css`).
const HEADING_ROW: &str = "tags-heading-row";

/// The Tags section: its items, after the tree's in the list, and the list
/// items showing them while they are bound.
#[derive(Clone)]
pub(super) struct Tags {
    /// `glib::BoxedAnyObject`s holding `Option<TagEntry>`s: the heading
    /// (`None`) first, then the tags; empty when there are no tags.
    pub(super) store: gio::ListStore,
    /// The list item showing each bound section item, by the item.
    bound: Rc<RefCell<HashMap<glib::Object, glib::WeakRef<gtk::ListItem>>>>,
    /// The list items whose row widget has the heading's mark.
    marked: Rc<RefCell<Vec<glib::WeakRef<gtk::ListItem>>>>,
}

/// The section's items for `entries`: the heading, then a tag each; none
/// for no tags (no heading either).
fn section(entries: Vec<TagEntry>) -> Vec<Option<TagEntry>> {
    let mut want: Vec<Option<TagEntry>> = Vec::with_capacity(entries.len() + 1);
    if !entries.is_empty() {
        want.push(None);
        want.extend(entries.into_iter().map(Some));
    }
    want
}

impl Tags {
    pub(super) fn new() -> Tags {
        Tags {
            store: gio::ListStore::new::<glib::BoxedAnyObject>(),
            bound: Rc::default(),
            marked: Rc::default(),
        }
    }

    /// Show `entries` (`Index::tags()`), in this order. False, and nothing
    /// touched, if they are what the section shows already.
    pub(super) fn set(&self, entries: Vec<TagEntry>) -> bool {
        let store = &self.store;
        let want = section(entries);
        let same = store.n_items() as usize == want.len()
            && want
                .iter()
                .enumerate()
                .all(|(i, e)| store.item(i as u32).as_ref().and_then(tag_item).as_ref() == Some(e));
        if same {
            return false;
        }
        let items: Vec<glib::BoxedAnyObject> =
            want.into_iter().map(glib::BoxedAnyObject::new).collect();
        store.splice(0, store.n_items(), &items);
        true
    }

    /// Bind `li` if it holds a section item (the row factory's bind): true
    /// if it did. A list item rebound to the tree is forgotten here.
    pub(super) fn bind(&self, li: &gtk::ListItem) -> bool {
        let item = li.item();
        let Some((item, tag)) = item.and_then(|i| tag_item(&i).map(|t| (i, t))) else {
            self.forget(li);
            return false;
        };
        match tag {
            Some(entry) => bind_tag(li, &entry),
            None => bind_heading(li),
        }
        self.mark_heading_row(li);
        self.bound.borrow_mut().insert(item, li.downgrade());
        true
    }

    /// `li` is unbound (or rebound to the tree): it shows no section item.
    pub(super) fn forget(&self, li: &gtk::ListItem) {
        self.bound
            .borrow_mut()
            .retain(|_, w| w.upgrade().is_some_and(|b| &b != li));
    }

    /// The child of the bound list item at `pos` and its list row, if it is
    /// mapped (§6.1 G22: a mapped child's row is in the list).
    pub(super) fn shown_at(&self, pos: u32) -> Option<(gtk::Widget, gtk::Widget)> {
        self.bound.borrow().values().find_map(|li| {
            let li = li.upgrade().filter(|li| li.position() == pos)?;
            let child = li.child().filter(|c| c.is_mapped())?;
            let row = child.parent()?;
            Some((child, row))
        })
    }

    /// Mark (or unmark) the list row widget holding `li`'s child as the Tags
    /// heading's, if that changed (`marked` holds the list items whose row
    /// has the mark). The row is touched from an idle, never inside `bind`
    /// (§6.1 G22); by then the item may hold something else, so what it
    /// holds then decides.
    pub(super) fn mark_heading_row(&self, li: &gtk::ListItem) {
        let heading = li.item().as_ref().and_then(tag_item) == Some(None);
        let has = self
            .marked
            .borrow()
            .iter()
            .any(|w| w.upgrade().is_some_and(|m| &m == li));
        if has == heading {
            return;
        }
        let (weak, marked) = (li.downgrade(), self.marked.clone());
        glib::idle_add_local_once(move || {
            // List items that went are forgotten.
            marked.borrow_mut().retain(|w| w.upgrade().is_some());
            let Some(li) = weak.upgrade() else { return };
            let heading = li.item().as_ref().and_then(tag_item) == Some(None);
            // A mapped child's row is in the list, so `parent()` can't sink it
            // (G22), whatever ran first. An unmapped one is marked when it is
            // bound again.
            let Some(row) = li
                .child()
                .filter(|c| c.is_mapped())
                .and_then(|c| c.parent())
            else {
                return;
            };
            let mut marked = marked.borrow_mut();
            marked.retain(|w| w.upgrade().is_some_and(|m| m != li));
            if heading {
                row.add_css_class(HEADING_ROW);
                marked.push(li.downgrade());
            } else {
                row.remove_css_class(HEADING_ROW);
            }
        });
    }
}

/// What a Tags section item is: `Some(None)` for its heading,
/// `Some(Some(tag))` for a tag's row; `None` for a tree row.
pub(super) fn tag_item(item: &glib::Object) -> Option<Option<TagEntry>> {
    let obj = item.downcast_ref::<glib::BoxedAnyObject>()?;
    let entry = obj.try_borrow::<Option<TagEntry>>().ok()?.clone();
    Some(entry)
}

/// The tag a list item holds, if it is a tag's row.
pub(super) fn tag_entry(item: &glib::Object) -> Option<TagEntry> {
    tag_item(item).flatten()
}

/// Show `entry` in `li`: a tag row (A1), made in place of the tree's
/// expander if the item had one. It opens on a click, through the list's
/// "activate" (`Sidebar::new`), as a tree row does.
fn bind_tag(li: &gtk::ListItem, entry: &TagEntry) {
    let row = match li.child().and_downcast::<gtk::Box>() {
        Some(row) => row,
        None => {
            let row = tag_view::tag_row();
            let click = gtk::GestureClick::new();
            click.set_button(gtk::gdk::BUTTON_PRIMARY);
            let weak = li.downgrade();
            click.connect_released(move |g, n_press, _, _| {
                let (Some(li), Some(w)) = (weak.upgrade(), g.widget()) else {
                    return;
                };
                if n_press == 1 {
                    w.activate_action("list.activate-item", Some(&li.position().to_variant()))
                        .ok();
                }
            });
            row.add_controller(click);
            li.set_child(Some(&row));
            row
        }
    };
    tag_view::bind_tag_row(&row, entry);
    li.set_accessible_label(&tag_view::spoken(entry));
    // A tree row's "Folder" doesn't stay on a tag row.
    li.set_accessible_description("");
    li.set_selectable(true);
    li.set_focusable(true);
}

/// Show the Tags heading in `li` (A1): a dim caption, which isn't a row
/// to select, focus or click.
fn bind_heading(li: &gtk::ListItem) {
    if li.child().and_downcast::<gtk::Label>().is_none() {
        li.set_child(Some(&tag_view::tags_heading()));
    }
    // Named as it reads, like every row (ED-23).
    li.set_accessible_label(&gettext("Tags"));
    li.set_accessible_description("");
    li.set_selectable(false);
    li.set_focusable(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(n: &str, count: usize) -> TagEntry {
        TagEntry {
            name: n.into(),
            count,
        }
    }

    #[test]
    fn the_section_is_a_heading_then_the_tags_or_nothing() {
        assert_eq!(
            section(vec![entry("a", 1), entry("b", 2)]),
            [None, Some(entry("a", 1)), Some(entry("b", 2))]
        );
        assert!(section(Vec::new()).is_empty());
    }
}
