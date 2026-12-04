//! The folder name popover (NAV-02, NAV-03): Rename… on a folder row and New
//! Folder, a popover on the tree row with a name entry and a button, errors
//! inline (Ben, 2026-11-15). The same character rules as a note's title
//! (NOTE-04) and the same case-insensitive "taken" check.

use crate::i18n::{gettext, gettext_f};
use burrow_core::title::{self, RenameError, TitleError};
use relm4::gtk::prelude::*;
use relm4::{gtk, view};
use std::rc::Rc;

/// What a typed name comes to.
#[derive(Debug, PartialEq, Eq)]
pub enum NameCheck {
    /// Nothing typed yet: no error, no way to commit.
    Empty,
    Ok,
    /// Why it can't be used, for the line under the entry.
    Error(String),
}

/// Check `name` (as typed; surrounding space doesn't count) against the
/// other entries in the folder, `siblings` (every file and folder name, in
/// any case; never the folder's own name when renaming).
pub fn check_name(name: &str, siblings: &[String]) -> NameCheck {
    let name = name.trim();
    if name.is_empty() {
        return NameCheck::Empty;
    }
    match title::check_rename(name, siblings) {
        Ok(()) => NameCheck::Ok,
        Err(RenameError::Taken) => NameCheck::Error(gettext("This name is already taken")),
        Err(RenameError::Invalid(e)) => NameCheck::Error(invalid_text(&e)),
    }
}

fn invalid_text(e: &TitleError) -> String {
    match e {
        TitleError::Empty => String::new(),
        TitleError::InvalidChar(c) => {
            let shown = if c.is_control() {
                gettext("line break")
            } else {
                c.to_string()
            };
            gettext_f(
                "“{char}” can’t be used in a folder name",
                &[("char", &shown)],
            )
        }
        TitleError::LeadingDot => gettext("A folder name can’t start with a dot"),
        TitleError::TrailingDotOrSpace => gettext("A folder name can’t end with a dot"),
        TitleError::TooLong => gettext("This name is too long"),
    }
}

/// The commit callback: `Err` carries the text for under the entry.
pub type Commit = dyn Fn(&str) -> Result<(), String>;

/// What the popover needs.
pub struct Init {
    /// The entry's start text: the folder's name, or empty for a new folder.
    pub text: String,
    /// "Rename" or "Create".
    pub button: String,
    /// The folder's other entries' names, for the taken check.
    pub siblings: Vec<String>,
    /// Called with the trimmed name when the button or Enter commits it. `Ok`
    /// closes the popover; `Err` shows the text under the entry and stays.
    pub commit: Box<Commit>,
    /// Called once the popover is closed, whatever closed it.
    pub closed: Box<dyn Fn()>,
}

/// The popover, not yet parented (`Sidebar::popup_over` does that).
pub fn build(init: Init) -> gtk::Popover {
    view! {
        popover = gtk::Popover {
            add_css_class: "folder-name",
            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_spacing: 6,

                gtk::Box {
                    set_spacing: 6,

                    #[name = "entry"]
                    gtk::Entry {
                        set_width_chars: 22,
                        set_text: &init.text,
                        set_activates_default: false,
                    },
                    #[name = "button"]
                    gtk::Button {
                        set_label: &init.button,
                        add_css_class: "suggested-action",
                        set_sensitive: false,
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
    entry.update_property(&[gtk::accessible::Property::Label(&gettext("Folder Name"))]);
    entry.update_relation(&[gtk::accessible::Relation::ErrorMessage(&[
        error.upcast_ref()
    ])]);

    let siblings = Rc::new(init.siblings);
    let commit = Rc::new(init.commit);
    // Show what `check_name` says about the entry now; true if it can commit.
    let refresh = {
        let (entry, button, error) = (entry.clone(), button.clone(), error.clone());
        move || {
            let (ok, msg) = match check_name(&entry.text(), &siblings) {
                NameCheck::Empty => (false, None),
                NameCheck::Ok => (true, None),
                NameCheck::Error(m) => (false, Some(m)),
            };
            button.set_sensitive(ok);
            show_error(&entry, &error, msg.as_deref());
            ok
        }
    };
    let refresh = Rc::new(refresh);
    // The start text is judged too (a rename starts on the old name).
    refresh();
    let r = refresh.clone();
    entry.connect_changed(move |_| {
        r();
    });
    let go = {
        let (popover, entry, error) = (popover.downgrade(), entry.clone(), error.clone());
        let refresh = refresh.clone();
        move || {
            if !refresh() {
                return;
            }
            let Some(popover) = popover.upgrade() else {
                return;
            };
            match commit(entry.text().trim()) {
                Ok(()) => popover.popdown(),
                Err(msg) => show_error(&entry, &error, Some(&msg)),
            }
        }
    };
    let go = Rc::new(go);
    let g = go.clone();
    button.connect_clicked(move |_| g());
    entry.connect_activate(move |_| go());
    let closed = init.closed;
    let done = std::cell::Cell::new(false);
    popover.connect_closed(move |p| {
        // Once, however it closed (`Sidebar` also closes it by hand).
        if done.replace(true) {
            return;
        }
        // Unparenting inside "closed" can upset GTK's own teardown, so a
        // moment later; at high priority, so before the list lays out again
        // (a row's widget must not be disposed with the popover still on it).
        let p = p.clone();
        relm4::gtk::glib::idle_add_local_full(relm4::gtk::glib::Priority::HIGH, move || {
            if p.parent().is_some() {
                p.unparent();
            }
            relm4::gtk::glib::ControlFlow::Break
        });
        closed();
    });
    // The entry takes focus as the popover opens.
    let e = entry.clone();
    popover.connect_map(move |_| {
        e.grab_focus();
    });
    popover
}

fn show_error(entry: &gtk::Entry, label: &gtk::Label, msg: Option<&str>) {
    label.set_label(msg.unwrap_or(""));
    label.set_visible(msg.is_some());
    let state = if msg.is_some() {
        entry.add_css_class("error");
        gtk::AccessibleInvalidState::True
    } else {
        entry.remove_css_class("error");
        gtk::AccessibleInvalidState::False
    };
    entry.update_state(&[gtk::accessible::State::Invalid(state)]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn names_are_checked_like_note_titles_and_case_insensitively() {
        let others = names(&["Journal", "Homelab", "todo.md"]);
        assert_eq!(check_name("", &others), NameCheck::Empty);
        assert_eq!(check_name("   ", &others), NameCheck::Empty);
        assert_eq!(check_name("Ideas", &others), NameCheck::Ok);
        assert_eq!(check_name("  Ideas  ", &others), NameCheck::Ok);
        for taken in ["journal", "HOMELAB", " Journal ", "Todo.md"] {
            assert!(
                matches!(check_name(taken, &others), NameCheck::Error(_)),
                "{taken}"
            );
        }
        // A folder may share a note's stem: only whole names clash.
        assert_eq!(check_name("todo", &others), NameCheck::Ok);
    }

    #[test]
    fn forbidden_names_say_why() {
        let none = names(&[]);
        for bad in [
            "a/b",
            "a:b",
            "a\nb",
            ".hidden",
            "dot.",
            "x".repeat(300).as_str(),
        ] {
            assert!(
                matches!(check_name(bad, &none), NameCheck::Error(m) if !m.is_empty()),
                "{bad}"
            );
        }
        assert_eq!(
            check_name("a/b", &none),
            NameCheck::Error("“/” can’t be used in a folder name".into())
        );
        assert_eq!(
            check_name(".x", &none),
            NameCheck::Error("A folder name can’t start with a dot".into())
        );
    }
}
