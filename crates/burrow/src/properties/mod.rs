//! The properties block in the note header (PROP-01, ED-24, boards A1, A2):
//! a note's front matter as rows, or a warning when it isn't valid (PROP-06).

pub mod display;
mod row;

use crate::i18n::gettext;
use burrow_core::frontmatter::{Parsed, PropType};
use relm4::gtk::{self, prelude::*};
use row::PropertyRow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct Inner {
    root: gtk::Box,
    list: gtk::Box,
    invalid: gtk::Image,
    rows: RefCell<Vec<PropertyRow>>,
    /// What `show` was last given, to show again when the types change.
    parsed: RefCell<Parsed>,
    /// Show Markdown Syntax is on (ED-06).
    raw: Cell<bool>,
}

/// Cheap to clone; clones share one block.
#[derive(Clone)]
pub struct PropertiesBlock(Rc<Inner>);

impl PropertiesBlock {
    pub fn new() -> Self {
        relm4::view! {
            root = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_visible: false,
                add_css_class: "properties-block",

                gtk::Separator {
                    set_orientation: gtk::Orientation::Horizontal,
                },
                #[name = "list"]
                gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,
                    add_css_class: "property-list",
                },
                #[name = "invalid"]
                gtk::Image {
                    set_icon_name: Some("dialog-warning-symbolic"),
                    set_halign: gtk::Align::Start,
                    set_visible: false,
                    add_css_class: "warning",
                    add_css_class: "property-invalid",
                },
            }
        }
        let message = gettext("This front matter isn't valid YAML, so it is shown as text.");
        invalid.set_tooltip_text(Some(&message));
        invalid.update_property(&[
            gtk::accessible::Property::Label(&gettext("Warning")),
            gtk::accessible::Property::Description(&message),
        ]);
        Self(Rc::new(Inner {
            root,
            list,
            invalid,
            rows: RefCell::default(),
            parsed: RefCell::new(Parsed::None),
            raw: Cell::new(false),
        }))
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.0.root.upcast_ref()
    }

    /// Show this note's front matter. A row whose model is unchanged keeps
    /// its widget.
    pub fn show(&self, parsed: &Parsed, types: &dyn Fn(&str) -> Option<PropType>) {
        *self.0.parsed.borrow_mut() = parsed.clone();
        self.update(types);
    }

    /// PROP-03: the vault's stored types changed.
    pub fn refresh(&self, types: &dyn Fn(&str) -> Option<PropType>) {
        self.update(types);
    }

    /// ED-06: Show Markdown Syntax hides the block.
    pub fn set_hidden_for_raw(&self, raw: bool) {
        self.0.raw.set(raw);
        self.update_visibility();
    }

    fn update(&self, types: &dyn Fn(&str) -> Option<PropType>) {
        let (models, invalid) = match &*self.0.parsed.borrow() {
            Parsed::Block(block) => (display::rows(block, types), false),
            Parsed::Invalid { .. } => (Vec::new(), true),
            Parsed::None => (Vec::new(), false),
        };
        self.update_rows(models);
        self.0.invalid.set_visible(invalid);
        self.update_visibility();
    }

    /// Replace only the rows whose model changed.
    fn update_rows(&self, models: Vec<display::RowModel>) {
        let list = &self.0.list;
        // Out of the cell, so no borrow is held across the GTK calls.
        let mut rows = self.0.rows.take();
        let count = models.len();
        let mut previous: Option<gtk::Box> = None;
        for (i, model) in models.into_iter().enumerate() {
            if rows.get(i).is_none_or(|row| *row.model() != model) {
                let row = PropertyRow::new(model);
                list.insert_child_after(row.widget(), previous.as_ref());
                match rows.get_mut(i) {
                    Some(old) => {
                        list.remove(old.widget());
                        *old = row;
                    }
                    None => rows.push(row),
                }
            }
            previous = Some(rows[i].widget().clone());
        }
        for row in rows.drain(count..) {
            list.remove(row.widget());
        }
        *self.0.rows.borrow_mut() = rows;
    }

    fn update_visibility(&self) {
        let content = !self.0.rows.borrow().is_empty() || self.0.invalid.get_visible();
        self.0.root.set_visible(content && !self.0.raw.get());
    }
}
