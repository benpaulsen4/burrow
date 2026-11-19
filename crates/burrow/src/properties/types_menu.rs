//! The six types a user can choose (PROP-02, PROP-04, board B1): a list of
//! rows, each with the type's icon and name, and a check mark on the chosen
//! one. The Add property popover and a row's type menu both show it.

use crate::i18n::gettext;
use burrow_core::frontmatter::PropType;
use relm4::gtk::{self, gdk, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The types on offer, in PROP-02's table order. `tags` and `aliases` are
/// special keys, never chosen.
pub const CHOICES: [PropType; 6] = [
    PropType::Text,
    PropType::List,
    PropType::Number,
    PropType::Checkbox,
    PropType::Date,
    PropType::DateTime,
];

/// PROP-02's icon for a type. Aliases are a list.
pub fn icon_name(ty: PropType) -> &'static str {
    match ty {
        PropType::Text => "burrow-prop-text-symbolic",
        PropType::List | PropType::Aliases => "burrow-prop-list-symbolic",
        PropType::Number => "burrow-prop-number-symbolic",
        PropType::Checkbox => "burrow-prop-checkbox-symbolic",
        PropType::Date => "burrow-prop-date-symbolic",
        PropType::DateTime => "burrow-prop-datetime-symbolic",
        PropType::Tags => "burrow-prop-tags-symbolic",
    }
}

/// The type's name, as the list and the mismatch tooltip say it.
pub fn type_name(ty: PropType) -> String {
    match ty {
        PropType::Text => gettext("Text"),
        PropType::List => gettext("List"),
        PropType::Number => gettext("Number"),
        PropType::Checkbox => gettext("Checkbox"),
        PropType::Date => gettext("Date"),
        PropType::DateTime => gettext("Date & Time"),
        PropType::Tags => gettext("Tags"),
        PropType::Aliases => gettext("Aliases"),
    }
}

/// Where Tab leaves the list to.
type TabHandler = Rc<dyn Fn(bool) -> bool>;

struct Inner {
    list: gtk::ListBox,
    /// One check mark per entry of `CHOICES`.
    checks: Vec<gtk::Image>,
    current: Cell<Option<PropType>>,
    on_choose: RefCell<Box<dyn Fn(PropType)>>,
    /// Where Tab (forward) or Shift+Tab goes from the list; true if it went.
    on_tab: RefCell<Option<TabHandler>>,
}

/// The list. Cheap to clone; clones share one list.
#[derive(Clone)]
pub struct TypeList(Rc<Inner>);

impl TypeList {
    /// `current` is checked. `on_choose` runs when the user picks a row
    /// (a click, or Enter or Space on it).
    pub fn new(current: Option<PropType>, on_choose: impl Fn(PropType) + 'static) -> Self {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .hexpand(true)
            .css_classes(["navigation-sidebar", "type-list"])
            .build();
        list.update_property(&[gtk::accessible::Property::Label(&gettext("Type"))]);
        let mut checks = Vec::new();
        for ty in CHOICES {
            relm4::view! {
                row = gtk::ListBoxRow {
                    update_property: &[gtk::accessible::Property::Label(&type_name(ty))],

                    #[wrap(Some)]
                    set_child = &gtk::Box {
                        set_spacing: 12,

                        gtk::Image {
                            set_icon_name: Some(icon_name(ty)),
                        },
                        gtk::Label {
                            set_label: &type_name(ty),
                            set_xalign: 0.0,
                            set_hexpand: true,
                        },
                        #[name = "check"]
                        gtk::Image {
                            set_icon_name: Some("object-select-symbolic"),
                            set_visible: false,
                        },
                    },
                }
            }
            list.append(&row);
            checks.push(check);
        }
        let inner = Rc::new(Inner {
            list,
            checks,
            current: Cell::new(None),
            on_choose: RefCell::new(Box::new(on_choose)),
            on_tab: RefCell::default(),
        });
        let weak = Rc::downgrade(&inner);
        inner.list.connect_row_activated(move |_, row| {
            let Some(inner) = weak.upgrade() else { return };
            let Some(ty) = usize::try_from(row.index())
                .ok()
                .and_then(|i| CHOICES.get(i).copied())
            else {
                return;
            };
            inner.show(Some(ty));
            // Taken out of the cell: the handler may rebuild this list.
            let f = std::mem::replace(&mut *inner.on_choose.borrow_mut(), Box::new(|_| {}));
            f(ty);
            *inner.on_choose.borrow_mut() = f;
        });
        // Space picks the row the focus is on, as Enter does. GtkListBox
        // binds it to toggling the selection, which isn't a pick.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&inner);
        keys.connect_key_pressed(move |_, key, _, mods| {
            let Some(inner) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let mods = mods & gtk::accelerator_get_default_mod_mask();
            let forward = match key {
                gdk::Key::space if mods.is_empty() => {
                    if let Some(row) = inner.list.focus_child() {
                        row.activate();
                    }
                    return glib::Propagation::Stop;
                }
                gdk::Key::Tab if mods.is_empty() => true,
                gdk::Key::ISO_Left_Tab => false,
                _ => return glib::Propagation::Proceed,
            };
            // Tab leaves the list: it is one stop, and arrows move in it.
            let f = inner.on_tab.borrow().clone();
            match f {
                Some(f) if f(forward) => glib::Propagation::Stop,
                _ => glib::Propagation::Proceed,
            }
        });
        inner.list.add_controller(keys);
        let list = Self(inner);
        list.set_current(current);
        list
    }

    /// Where Tab (`true`) and Shift+Tab (`false`) go from the list, which is
    /// one stop. The handler says whether it moved the focus.
    pub fn connect_tab(&self, f: impl Fn(bool) -> bool + 'static) {
        *self.0.on_tab.borrow_mut() = Some(Rc::new(f));
    }

    /// Where a pick goes, in place of the handler given to `new`.
    pub fn set_on_choose(&self, f: impl Fn(PropType) + 'static) {
        *self.0.on_choose.borrow_mut() = Box::new(f);
    }

    pub fn widget(&self) -> &gtk::ListBox {
        &self.0.list
    }

    /// Check `ty`, or none (a type that isn't one of the six).
    pub fn set_current(&self, ty: Option<PropType>) {
        self.0.show(ty);
    }

    pub fn current(&self) -> Option<PropType> {
        self.0.current.get()
    }
}

impl Inner {
    fn show(&self, ty: Option<PropType>) {
        self.current.set(ty);
        let at = ty.and_then(|t| CHOICES.iter().position(|c| *c == t));
        for (i, check) in self.checks.iter().enumerate() {
            check.set_visible(Some(i) == at);
        }
        match at.and_then(|i| self.list.row_at_index(i as i32)) {
            Some(row) => self.list.select_row(Some(&row)),
            None => self.list.unselect_all(),
        }
    }
}
