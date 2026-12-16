//! Rename Property… (PROP-01): a popover on the row, like the folder name
//! popover (NAV-02), with a name entry, a button and errors inline. The name
//! changes in this note only (§20).

use crate::i18n::gettext;
use burrow_core::frontmatter::edit::{self, KeyProblem};
use relm4::gtk::{self, glib, prelude::*};
use relm4::view;
use std::rc::Rc;

/// Whether two keys are the same name as the rows show them: keys show
/// capitalised, so a name that differs only in case is taken (PROP-01,
/// PROP-04).
pub fn same_key(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// What's wrong with a typed name, for the line under the entry. `others`
/// are the note's other keys: a key renamed to itself in another case is
/// fine.
pub fn key_problem(name: &str, others: &[String]) -> Option<String> {
    let name = name.trim();
    match edit::key_problem(name) {
        Some(KeyProblem::Empty) => Some(gettext("Enter a name")),
        Some(KeyProblem::LineBreak) => Some(gettext("A property name can’t have line breaks")),
        Some(KeyProblem::Reserved) => Some(gettext("This name can’t be used for a property")),
        Some(KeyProblem::TooLong) => {
            Some(gettext("A property name can be at most 1,024 characters"))
        }
        None if others.iter().any(|k| same_key(k, name)) => {
            Some(gettext("This name is already taken"))
        }
        None => None,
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
    entry.update_property(&[gtk::accessible::Property::Label(&gettext("Property Name"))]);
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
            Some("A property name can’t have line breaks")
        );
        assert_eq!(
            key_problem("status", &others).as_deref(),
            Some("This name is already taken")
        );
        assert_eq!(
            key_problem("<<", &others).as_deref(),
            Some("This name can’t be used for a property")
        );
        assert_eq!(key_problem(&"k".repeat(1024), &others), None);
        assert_eq!(
            key_problem(&"k".repeat(1025), &others).as_deref(),
            Some("A property name can be at most 1,024 characters")
        );
    }

    #[test]
    fn a_name_that_differs_only_in_case_is_taken() {
        // Rows show keys capitalised, so `due`
        // and `Due` would look the same. Unicode case, not only ASCII.
        let others = vec!["status".to_string(), "Due".to_string(), "Ärger".to_string()];
        for twin in ["due", "DUE", "Status", "ärger", "ÄRGER"] {
            assert_eq!(
                key_problem(twin, &others).as_deref(),
                Some("This name is already taken"),
                "{twin}"
            );
        }
        assert_eq!(key_problem("dues", &others), None);
        // Renaming a key to its own name in another case: `others` doesn't
        // hold the key itself, so it is allowed.
        assert_eq!(key_problem("Call", &["due".to_string()]), None);
    }
}
