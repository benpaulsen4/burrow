//! One row of the properties block (PROP-01, PROP-02, board A1): the type's
//! icon, the key, then the value. The value sits in a slot of its own, where
//! an editor per type takes the label's place.

use super::Host;
use super::chips::{ChipField, display_chips};
use super::date::{DateField, medium_date, medium_date_time};
use super::display::{self, RowModel, RowState, Shown};
use super::editors::{CheckField, Editor, EditorKind, TextField, ValueStop, editor_kind};
use super::links::LinkText;
use super::types_menu::{TypeList, icon_name, type_name};
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::PropType;
use relm4::gtk::{self, gdk, gio, glib, pango, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

/// Where the value column starts, measured on A1.
pub(super) const KEY_COLUMN: i32 = 148;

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

/// A text value on a note that can't be edited: its links still open.
fn linked_label(text: &str, host: &Host) -> LinkText {
    relm4::view! {
        shown = LinkText {
            set_hexpand: true,
            add_css_class: "property-text",
        }
    }
    let label = shown.label();
    label.set_wrap(true);
    label.set_wrap_mode(pango::WrapMode::WordChar);
    shown.set_value(text, &|t| host.resolves(t));
    let h = host.clone();
    shown.connect_follow(move |link, new_window| h.follow(link, new_window));
    shown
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

/// The widget for a value that fits its type, and the links in it. An
/// empty checkbox is unchecked.
fn value_widget(ty: PropType, shown: &Shown, host: &Host) -> (gtk::Widget, Vec<LinkText>) {
    match shown {
        Shown::Check(on) => (checkbox(*on).upcast(), Vec::new()),
        Shown::Empty if ty == PropType::Checkbox => (checkbox(false).upcast(), Vec::new()),
        Shown::Chips(items) => {
            let wrap = display_chips(items, ty == PropType::Tags, host);
            let mut texts = Vec::new();
            let mut child = wrap.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                texts.extend(c.downcast::<LinkText>().ok());
            }
            (wrap.upcast(), texts)
        }
        Shown::Text(s) => {
            let shown = linked_label(s, host);
            (shown.clone().upcast(), vec![shown])
        }
        other => (text_label(&value_text(other)).upcast(), Vec::new()),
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
                "Doesn’t match the type {type}",
                &[("type", &type_name(*expected))],
            )),
        ),
        RowState::ReadOnly { raw } => (
            raw.clone(),
            Some(gettext(
                "Burrow can’t edit this value. Use Show Markdown Syntax to change it.",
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

/// The row's type icon. On a note that can be edited it opens the menu of
/// types (PROP-04), except for `tags` and `aliases`, whose type is fixed.
enum TypeIcon {
    Plain(gtk::Image),
    Menu {
        button: gtk::MenuButton,
        /// The type the menu checks, kept current by `set`.
        current: Rc<Cell<PropType>>,
    },
}

/// What the icon says to a screen reader.
fn type_label(ty: PropType) -> String {
    gettext_f("Property type: {type}", &[("type", &type_name(ty))])
}

impl TypeIcon {
    fn new(model: &RowModel, host: &Host, changeable: bool) -> Self {
        if !changeable || PropType::special(&model.key).is_some() {
            relm4::view! {
                icon = gtk::Image {
                    set_icon_name: Some(icon_name(model.ty)),
                    set_valign: gtk::Align::Center,
                }
            }
            return TypeIcon::Plain(icon);
        }
        relm4::view! {
            button = gtk::MenuButton {
                set_icon_name: icon_name(model.ty),
                set_valign: gtk::Align::Center,
                set_has_frame: false,
                set_direction: gtk::ArrowType::Down,
                add_css_class: "property-type",
            }
        }
        let current = Rc::new(Cell::new(model.ty));
        let (host, key, shown) = (host.clone(), model.key.clone(), current.clone());
        // The menu is built when it opens, not for every row.
        button.set_create_popup_func(move |button| {
            let (host, key) = (host.clone(), key.clone());
            #[expect(
                clippy::disallowed_methods,
                reason = "placed by its MenuButton, which points it itself (spec 6.1)"
            )]
            let popover = gtk::Popover::new();
            popover.add_css_class("type-menu");
            let weak = popover.downgrade();
            let list = TypeList::new(Some(shown.get()), move |ty| {
                if let Some(p) = weak.upgrade() {
                    p.popdown();
                }
                // After the menu has closed, so the row can be rebuilt.
                let (host, key) = (host.clone(), key.clone());
                glib::idle_add_local_once(move || host.change_type(&key, ty));
            });
            popover.set_child(Some(list.widget()));
            // The list's handlers hold it weakly: it lives as long as the
            // popover does.
            popover.connect_destroy(move |_| {
                let _ = &list;
            });
            button.set_popover(Some(&popover));
        });
        let icon = TypeIcon::Menu { button, current };
        icon.set(model.ty);
        icon
    }

    fn set(&self, ty: PropType) {
        match self {
            TypeIcon::Plain(icon) => icon.set_icon_name(Some(icon_name(ty))),
            TypeIcon::Menu { button, current } => {
                current.set(ty);
                button.set_icon_name(icon_name(ty));
                let label = type_label(ty);
                button.set_tooltip_text(Some(&label));
                button.update_property(&[gtk::accessible::Property::Label(&label)]);
            }
        }
    }

    fn widget(&self) -> gtk::Widget {
        match self {
            TypeIcon::Plain(i) => i.clone().upcast(),
            TypeIcon::Menu { button, .. } => button.clone().upcast(),
        }
    }
}

pub struct PropertyRow {
    root: gtk::Box,
    icon: TypeIcon,
    slot: gtk::Box,
    warning: gtk::Image,
    editor: Option<Editor>,
    /// Links in a value shown without an editor.
    texts: Vec<LinkText>,
    model: RowModel,
}

/// What restyles a row's links (LINK-05, THEME-01), held without a borrow
/// of the block's rows.
pub struct Restyle {
    editor: Option<Editor>,
    texts: Vec<LinkText>,
}

impl Restyle {
    pub fn restyle(&self, host: &Host) {
        match &self.editor {
            Some(Editor::Field(f)) => f.restyle(),
            Some(Editor::Chips(c)) => c.restyle(),
            _ => {}
        }
        for t in &self.texts {
            t.restyle(&|target| host.resolves(target));
        }
    }
}

impl PropertyRow {
    /// On a note that can't be edited (`editable` false) values are shown
    /// without editors, and the row has no menu. Links open either way.
    pub fn new(model: RowModel, host: &Host, editable: bool) -> Self {
        relm4::view! {
            root = gtk::Box::builder().accessible_role(gtk::AccessibleRole::Group).build() {
                add_css_class: "property-row",

                #[name = "key_box"]
                gtk::Box {
                    add_css_class: "property-key",
                    set_size_request: (KEY_COLUMN, -1),
                    // Exactly the column, however long the key is.
                    set_hexpand: false,
                    set_valign: gtk::Align::Start,
                    set_spacing: 8,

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
        let icon = TypeIcon::new(&model, host, editable);
        key_box.prepend(&icon.widget());
        let warning = warning_icon();
        let edit_host = editable.then_some(host);
        let mut editor = edit_host.and_then(|host| match editor_kind(&model) {
            EditorKind::Field(mode, value) => {
                let menu = row_menu(model.index, &model.key);
                let field = TextField::new(&model, mode, &value, &menu, host.clone());
                slot.append(field.widget());
                Some(Editor::Field(field))
            }
            EditorKind::Chips(items) => {
                let menu = row_menu(model.index, &model.key);
                let chips = ChipField::new(&model, &items, &menu, host.clone());
                slot.append(chips.widget());
                Some(Editor::Chips(chips))
            }
            EditorKind::Check(on) => {
                let check = CheckField::new(&model, on, host.clone());
                slot.append(check.widget());
                Some(Editor::Check(check))
            }
            EditorKind::Date { time, value } => {
                let date = DateField::new(&model, time, &value, host.clone());
                slot.append(date.widget());
                Some(Editor::Date(date))
            }
            EditorKind::None => None,
        });
        let mut texts = Vec::new();
        if editor.is_none() {
            let shown: gtk::Widget = match &model.state {
                RowState::Value(shown) => {
                    let (widget, links) = value_widget(model.ty, shown, host);
                    texts = links;
                    widget
                }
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
            if editable {
                let stop = ValueStop::new(&shown);
                stop.set_hexpand(shown.hexpands());
                slot.append(&stop);
                editor = Some(Editor::Stop(stop));
            } else {
                slot.append(&shown);
            }
        }
        slot.append(&warning);
        if editable {
            connect_menu(&root, &model, host);
        }
        let row = Self {
            root,
            icon,
            slot,
            warning,
            editor,
            texts,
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
            (Some(Editor::Chips(chips)), EditorKind::Chips(items)) => chips.set_items(&items),
            (Some(Editor::Date(date)), EditorKind::Date { time, value })
                if date.with_time() == time =>
            {
                date.set_value(&value)
            }
            _ => return false,
        }
        self.icon.set(model.ty);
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

    pub fn restyler(&self) -> Restyle {
        Restyle {
            editor: self.editor.clone(),
            texts: self.texts.clone(),
        }
    }

    /// NAV-05: a search match is in this row's value (§20, milestone 6):
    /// the value gets C2's yellow (`.search-match` in `style.css`), the
    /// dark style's when `dark`: the style manager's, which the app's CSS
    /// media query doesn't follow (§6.1 G21). ED-21: find in note's
    /// `current` match gets the stronger orange (`.search-match-current`).
    pub fn set_matched(&self, on: bool, current: bool, dark: bool) {
        let on = on || current;
        for (class, want) in [
            ("search-match", on),
            ("search-match-current", current),
            ("search-match-dark", on && dark),
        ] {
            if want {
                self.slot.add_css_class(class);
            } else {
                self.slot.remove_css_class(class);
            }
        }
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
