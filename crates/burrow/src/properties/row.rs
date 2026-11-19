//! One row of the properties block (PROP-01, PROP-02, board A1): the type's
//! icon, the key, then the value. The value sits in a slot of its own, so an
//! editor per type can take the label's place.

use super::display::{self, RowModel, RowState, Shown};
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::PropType;
use relm4::adw;
use relm4::gtk::{self, glib, pango, prelude::*};

/// Where the value column starts, measured on A1.
const KEY_COLUMN: i32 = 148;

/// PROP-02's icon for a type. Aliases are a list.
fn icon_name(ty: PropType) -> &'static str {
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

/// The type's name, as the mismatch tooltip says it.
fn type_name(ty: PropType) -> String {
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

/// PROP-02: the locale's medium date. UTC only carries the fields: a date in
/// a file has no time zone, so nothing may shift it.
fn medium_date(year: i32, month: u32, day: u32) -> Option<String> {
    let date = glib::DateTime::from_utc(year, month as i32, day as i32, 0, 0, 0.0).ok()?;
    // Translators: a date as GLib's g_date_time_format writes it, "14 Nov 2026".
    let format = gettext("%-e %b %Y");
    date.format(&format).ok().map(String::from)
}

/// Whether this locale writes times on a 12-hour clock.
fn locale_twelve_hour() -> bool {
    glib::DateTime::from_utc(2026, 1, 1, 13, 0, 0.0)
        .and_then(|t| t.format("%X"))
        .is_ok_and(|t| display::twelve_hour_clock(&t))
}

/// PROP-02: the locale's medium date and short time.
fn medium_date_time(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Option<String> {
    let date = glib::DateTime::from_utc(
        year,
        month as i32,
        day as i32,
        hour as i32,
        minute as i32,
        0.0,
    )
    .ok()?;
    let time = date
        .format(display::short_time_format(locale_twelve_hour()))
        .ok()?;
    let day = medium_date(year, month, day)?;
    // Translators: a date and a time, "14 Nov 2026, 09:30".
    Some(gettext_f(
        "{date}, {time}",
        &[("date", &day), ("time", &time)],
    ))
}

/// What a value says, as text.
fn value_text(shown: &Shown) -> String {
    match shown {
        Shown::Empty => String::new(),
        Shown::Text(s) | Shown::Number(s) => s.clone(),
        Shown::Check(true) => gettext("Checked"),
        Shown::Check(false) => gettext("Not checked"),
        Shown::Date(s) => display::date_text(s, &medium_date),
        Shown::DateTime(s) => display::date_time_text(s, &medium_date_time),
        Shown::Chips(items) => items.join(", "),
    }
}

/// A value as plain text, wrapping rather than widening the header.
fn text_label(text: &str) -> gtk::Label {
    relm4::view! {
        label = gtk::Label {
            set_label: text,
            set_xalign: 0.0,
            // Filling the column makes a long value wrap at its full width,
            // not at GTK's guess for a wrapping label's natural width.
            set_hexpand: true,
            set_wrap: true,
            set_wrap_mode: pango::WrapMode::WordChar,
            add_css_class: "property-text",
        }
    }
    label
}

/// PROP-02: lists and tags as chips.
fn chips(items: &[String]) -> adw::WrapBox {
    relm4::view! {
        wrap = adw::WrapBox {
            set_child_spacing: 6,
            set_line_spacing: 6,
            set_hexpand: true,
            add_css_class: "property-chips",
        }
    }
    for item in items {
        relm4::view! {
            chip = gtk::Label {
                set_label: item,
                set_ellipsize: pango::EllipsizeMode::End,
                add_css_class: "property-chip",
            }
        }
        wrap.append(&chip);
    }
    wrap
}

/// PROP-02: a checkbox, insensitive until values can be edited.
fn checkbox(active: bool) -> gtk::CheckButton {
    relm4::view! {
        check = gtk::CheckButton {
            set_active: active,
            set_sensitive: false,
            set_halign: gtk::Align::Start,
            set_valign: gtk::Align::Center,
        }
    }
    check
}

/// The widget for a value that fits its type. An empty checkbox is unchecked.
fn value_widget(ty: PropType, shown: &Shown) -> gtk::Widget {
    match shown {
        Shown::Check(on) => checkbox(*on).upcast(),
        Shown::Empty if ty == PropType::Checkbox => checkbox(false).upcast(),
        Shown::Chips(items) => chips(items).upcast(),
        other => text_label(&value_text(other)).upcast(),
    }
}

/// PROP-02: the warning beside a value that doesn't fit its type.
fn warning_icon() -> gtk::Image {
    relm4::view! {
        icon = gtk::Image {
            set_icon_name: Some("dialog-warning-symbolic"),
            set_valign: gtk::Align::Center,
            add_css_class: "warning",
        }
    }
    icon
}

pub struct PropertyRow {
    root: gtk::Box,
    model: RowModel,
}

impl PropertyRow {
    pub fn new(model: RowModel) -> Self {
        relm4::view! {
            root = gtk::Box::builder().accessible_role(gtk::AccessibleRole::Group).build() {
                add_css_class: "property-row",

                gtk::Box {
                    add_css_class: "property-key",
                    set_size_request: (KEY_COLUMN, -1),
                    // Exactly the column, however long the key is.
                    set_hexpand: false,
                    set_valign: gtk::Align::Start,
                    set_spacing: 8,

                    gtk::Image {
                        set_icon_name: Some(icon_name(model.ty)),
                        set_valign: gtk::Align::Center,
                    },
                    gtk::Label {
                        set_label: &model.label,
                        // A long key ellipsizes: the whole key is here.
                        set_tooltip_text: Some(&model.key),
                        set_xalign: 0.0,
                        set_hexpand: true,
                        set_valign: gtk::Align::Center,
                        set_ellipsize: pango::EllipsizeMode::End,
                        set_max_width_chars: 1,
                    },
                },
                #[name = "slot"]
                gtk::Box {
                    add_css_class: "property-value",
                    set_hexpand: true,
                    set_valign: gtk::Align::Center,
                    set_spacing: 6,
                },
            }
        }
        let (spoken, note) = match &model.state {
            RowState::Value(shown) => {
                slot.append(&value_widget(model.ty, shown));
                (value_text(shown), None)
            }
            RowState::Mismatch { raw, expected } => {
                let note = gettext_f(
                    "Doesn't match the type {type}",
                    &[("type", &type_name(*expected))],
                );
                // Short of the column, so the warning sits beside the text.
                let label = text_label(raw);
                label.set_hexpand(false);
                slot.append(&label);
                slot.append(&warning_icon());
                (raw.clone(), Some(note))
            }
            RowState::ReadOnly { raw } => {
                let label = text_label(raw);
                label.add_css_class("dim-label");
                slot.append(&label);
                let note =
                    gettext("Burrow can't edit this value. Use Show Markdown Syntax to change it.");
                (raw.clone(), Some(note))
            }
        };
        slot.set_tooltip_text(note.as_deref());
        // Each row reads as its key and value, and a warning as its
        // description.
        let name = if spoken.is_empty() {
            model.label.clone()
        } else {
            gettext_f(
                "{key}: {value}",
                &[("key", &model.label), ("value", &spoken)],
            )
        };
        root.update_property(&[
            gtk::accessible::Property::Label(&name),
            gtk::accessible::Property::Description(note.as_deref().unwrap_or("")),
        ]);
        Self { root, model }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn model(&self) -> &RowModel {
        &self.model
    }
}
