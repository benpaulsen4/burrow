//! One row of the properties block (PROP-01, PROP-02, board A1): the type's
//! icon, the key, then the value. The value sits in a slot of its own, where
//! an editor per type takes the label's place.

use super::Host;
use super::display::{self, RowModel, RowState, Shown};
use super::editors::{CheckField, Editor, EditorKind, TextField, ValueStop, editor_kind};
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::PropType;
use relm4::adw;
use relm4::gtk::{self, gdk, gio, glib, pango, prelude::*};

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

/// PROP-02: a checkbox on a note that can't be edited.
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

/// What a row says about its value: the text a screen reader hears, and the
/// tooltip and description for a value with something to explain.
fn describe(model: &RowModel) -> (String, Option<String>) {
    match &model.state {
        RowState::Value(shown) => (value_text(shown), None),
        RowState::Mismatch { raw, expected, .. } => (
            raw.clone(),
            Some(gettext_f(
                "Doesn't match the type {type}",
                &[("type", &type_name(*expected))],
            )),
        ),
        RowState::ReadOnly { raw } => (
            raw.clone(),
            Some(gettext(
                "Burrow can't edit this value. Use Show Markdown Syntax to change it.",
            )),
        ),
    }
}

/// PROP-01: the row menu. Each item carries the row's index and key, the key
/// as bytes because a string variant can't hold an escaped NUL.
fn row_menu(index: usize, key: &str) -> gio::Menu {
    let target = (index as i32, key.as_bytes().to_vec()).to_variant();
    let menu = gio::Menu::new();
    for (label, action) in [
        (gettext("Rename Property…"), "prop.rename"),
        (gettext("Remove Property"), "prop.remove"),
    ] {
        let item = gio::MenuItem::new(Some(&label), None);
        item.set_action_and_target_value(Some(action), Some(&target));
        menu.append_item(&item);
    }
    menu
}

pub struct PropertyRow {
    root: gtk::Box,
    icon: gtk::Image,
    slot: gtk::Box,
    warning: gtk::Image,
    editor: Option<Editor>,
    model: RowModel,
}

impl PropertyRow {
    /// `host` is `None` on a note that can't be edited: values are shown
    /// without editors, and the row has no menu.
    pub fn new(model: RowModel, host: Option<&Host>) -> Self {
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

                    #[name = "icon"]
                    gtk::Image {
                        set_icon_name: Some(icon_name(model.ty)),
                        set_valign: gtk::Align::Center,
                    },
                    gtk::Label {
                        set_label: &model.label,
                        // A long key ellipsizes: the whole key is here.
                        set_tooltip_text: Some(&display::shown_key(&model.key)),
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
        let warning = warning_icon();
        let mut editor = host.and_then(|host| match editor_kind(&model) {
            EditorKind::Field(mode, value) => {
                let menu = row_menu(model.index, &model.key);
                let field = TextField::new(&model, mode, &value, &menu, host.clone());
                slot.append(field.widget());
                Some(Editor::Field(field))
            }
            EditorKind::Check(on) => {
                let check = CheckField::new(&model, on, host.clone());
                slot.append(check.widget());
                Some(Editor::Check(check))
            }
            EditorKind::None => None,
        });
        if editor.is_none() {
            let shown: gtk::Widget = match &model.state {
                RowState::Value(shown) => value_widget(model.ty, shown),
                RowState::Mismatch { raw, .. } => {
                    // Short of the column, so the warning sits beside the text.
                    let label = text_label(raw);
                    label.set_hexpand(false);
                    label.upcast()
                }
                RowState::ReadOnly { raw } => {
                    let label = text_label(raw);
                    label.add_css_class("dim-label");
                    label.upcast()
                }
            };
            if host.is_some() {
                let stop = ValueStop::new(&shown);
                stop.set_hexpand(shown.hexpands());
                slot.append(&stop);
                editor = Some(Editor::Stop(stop));
            } else {
                slot.append(&shown);
            }
        }
        slot.append(&warning);
        if let Some(host) = host {
            connect_menu(&root, &model, host);
        }
        let row = Self {
            root,
            icon,
            slot,
            warning,
            editor,
            model,
        };
        row.show_state();
        row
    }

    /// The warning, the tooltip and what the row reads as, from the model.
    fn show_state(&self) {
        let model = &self.model;
        let mismatch = matches!(model.state, RowState::Mismatch { .. });
        self.warning.set_visible(mismatch);
        // Short of the column, so the warning sits beside the text.
        if let Some(Editor::Field(field)) = &self.editor {
            field.widget().set_hexpand(!mismatch);
        }
        let (spoken, note) = describe(model);
        self.slot.set_tooltip_text(note.as_deref());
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
        let description = note.as_deref().unwrap_or("");
        self.root.update_property(&[
            gtk::accessible::Property::Label(&name),
            gtk::accessible::Property::Description(description),
        ]);
        if let Some(Editor::Stop(stop)) = &self.editor {
            stop.update_property(&[
                gtk::accessible::Property::Label(&name),
                gtk::accessible::Property::Description(description),
            ]);
        }
    }

    /// Take `model` without replacing the widgets, so a field being edited
    /// keeps its focus and cursor. False if the row must be rebuilt.
    pub fn update(&mut self, model: &RowModel) -> bool {
        if self.model == *model {
            return true;
        }
        if self.model.key != model.key || self.model.index != model.index {
            return false;
        }
        match (&self.editor, editor_kind(model)) {
            (Some(Editor::Field(field)), EditorKind::Field(mode, value)) => {
                field.set_value(mode, &value);
            }
            (Some(Editor::Check(check)), EditorKind::Check(on)) => check.set_value(on),
            _ => return false,
        }
        self.icon.set_icon_name(Some(icon_name(model.ty)));
        self.model = model.clone();
        self.show_state();
        true
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn model(&self) -> &RowModel {
        &self.model
    }

    pub fn editor(&self) -> Option<&Editor> {
        self.editor.as_ref()
    }

    /// Whether keyboard focus is in this row.
    pub fn has_focus(&self) -> bool {
        self.root
            .state_flags()
            .contains(gtk::StateFlags::FOCUS_WITHIN)
    }
}

/// PROP-01: right-click, the Menu key or Shift+F10 opens the row's menu. A
/// text field has GTK's own context menu, with the row's items added to it
/// (§20), so both are left to the field there.
fn connect_menu(root: &gtk::Box, model: &RowModel, host: &Host) {
    let (index, key) = (model.index, model.key.clone());
    let click = gtk::GestureClick::new();
    click.set_button(gdk::BUTTON_SECONDARY);
    let (h, k) = (host.clone(), key.clone());
    click.connect_pressed(move |gesture, _, x, y| {
        gesture.set_state(gtk::EventSequenceState::Claimed);
        if let Some(row) = gesture.widget() {
            h.open_menu(row_menu(index, &k), &row, Some((x, y)));
        }
    });
    root.add_controller(click);
    let keys = gtk::EventControllerKey::new();
    let host = host.clone();
    keys.connect_key_pressed(move |ctl, pressed, _, mods| {
        // Caps Lock and Num Lock don't count as modifiers.
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        let menu_key = pressed == gdk::Key::Menu
            || (pressed == gdk::Key::F10 && mods == gdk::ModifierType::SHIFT_MASK);
        if !menu_key {
            return glib::Propagation::Proceed;
        }
        if let Some(row) = ctl.widget() {
            host.open_menu(row_menu(index, &key), &row, None);
        }
        glib::Propagation::Stop
    });
    root.add_controller(keys);
}
