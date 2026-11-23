//! Add property (PROP-04, board B1): a popover with a name entry that
//! suggests the vault's property names, the six types with the chosen one
//! checked, and an Add button. Enter in the name is the same as Add.

use super::rename::{key_problem, same_key};
use super::suggest::{MAX_SUGGESTIONS, SuggestList, Take, rank};
use super::types_menu::TypeList;
use crate::i18n::gettext;
use burrow_core::frontmatter::PropType;
use burrow_core::index::PropertyName;
use relm4::gtk::{self, gdk, glib, prelude::*};
use relm4::view;
use std::cell::Cell;
use std::rc::{Rc, Weak};

/// The type the list starts on for `key` (PROP-04): a special key's own, then
/// the type stored for it, then the type its notes give it, else Text. A
/// stored `tags` or `aliases` on another key reads as List, which is what
/// the six choices have for it.
pub fn default_type(key: &str, stored: Option<PropType>, names: &[PropertyName]) -> PropType {
    let one_of_six = |t: PropType| match t {
        PropType::Tags | PropType::Aliases => PropType::List,
        other => other,
    };
    if let Some(special) = PropType::special(key) {
        return one_of_six(special);
    }
    stored
        .or_else(|| names.iter().find(|n| n.key == key).map(|n| n.ty))
        .map_or(PropType::Text, one_of_six)
}

/// The type to store for a new property, if any (§20): never for `tags` and
/// `aliases`, never when the vault already stores it. Otherwise whenever the
/// choice differs from what the key would show without it: the new row's
/// empty value says Text, and the other notes' values say `inferred`. So a
/// Text pick is kept when the notes imply something else, and a Number that
/// only the notes imply is kept too, since an empty value couldn't say it.
pub fn type_to_store(
    key: &str,
    chosen: PropType,
    stored: Option<PropType>,
    inferred: Option<PropType>,
) -> Option<PropType> {
    if PropType::special(key).is_some() || stored == Some(chosen) {
        return None;
    }
    let implied_text = matches!(inferred, None | Some(PropType::Text));
    (stored.is_some() || chosen != PropType::Text || !implied_text).then_some(chosen)
}

/// Where the trimmed name and the chosen type go. An error is the reason
/// they couldn't be used: the popover shows it and stays open.
pub type AddHandler = Box<dyn Fn(&str, PropType) -> Result<(), String>>;

/// What the popover needs.
pub struct Init {
    /// The vault's property names; empty until the index is ready.
    pub names: Vec<PropertyName>,
    /// The note's own keys, which can't be added again.
    pub taken: Vec<String>,
    /// The type stored for a key.
    pub stored: super::TypeOf,
    /// Called with the trimmed name and the chosen type when Add or Enter
    /// confirms them.
    pub add: AddHandler,
}

struct State {
    popover: glib::WeakRef<gtk::Popover>,
    entry: gtk::Entry,
    error: gtk::Label,
    button: gtk::Button,
    types: TypeList,
    suggest: SuggestList,
    candidates: Vec<(String, usize)>,
    init: Init,
    /// The user picked a type: the name no longer changes it.
    chosen: Cell<bool>,
    /// An input method is composing text, so the keys are its (M4's rule).
    preedit: Cell<bool>,
    /// The name is being set by the program (a suggestion taken).
    programmatic: Cell<bool>,
}

/// The popover, not yet parented.
pub fn build(init: Init) -> gtk::Popover {
    let heading = gettext("Type");
    view! {
        popover = gtk::Popover {
            add_css_class: "property-add",
            set_has_arrow: true,
            set_halign: gtk::Align::Start,

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_width_request: 280,

                #[name = "entry"]
                gtk::Entry {
                    set_placeholder_text: Some(&gettext("Property name")),
                    set_activates_default: false,
                },
                #[name = "error"]
                gtk::Label {
                    add_css_class: "error",
                    set_xalign: 0.0,
                    set_wrap: true,
                    set_max_width_chars: 30,
                    set_visible: false,
                },
                gtk::Label {
                    set_label: &heading,
                    set_xalign: 0.0,
                    add_css_class: "type-heading",
                },
                #[name = "types_box"]
                gtk::Box {},
                gtk::Separator {
                    add_css_class: "type-separator",
                },
                gtk::Box {
                    set_halign: gtk::Align::End,

                    #[name = "button"]
                    gtk::Button {
                        set_label: &gettext("Add"),
                        add_css_class: "suggested-action",
                        set_sensitive: false,
                    },
                },
            },
        }
    }
    entry.update_property(&[gtk::accessible::Property::Label(&gettext("Property name"))]);
    entry.update_relation(&[gtk::accessible::Relation::ErrorMessage(&[
        error.upcast_ref()
    ])]);
    let types = TypeList::new(Some(PropType::Text), |_| {});
    types_box.append(types.widget());
    let suggest = SuggestList::new();
    suggest.popover.set_parent(&entry);
    let candidates = init
        .names
        .iter()
        .map(|n| (n.key.clone(), n.notes))
        .collect();
    let st = Rc::new(State {
        popover: popover.downgrade(),
        entry,
        error,
        button,
        types,
        suggest,
        candidates,
        init,
        chosen: Cell::new(false),
        preedit: Cell::new(false),
        programmatic: Cell::new(false),
    });
    // A pick on the list is the user's: the name no longer changes it.
    let weak = Rc::downgrade(&st);
    st.types.set_on_choose(move |_| {
        if let Some(st) = weak.upgrade() {
            st.chosen.set(true);
        }
    });
    // The type list is one Tab stop between the name and Add.
    let weak = Rc::downgrade(&st);
    st.types.connect_tab(move |forward| {
        let Some(st) = weak.upgrade() else {
            return false;
        };
        let target: &gtk::Widget = if forward {
            st.button.upcast_ref()
        } else {
            st.entry.upcast_ref()
        };
        target.grab_focus()
    });
    st.refresh(false);
    connect(&st);
    // The suggestion list is a child of the entry, which can't outlive it.
    let sg = st.suggest.popover.clone();
    popover.connect_closed(move |_| sg.popdown());
    // The entry takes focus as the popover opens.
    let weak = Rc::downgrade(&st);
    popover.connect_map(move |_| {
        if let Some(st) = weak.upgrade() {
            st.entry.grab_focus();
        }
    });
    // The state lives as long as the popover does (the handlers hold it
    // weakly), and the suggestions come off the entry before it goes.
    let keep = st.clone();
    popover.connect_destroy(move |_| {
        if keep.suggest.popover.parent().is_some() {
            keep.suggest.popover.unparent();
        }
    });
    popover
}

impl State {
    /// The name, trimmed.
    fn name(&self) -> String {
        self.entry.text().trim().to_string()
    }

    /// Show what's wrong with the name, if anything, and take the type the
    /// name implies. An empty name is said only when asked for, so the
    /// popover doesn't open with a complaint (`say_empty`).
    fn refresh(&self, say_empty: bool) -> bool {
        let name = self.name();
        let problem =
            key_problem(&name, &self.init.taken).filter(|_| !name.is_empty() || say_empty);
        let ok = !name.is_empty() && problem.is_none();
        self.button.set_sensitive(ok);
        self.show_problem(problem.as_deref());
        let special = PropType::special(&name).is_some();
        // A special key's type can't be changed, so its list is shown, off.
        self.types.widget().set_sensitive(!special);
        if special || !self.chosen.get() {
            let stored = (self.init.stored)(&name);
            let ty = default_type(&name, stored, &self.init.names);
            self.types.set_current(Some(ty));
        }
        ok
    }

    /// The line under the entry, and the entry's error state.
    fn show_problem(&self, problem: Option<&str>) {
        self.error.set_label(problem.unwrap_or(""));
        self.error.set_visible(problem.is_some());
        let state = if problem.is_some() {
            self.entry.add_css_class("error");
            gtk::AccessibleInvalidState::True
        } else {
            self.entry.remove_css_class("error");
            gtk::AccessibleInvalidState::False
        };
        self.entry
            .update_state(&[gtk::accessible::State::Invalid(state)]);
    }

    fn suggestions(&self) {
        // Not the note's own keys, in any case: those are taken.
        let free: Vec<(String, usize)> = (self.candidates.iter())
            .filter(|(name, _)| !self.init.taken.iter().any(|t| same_key(t, name)))
            .cloned()
            .collect();
        let found = rank(&free, &self.entry.text(), false, &[], MAX_SUGGESTIONS);
        self.suggest.show(found);
    }

    /// A suggestion taken fills the name and its type.
    fn take(&self, value: Option<String>) {
        let Some(value) = value else { return };
        self.suggest.close();
        self.programmatic.set(true);
        self.entry.set_text(&value);
        self.entry.set_position(-1);
        self.programmatic.set(false);
        self.refresh(false);
    }

    fn confirm(&self) {
        if !self.refresh(true) {
            return;
        }
        let name = self.name();
        let ty = self.types.current().unwrap_or(PropType::Text);
        let ty = PropType::special(&name).unwrap_or(ty);
        match (self.init.add)(&name, ty) {
            Ok(()) => {
                if let Some(p) = self.popover.upgrade() {
                    p.popdown();
                }
            }
            // The name stays, with the reason under it.
            Err(reason) => self.show_problem(Some(&reason)),
        }
    }

    /// The entry's keys, ahead of the entry: the suggestion list's.
    fn key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        if !mods.is_empty() || self.preedit.get() {
            return false;
        }
        if !self.suggest.is_open() {
            if matches!(key, gdk::Key::Down | gdk::Key::KP_Down) {
                self.suggestions();
                return self.suggest.is_open();
            }
            return false;
        }
        match key {
            gdk::Key::Up | gdk::Key::KP_Up => self.suggest.step(-1),
            gdk::Key::Down | gdk::Key::KP_Down => self.suggest.step(1),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => {
                // §20: Enter takes a suggestion only if the user arrowed to
                // it; otherwise it is Add, with the name as typed.
                match self.suggest.take(Take::Enter) {
                    Some(v) => self.take(Some(v)),
                    None => {
                        self.suggest.close();
                        return false;
                    }
                }
            }
            gdk::Key::Tab => match self.suggest.take(Take::Tab) {
                Some(v) => self.take(Some(v)),
                None => return false,
            },
            // Esc closes the list; the popover stays.
            gdk::Key::Escape => self.suggest.close(),
            _ => return false,
        }
        true
    }

    /// The list is as wide as the entry it hangs from.
    fn size_suggestions(&self) {
        self.suggest.list().set_width_request(self.entry.width());
    }
}

fn connect(st: &Rc<State>) {
    let weak = Rc::downgrade(st);
    st.entry.connect_changed(move |_| {
        let Some(st) = weak.upgrade() else { return };
        if st.programmatic.get() {
            return;
        }
        st.refresh(false);
        st.size_suggestions();
        st.suggestions();
    });
    let weak = Rc::downgrade(st);
    st.entry.connect_activate(move |_| {
        if let Some(st) = weak.upgrade() {
            st.confirm();
        }
    });
    let weak = Rc::downgrade(st);
    st.button.connect_clicked(move |_| {
        if let Some(st) = weak.upgrade() {
            st.confirm();
        }
    });
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak: Weak<State> = Rc::downgrade(st);
    keys.connect_key_pressed(move |_, key, _, mods| match weak.upgrade() {
        Some(st) if st.key(key, mods) => glib::Propagation::Stop,
        _ => glib::Propagation::Proceed,
    });
    st.entry.add_controller(keys);
    if let Some(text) = st
        .entry
        .delegate()
        .and_then(|d| d.downcast::<gtk::Text>().ok())
    {
        let weak = Rc::downgrade(st);
        text.connect_preedit_changed(move |_, preedit| {
            if let Some(st) = weak.upgrade() {
                st.preedit.set(!preedit.is_empty());
            }
        });
    }
    // A click on a suggestion takes it.
    let weak = Rc::downgrade(st);
    st.suggest.list().connect_row_activated(move |_, row| {
        if let Some(st) = weak.upgrade() {
            st.take(st.suggest.value_at(row.index()));
            st.entry.grab_focus_without_selecting();
        }
    });
    // Focus leaving the entry closes the list.
    let focus = gtk::EventControllerFocus::new();
    let weak = Rc::downgrade(st);
    focus.connect_leave(move |_| {
        if let Some(st) = weak.upgrade() {
            st.suggest.close();
        }
    });
    st.entry.add_controller(focus);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(key: &str, ty: PropType) -> PropertyName {
        PropertyName {
            key: key.into(),
            ty,
            notes: 1,
        }
    }

    #[test]
    fn the_default_type_is_the_stored_one_then_the_vaults_then_text() {
        let names = [name("due", PropType::Date), name("n", PropType::Number)];
        assert_eq!(default_type("due", None, &names), PropType::Date);
        assert_eq!(
            default_type("due", Some(PropType::Text), &names),
            PropType::Text
        );
        assert_eq!(default_type("new", None, &names), PropType::Text);
        assert_eq!(default_type("", None, &names), PropType::Text);
        // A key is exact.
        assert_eq!(default_type("Due", None, &names), PropType::Text);
    }

    #[test]
    fn tags_and_aliases_are_lists_whatever_is_stored() {
        let names = [name("tags", PropType::Text)];
        assert_eq!(
            default_type("tags", Some(PropType::Text), &names),
            PropType::List
        );
        assert_eq!(default_type("aliases", None, &[]), PropType::List);
        // Another key stored as tags reads as one of the six.
        assert_eq!(
            default_type("topics", Some(PropType::Tags), &[]),
            PropType::List
        );
    }

    #[test]
    fn a_type_is_stored_only_when_the_key_wouldnt_say_it() {
        let (text, num) = (PropType::Text, PropType::Number);
        // Nothing stored, notes say nothing or Text: an empty value infers Text.
        assert_eq!(type_to_store("k", text, None, None), None);
        assert_eq!(type_to_store("k", text, None, Some(text)), None);
        assert_eq!(type_to_store("k", num, None, None), Some(num));
        assert_eq!(type_to_store("k", num, None, Some(num)), Some(num));
        assert_eq!(
            type_to_store("k", PropType::DateTime, None, None),
            Some(PropType::DateTime)
        );
        // Other notes imply Number: an explicit Text is kept.
        assert_eq!(type_to_store("k", text, None, Some(num)), Some(text));
        // Already stored: nothing to write, unless it differs, Text included.
        assert_eq!(type_to_store("k", num, Some(num), None), None);
        assert_eq!(type_to_store("k", text, Some(num), None), Some(text));
        assert_eq!(
            type_to_store("k", PropType::List, Some(PropType::Tags), None),
            Some(PropType::List)
        );
        // The special keys are never stored.
        assert_eq!(type_to_store("tags", PropType::List, None, None), None);
        assert_eq!(type_to_store("aliases", num, Some(text), Some(num)), None);
    }
}
