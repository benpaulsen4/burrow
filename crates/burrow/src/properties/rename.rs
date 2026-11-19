//! Rename Property… (PROP-01): a popover on the row, like the folder name
//! popover (NAV-02), with a name entry, a button and errors inline. The name
//! changes in this note only (§20).

use crate::i18n::gettext;
use relm4::gtk::{self, glib, prelude::*};
use relm4::view;
use std::rc::Rc;

/// What's wrong with a typed name, for the line under the entry.
pub fn key_problem(name: &str, others: &[String]) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        Some(gettext("Enter a name"))
    } else if name.contains(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        Some(gettext("A property name can't have line breaks"))
    } else if name == "<<" {
        Some(gettext("This name can't be used for a property"))
    } else if others.iter().any(|k| k == name) {
        Some(gettext("This name is already taken"))
    } else {
        None
    }
}

/// What the popover needs.
pub struct Init {
    pub key: String,
    /// The note's other keys, for the taken check.
    pub others: Vec<String>,
    /// Called with the trimmed name when the button or Enter confirms it.
    pub commit: Box<dyn Fn(&str)>,
    /// Called once the popover has closed, however it closed.
    pub closed: Box<dyn Fn(&gtk::Popover)>,
}

/// The popover, not yet parented.
pub fn build(init: Init) -> gtk::Popover {
    view! {
        popover = gtk::Popover {
            add_css_class: "property-rename",
            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_spacing: 6,

                gtk::Box {
                    set_spacing: 6,

                    #[name = "entry"]
                    gtk::Entry {
                        set_width_chars: 22,
                        set_text: &init.key,
                    },
                    #[name = "button"]
                    gtk::Button {
                        set_label: &gettext("Rename"),
                        add_css_class: "suggested-action",
                    },
                },
                #[name = "error"]
                gtk::Label {
                    add_css_class: "error",
                    set_xalign: 0.0,
                    set_wrap: true,
                    set_max_width_chars: 28,
                    set_visible: false,
                },
            },
        }
    }
    entry.update_property(&[gtk::accessible::Property::Label(&gettext("Property name"))]);
    entry.update_relation(&[gtk::accessible::Relation::ErrorMessage(&[
        error.upcast_ref()
    ])]);

    let others = init.others;
    // Weak throughout: the entry's own signal handlers hold these closures.
    let (weak_entry, weak_button, weak_error) =
        (entry.downgrade(), button.downgrade(), error.downgrade());
    // Show what's wrong with the entry now; true if it can be confirmed.
    let refresh = Rc::new(move || {
        let (Some(entry), Some(button), Some(error)) = (
            weak_entry.upgrade(),
            weak_button.upgrade(),
            weak_error.upgrade(),
        ) else {
            return false;
        };
        let problem = key_problem(&entry.text(), &others);
        button.set_sensitive(problem.is_none());
        error.set_label(problem.as_deref().unwrap_or(""));
        error.set_visible(problem.is_some());
        let state = if problem.is_some() {
            entry.add_css_class("error");
            gtk::AccessibleInvalidState::True
        } else {
            entry.remove_css_class("error");
            gtk::AccessibleInvalidState::False
        };
        entry.update_state(&[gtk::accessible::State::Invalid(state)]);
        problem.is_none()
    });
    refresh();
    let r = refresh.clone();
    entry.connect_changed(move |_| {
        r();
    });
    let commit = init.commit;
    let go = Rc::new({
        let (popover, entry) = (popover.downgrade(), entry.downgrade());
        move || {
            let Some(entry) = entry.upgrade().filter(|_| refresh()) else {
                return;
            };
            commit(entry.text().trim());
            if let Some(p) = popover.upgrade() {
                p.popdown();
            }
        }
    });
    let g = go.clone();
    button.connect_clicked(move |_| g());
    entry.connect_activate(move |_| go());
    let closed = init.closed;
    popover.connect_closed(move |p| {
        closed(p);
        // Unparenting inside "closed" can upset GTK's own teardown.
        let p = p.clone();
        glib::idle_add_local_full(glib::Priority::HIGH, move || {
            if p.parent().is_some() {
                p.unparent();
            }
            glib::ControlFlow::Break
        });
    });
    // The entry takes focus as the popover opens.
    let e = entry.downgrade();
    popover.connect_map(move |_| {
        if let Some(e) = e.upgrade() {
            e.grab_focus();
        }
    });
    popover
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_must_be_usable_and_free() {
        let others = vec!["status".to_string(), "Due".to_string()];
        assert_eq!(key_problem("owner", &others), None);
        assert_eq!(key_problem("  owner  ", &others), None);
        assert_eq!(key_problem("", &others).as_deref(), Some("Enter a name"));
        assert_eq!(key_problem("   ", &others).as_deref(), Some("Enter a name"));
        assert_eq!(
            key_problem("two\nlines", &others).as_deref(),
            Some("A property name can't have line breaks")
        );
        assert_eq!(
            key_problem("status", &others).as_deref(),
            Some("This name is already taken")
        );
        assert_eq!(
            key_problem("<<", &others).as_deref(),
            Some("This name can't be used for a property")
        );
        // Keys are exact: YAML tells these apart.
        assert_eq!(key_problem("due", &others), None);
    }
}
