//! Entry helpers shared by the property editors and the folder popover.

use relm4::gtk::{self, prelude::*};

/// An entry's error look and its state for assistive technology: invalid,
/// with `reason` as its description; `None` clears both.
pub(crate) fn set_entry_invalid(entry: &gtk::Entry, reason: Option<&str>) {
    mark_entry_invalid(entry, reason.is_some());
    entry.update_property(&[gtk::accessible::Property::Description(reason.unwrap_or(""))]);
}

/// The same without a description, for an entry whose reason is shown
/// elsewhere on the page.
pub(crate) fn mark_entry_invalid(entry: &gtk::Entry, invalid: bool) {
    let state = if invalid {
        entry.add_css_class("error");
        gtk::AccessibleInvalidState::True
    } else {
        entry.remove_css_class("error");
        gtk::AccessibleInvalidState::False
    };
    entry.update_state(&[gtk::accessible::State::Invalid(state)]);
}
