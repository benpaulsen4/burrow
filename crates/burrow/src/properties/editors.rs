//! The value editors of a property row (PROP-02): an inline entry for text,
//! numbers and values that don't fit their type, a checkbox, chips for lists
//! (`chips.rs`) and the date picker for dates and date-times (`date.rs`).
//!
//! An entry commits on Enter and when focus leaves it, and Esc restores the
//! value (§20). A commit is a [`PropEdit`] the block turns into one undo step.

use super::chips::ChipField;
use super::date::DateField;
use super::display::{RowModel, RowState, Shown};
use super::link_entry::{EntryLinks, KeyOutcome};
use super::links::LinkText;
use super::{Host, PropEdit};
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::edit::{NewValue, is_line_break};
use burrow_core::frontmatter::{Parsed, PropType, Value, is_number, parse};
use relm4::gtk::{self, gdk, gio, glib, pango, prelude::*, subclass::prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// What an entry accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Text,
    /// Only YAML numbers (PROP-02).
    Number,
    /// A value that doesn't fit its type, edited as the file writes it.
    Raw,
}

/// Which editor a row's value gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorKind {
    Field(Mode, String),
    Check(bool),
    /// A list's items, as written.
    Chips(Vec<String>),
    /// A date, or with `time` a date-time, as written; empty for no value.
    Date {
        time: bool,
        value: String,
    },
    /// Display-only: read-only values, and types whose editors come later.
    None,
}

/// The editor for `model`'s value.
pub fn editor_kind(model: &RowModel) -> EditorKind {
    match &model.state {
        RowState::Value(Shown::Text(s)) => EditorKind::Field(Mode::Text, s.clone()),
        RowState::Value(Shown::Number(s)) => EditorKind::Field(Mode::Number, s.clone()),
        RowState::Value(Shown::Check(on)) => EditorKind::Check(*on),
        RowState::Value(Shown::Chips(items)) => EditorKind::Chips(items.clone()),
        RowState::Value(Shown::Date(s)) => EditorKind::Date {
            time: false,
            value: s.clone(),
        },
        RowState::Value(Shown::DateTime(s)) => EditorKind::Date {
            time: true,
            value: s.clone(),
        },
        RowState::Value(Shown::Empty) => match model.ty {
            PropType::Text => EditorKind::Field(Mode::Text, String::new()),
            PropType::Number => EditorKind::Field(Mode::Number, String::new()),
            PropType::Checkbox => EditorKind::Check(false),
            PropType::List | PropType::Tags | PropType::Aliases => EditorKind::Chips(Vec::new()),
            PropType::Date | PropType::DateTime => EditorKind::Date {
                time: model.ty == PropType::DateTime,
                value: String::new(),
            },
        },
        RowState::Mismatch {
            raw,
            editable: true,
            ..
        } => EditorKind::Field(Mode::Raw, raw.clone()),
        _ => EditorKind::None,
    }
}

/// A paste on one line: each run of line breaks becomes one space.
pub fn flatten(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_break = false;
    for c in text.chars() {
        if !is_line_break(c) {
            out.push(c);
        } else if !in_break {
            out.push(' ');
        }
        in_break = is_line_break(c);
    }
    out
}

/// What `text` means in an entry of this mode. `None` for an invalid number.
pub fn value_for(mode: Mode, text: &str) -> Option<NewValue> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(NewValue::Empty);
    }
    match mode {
        Mode::Text => Some(NewValue::Text(text.to_string())),
        Mode::Number => is_number(trimmed).then(|| NewValue::Number(trimmed.to_string())),
        Mode::Raw => Some(raw_value(trimmed)),
    }
}

/// What `text` means written after a key, as the file would read it: the row
/// shows a mismatch as the file writes it, quotes and all. Text YAML reads as
/// something else (a comment, a broken list) is taken as plain text.
fn raw_value(text: &str) -> NewValue {
    if let Parsed::Block(block) = parse(&format!("---\nk: {text}\n---\n"))
        && let [prop] = block.props.as_slice()
        && prop.read_only.is_none()
        && prop.raw == text
    {
        return match &prop.value {
            Value::Empty => NewValue::Empty,
            Value::Bool(b) => NewValue::Bool(*b),
            Value::Number(n) => NewValue::Number(n.clone()),
            Value::Text(s) => NewValue::Text(s.clone()),
            Value::List { items, .. } => NewValue::List(items.clone()),
        };
    }
    NewValue::Text(text.to_string())
}

/// The text an entry shows once `text` has been committed.
fn committed_text(mode: Mode, text: &str) -> &str {
    match mode {
        Mode::Text if !text.trim().is_empty() => text,
        _ => text.trim(),
    }
}

/// What made a field commit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Commit {
    /// Enter: the user stays in the field to put a problem right.
    Enter,
    /// Focus left, or the note is being left: the field can't wait.
    Leave,
}

struct FieldState {
    root: gtk::Overlay,
    entry: gtk::Entry,
    /// The value at rest, with its wikilinks as links (§20).
    shown: LinkText,
    /// The value the note holds; Esc and a refusal go back to it.
    base: RefCell<String>,
    mode: Cell<Mode>,
    /// The user has changed the text since the program last set it. Only
    /// then can the field commit, so a row nobody touched is never written
    /// (FILE-03), whatever GTK made of its value.
    touched: Cell<bool>,
    /// The program is setting the text.
    programmatic: Cell<bool>,
    index: usize,
    key: String,
    /// The key as the row shows it, for messages.
    label: String,
    host: Host,
    /// ED-16: `[[` in a Text value completes a link. Set once the field is
    /// built.
    links: RefCell<Option<EntryLinks>>,
}

impl FieldState {
    fn links(&self) -> Option<EntryLinks> {
        self.links.borrow().clone()
    }

    fn dirty(&self) -> bool {
        self.touched.get() && *self.entry.text() != **self.base.borrow()
    }

    fn editing(&self) -> bool {
        self.root.has_css_class("editing")
    }

    /// The label under the entry: what is typed while editing, and at rest
    /// the value with its links, which a click can follow. Beside a link, a
    /// click goes through to the entry and edits the raw text.
    fn show_label(&self) {
        let text = self.entry.text();
        if self.editing() || self.mode.get() != Mode::Text {
            self.shown.set_plain(&text);
        } else {
            let host = self.host.clone();
            self.shown.set_value(&text, &|t| host.resolves(t));
        }
        let linked = self.shown.has_links() && !self.editing();
        if linked {
            self.root.add_css_class("linked");
        } else {
            self.root.remove_css_class("linked");
        }
        // A link at rest takes the click; the entry takes it otherwise.
        self.entry.set_can_target(!linked);
    }

    fn set_invalid(&self, reason: Option<&str>) {
        set_entry_invalid(&self.entry, reason);
    }

    fn show_text(&self, text: &str) {
        self.programmatic.set(true);
        self.entry.set_text(text);
        self.entry.set_position(-1);
        self.programmatic.set(false);
        self.touched.set(false);
    }

    fn restore(&self) {
        let base = self.base.borrow().clone();
        self.show_text(&base);
        self.set_invalid(None);
    }

    fn commit(&self, how: Commit) {
        if !self.dirty() {
            self.set_invalid(None);
            return;
        }
        let mode = self.mode.get();
        let text = self.entry.text().to_string();
        let Some(value) = value_for(mode, &text) else {
            match how {
                Commit::Enter => self.set_invalid(Some(&gettext("This isn’t a number"))),
                Commit::Leave => {
                    self.host.notice(gettext_f(
                        "“{value}” isn’t a number, so {key} keeps its value",
                        &[("value", &text), ("key", &self.label)],
                    ));
                    self.restore();
                }
            }
            return;
        };
        let written = committed_text(mode, &text);
        if written != text {
            self.show_text(written);
            // Still the user's text, and still to be committed.
            self.touched.set(true);
        }
        self.host.edit(PropEdit::Set {
            index: self.index,
            key: self.key.clone(),
            value,
        });
        // A commit that went in has moved the base here. A refusal has said
        // why in a toast, and the note keeps its value.
        if how == Commit::Leave && self.dirty() {
            self.restore();
        }
    }
}

/// An inline entry drawn like the value's label at rest. The label stays
/// underneath: it wraps a long value and holds the row's height, and the
/// entry shows on top of it while it has focus.
#[derive(Clone)]
pub struct TextField(Rc<FieldState>);

impl TextField {
    /// `menu` is the row menu, added to the entry's own context menu.
    pub fn new(model: &RowModel, mode: Mode, value: &str, menu: &gio::Menu, host: Host) -> Self {
        relm4::view! {
            root = gtk::Overlay {
                add_css_class: "property-field",
                set_hexpand: true,

                #[wrap(Some)]
                #[name = "shown"]
                set_child = &LinkText {
                    set_hexpand: true,
                    add_css_class: "property-text",
                },
                #[name = "entry"]
                add_overlay = &gtk::Entry {
                    set_has_frame: false,
                    set_text: value,
                    // The label sizes the field; the entry only fills it.
                    set_width_chars: 1,
                    set_valign: gtk::Align::Start,
                    set_extra_menu: Some(menu),
                    add_css_class: "property-entry",
                },
            }
        }
        entry.update_property(&[gtk::accessible::Property::Label(&model.label)]);
        let label = shown.label();
        label.set_wrap(true);
        label.set_wrap_mode(pango::WrapMode::WordChar);
        let field = Self(Rc::new(FieldState {
            root,
            entry,
            shown,
            base: RefCell::new(value.to_string()),
            mode: Cell::new(mode),
            touched: Cell::new(false),
            programmatic: Cell::new(false),
            index: model.index,
            key: model.key.clone(),
            label: model.label.clone(),
            host,
            links: RefCell::default(),
        }));
        // Only a Text value completes links: not a number, nor a value that
        // doesn't fit its type.
        let weak = Rc::downgrade(&field.0);
        let links = EntryLinks::new(
            &field.0.entry,
            &field.0.root,
            field.0.host.clone(),
            move || weak.upgrade().is_some_and(|st| st.mode.get() == Mode::Text),
            || {},
        );
        field
            .0
            .entry
            .update_relation(&[gtk::accessible::Relation::Controls(&[links
                .list()
                .upcast_ref()])]);
        field
            .0
            .entry
            .update_state(&[gtk::accessible::State::Expanded(Some(false))]);
        *field.0.links.borrow_mut() = Some(links);
        field.connect();
        field.0.show_label();
        field
    }

    fn connect(&self) {
        let st = &self.0;
        let host = st.host.clone();
        st.shown
            .connect_follow(move |link, new_window| host.follow(link, new_window));
        // Weak: these controllers belong to the field's own widgets.
        let weak = Rc::downgrade(st);
        st.entry.connect_changed(move |e| {
            let Some(st) = weak.upgrade() else { return };
            if !st.programmatic.get() {
                st.touched.set(true);
                if let Some(links) = st.links() {
                    links.edited();
                }
            }
            st.show_label();
            if value_for(st.mode.get(), &e.text()).is_some() {
                st.set_invalid(None);
            }
        });
        // A paste keeps to one line. GtkEntry delegates to a GtkText, which
        // is where the signal runs.
        if let Some(delegate) = st.entry.delegate() {
            let weak = Rc::downgrade(st);
            delegate.connect_insert_text(move |ed, text, pos| {
                let by_program = weak.upgrade().is_none_or(|st| st.programmatic.get());
                if !by_program && text.contains(is_line_break) {
                    ed.stop_signal_emission_by_name("insert-text");
                    ed.insert_text(&flatten(text), pos);
                }
            });
        }
        let weak = Rc::downgrade(st);
        st.entry.connect_activate(move |_| {
            if let Some(st) = weak.upgrade() {
                st.commit(Commit::Enter);
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(st);
        keys.connect_key_pressed(move |_, key, _, mods| {
            let Some(st) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            // The link list's keys first (ED-16). Enter on a result writes
            // it; the value commits on the next Enter, as typed text does.
            let links = st.links().map(|l| l.key(key, mods));
            if matches!(links, Some(KeyOutcome::Took | KeyOutcome::Chose)) {
                return glib::Propagation::Stop;
            }
            // Caps Lock and Num Lock don't count as modifiers.
            let plain = !mods.intersects(gtk::accelerator_get_default_mod_mask());
            if key != gdk::Key::Escape || !plain || !st.dirty() {
                return glib::Propagation::Proceed;
            }
            st.restore();
            glib::Propagation::Stop
        });
        st.entry.add_controller(keys);
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(st);
        focus.connect_enter(move |_| {
            if let Some(st) = weak.upgrade() {
                st.root.add_css_class("editing");
                st.show_label();
            }
        });
        let weak = Rc::downgrade(st);
        focus.connect_leave(move |_| {
            let Some(st) = weak.upgrade() else { return };
            st.root.remove_css_class("editing");
            st.show_label();
            // §6.1 G13: an unfocused GtkText draws its selection as a grey box.
            let pos = st.entry.position();
            st.entry.select_region(pos, pos);
            commit_after_focus_change(Rc::downgrade(&st));
        });
        st.entry.add_controller(focus);
        // A long value's later lines are the label's: a click there edits too.
        let click = gtk::GestureClick::new();
        let entry = st.entry.downgrade();
        click.connect_pressed(move |_, _, _, _| {
            if let Some(e) = entry.upgrade() {
                e.grab_focus_without_selecting();
            }
        });
        st.root.add_controller(click);
    }

    pub fn widget(&self) -> &gtk::Overlay {
        &self.0.root
    }

    /// The note's value changed. Text the user is still typing stays.
    pub fn set_value(&self, mode: Mode, value: &str) {
        let st = &self.0;
        let typing = st.dirty();
        *st.base.borrow_mut() = value.to_string();
        st.mode.set(mode);
        if !typing && *st.entry.text() != *value {
            st.show_text(value);
        }
        if *st.entry.text() == *value {
            st.touched.set(false);
        }
        if !st.dirty() {
            st.set_invalid(None);
        }
    }

    pub fn commit(&self, how: Commit) {
        self.0.commit(how);
    }

    pub fn grab(&self) {
        self.0.entry.grab_focus_without_selecting();
    }

    /// LINK-05, THEME-01: restyle the value's links.
    pub fn restyle(&self) {
        if !self.0.editing() && self.0.shown.has_links() {
            let host = self.0.host.clone();
            self.0.shown.restyle(&|t| host.resolves(t));
        }
    }

    pub fn refused(&self) {
        self.0
            .set_invalid(Some(&gettext("This value can’t be written")));
    }
}

/// Focus is moving now, and a commit can rebuild this row: it waits until the
/// change is over, ahead of any input that follows.
fn commit_after_focus_change(field: Weak<FieldState>) {
    glib::idle_add_local_full(glib::Priority::HIGH, move || {
        if let Some(st) = field.upgrade() {
            st.commit(Commit::Leave);
        }
        glib::ControlFlow::Break
    });
}

struct CheckState {
    check: gtk::CheckButton,
    on: Cell<bool>,
    /// The check is being set to the note's value, not clicked.
    programmatic: Cell<bool>,
}

/// A checkbox: a click or Space commits at once.
#[derive(Clone)]
pub struct CheckField(Rc<CheckState>);

impl CheckField {
    pub fn new(model: &RowModel, on: bool, host: Host) -> Self {
        relm4::view! {
            check = gtk::CheckButton {
                set_active: on,
                set_halign: gtk::Align::Start,
                set_valign: gtk::Align::Center,
            }
        }
        check.update_property(&[gtk::accessible::Property::Label(&model.label)]);
        let field = Self(Rc::new(CheckState {
            check,
            on: Cell::new(on),
            programmatic: Cell::new(false),
        }));
        let weak = Rc::downgrade(&field.0);
        let (index, key) = (model.index, model.key.clone());
        field.0.check.connect_toggled(move |c| {
            let Some(st) = weak.upgrade() else { return };
            if st.programmatic.get() {
                return;
            }
            host.edit(PropEdit::Set {
                index,
                key: key.clone(),
                value: NewValue::Bool(c.is_active()),
            });
            // A refused edit has said why: the box shows what the note holds.
            if c.is_active() != st.on.get() {
                st.show(st.on.get());
            }
        });
        field
    }

    pub fn widget(&self) -> &gtk::CheckButton {
        &self.0.check
    }

    pub fn set_value(&self, on: bool) {
        self.0.on.set(on);
        self.0.show(on);
    }

    pub fn grab(&self) {
        self.0.check.grab_focus();
    }
}

impl CheckState {
    fn show(&self, on: bool) {
        self.programmatic.set(true);
        self.check.set_active(on);
        self.programmatic.set(false);
    }
}

mod stop {
    use super::*;

    /// A value with no editor, as a keyboard stop.
    #[derive(Default)]
    pub struct ValueStop;

    #[glib::object_subclass]
    impl ObjectSubclass for ValueStop {
        const NAME: &'static str = "BurrowValueStop";
        type Type = super::ValueStop;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<gtk::BinLayout>();
        }
    }

    impl ObjectImpl for ValueStop {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for ValueStop {
        // Focus lands here, never on what the value is drawn with.
        fn focus(&self, _direction: gtk::DirectionType) -> bool {
            let obj = self.obj();
            !obj.is_focus() && obj.grab_focus()
        }
    }
}

glib::wrapper! {
    /// PROP-01, §20: Tab stops on a value that can't be edited here, which
    /// reads as its key, value and reason, and takes the row menu's keys.
    pub struct ValueStop(ObjectSubclass<stop::ValueStop>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl ValueStop {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Self {
        let stop: Self = glib::Object::builder()
            .property("accessible-role", gtk::AccessibleRole::Group)
            .property("focusable", true)
            .build();
        stop.add_css_class("property-stop");
        child.set_parent(&stop);
        stop
    }
}

/// A row's editor, or the keyboard stop of a value without one.
#[derive(Clone)]
pub enum Editor {
    Field(TextField),
    Check(CheckField),
    Chips(ChipField),
    Date(DateField),
    Stop(ValueStop),
}

impl Editor {
    pub fn commit(&self, how: Commit) {
        match self {
            Editor::Field(f) => f.commit(how),
            Editor::Chips(c) => c.commit(how),
            Editor::Date(d) => d.commit(how),
            _ => {}
        }
    }

    pub fn grab(&self) {
        match self {
            Editor::Field(f) => f.grab(),
            Editor::Check(c) => c.grab(),
            Editor::Chips(c) => c.grab(),
            Editor::Date(d) => d.grab(),
            Editor::Stop(s) => {
                s.grab_focus();
            }
        }
    }
}

/// An entry's error look and its state for assistive technology: invalid,
/// with `reason` as its description; `None` clears both.
pub(super) fn set_entry_invalid(entry: &gtk::Entry, reason: Option<&str>) {
    mark_entry_invalid(entry, reason.is_some());
    entry.update_property(&[gtk::accessible::Property::Description(reason.unwrap_or(""))]);
}

/// The same without a description, for an entry whose reason is shown
/// elsewhere on the page.
pub(super) fn mark_entry_invalid(entry: &gtk::Entry, invalid: bool) {
    let state = if invalid {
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

    #[test]
    fn a_paste_is_flattened_to_one_line() {
        assert_eq!(flatten("one\ntwo"), "one two");
        assert_eq!(flatten("one\r\n\r\ntwo\n"), "one two ");
        assert_eq!(flatten("a\u{2028}b\u{2029}c\u{85}d"), "a b c d");
        assert_eq!(flatten("plain"), "plain");
    }

    #[test]
    fn text_is_taken_as_typed() {
        assert_eq!(
            value_for(Mode::Text, " a b "),
            Some(NewValue::Text(" a b ".into()))
        );
        assert_eq!(
            value_for(Mode::Text, "42"),
            Some(NewValue::Text("42".into()))
        );
        assert_eq!(value_for(Mode::Text, ""), Some(NewValue::Empty));
        assert_eq!(value_for(Mode::Text, "   "), Some(NewValue::Empty));
    }

    #[test]
    fn only_numbers_commit_in_a_number_field() {
        for good in ["3", "-1.5", "1e3", "0x1F", ".inf"] {
            assert_eq!(
                value_for(Mode::Number, good),
                Some(NewValue::Number(good.into())),
                "{good}"
            );
        }
        assert_eq!(
            value_for(Mode::Number, " 7 "),
            Some(NewValue::Number("7".into()))
        );
        assert_eq!(value_for(Mode::Number, ""), Some(NewValue::Empty));
        for bad in ["abc", "1,5", "1e", "-", "12 apples"] {
            assert_eq!(value_for(Mode::Number, bad), None, "{bad}");
        }
    }

    #[test]
    fn raw_text_is_read_as_the_file_would() {
        assert_eq!(value_for(Mode::Raw, "true"), Some(NewValue::Bool(true)));
        assert_eq!(value_for(Mode::Raw, "false"), Some(NewValue::Bool(false)));
        assert_eq!(
            value_for(Mode::Raw, "12"),
            Some(NewValue::Number("12".into()))
        );
        assert_eq!(
            value_for(Mode::Raw, " soon "),
            Some(NewValue::Text("soon".into()))
        );
        assert_eq!(value_for(Mode::Raw, ""), Some(NewValue::Empty));
        // Quotes are the file's, not part of the value.
        assert_eq!(
            value_for(Mode::Raw, "\"later on\""),
            Some(NewValue::Text("later on".into()))
        );
        assert_eq!(
            value_for(Mode::Raw, "'it''s'"),
            Some(NewValue::Text("it's".into()))
        );
        assert_eq!(
            value_for(Mode::Raw, "[a, b]"),
            Some(NewValue::List(vec!["a".into(), "b".into()]))
        );
        // What YAML would read differently stays the text that was typed.
        assert_eq!(
            value_for(Mode::Raw, "soon # maybe"),
            Some(NewValue::Text("soon # maybe".into()))
        );
        assert_eq!(
            value_for(Mode::Raw, "a: b"),
            Some(NewValue::Text("a: b".into()))
        );
        assert_eq!(
            value_for(Mode::Raw, "[broken"),
            Some(NewValue::Text("[broken".into()))
        );
    }

    #[test]
    fn a_committed_field_shows_what_was_written() {
        assert_eq!(committed_text(Mode::Number, " 7 "), "7");
        assert_eq!(committed_text(Mode::Raw, " soon "), "soon");
        assert_eq!(committed_text(Mode::Text, " a "), " a ");
        assert_eq!(committed_text(Mode::Text, "   "), "");
    }

    fn model(ty: PropType, state: RowState) -> RowModel {
        RowModel {
            index: 0,
            key: "k".into(),
            label: "K".into(),
            ty,
            state,
        }
    }

    #[test]
    fn each_row_gets_the_editor_of_its_type() {
        let kind = |ty, shown| editor_kind(&model(ty, RowState::Value(shown)));
        assert_eq!(
            kind(PropType::Text, Shown::Text("a".into())),
            EditorKind::Field(Mode::Text, "a".into())
        );
        assert_eq!(
            kind(PropType::Number, Shown::Number("1".into())),
            EditorKind::Field(Mode::Number, "1".into())
        );
        assert_eq!(
            kind(PropType::Checkbox, Shown::Check(true)),
            EditorKind::Check(true)
        );
        // Empty rows are empty fields of their type.
        assert_eq!(
            kind(PropType::Text, Shown::Empty),
            EditorKind::Field(Mode::Text, String::new())
        );
        assert_eq!(
            kind(PropType::Number, Shown::Empty),
            EditorKind::Field(Mode::Number, String::new())
        );
        assert_eq!(
            kind(PropType::Checkbox, Shown::Empty),
            EditorKind::Check(false)
        );
        // Lists are chips, and an empty list is a list with no chips.
        assert_eq!(
            kind(PropType::List, Shown::Chips(vec!["a".into()])),
            EditorKind::Chips(vec!["a".into()])
        );
        for ty in [PropType::List, PropType::Tags, PropType::Aliases] {
            assert_eq!(kind(ty, Shown::Empty), EditorKind::Chips(Vec::new()));
        }
        // Dates get the picker, and an empty date an empty picker.
        let date = |time, value: &str| EditorKind::Date {
            time,
            value: value.into(),
        };
        assert_eq!(kind(PropType::Date, Shown::Empty), date(false, ""));
        assert_eq!(kind(PropType::DateTime, Shown::Empty), date(true, ""));
        assert_eq!(
            kind(PropType::Date, Shown::Date("2026-11-14".into())),
            date(false, "2026-11-14")
        );
        assert_eq!(
            kind(
                PropType::DateTime,
                Shown::DateTime("2026-11-14T09:30:15".into())
            ),
            date(true, "2026-11-14T09:30:15")
        );
    }

    #[test]
    fn a_mismatch_is_raw_text_unless_it_is_a_list() {
        let mismatch = |editable| {
            model(
                PropType::Number,
                RowState::Mismatch {
                    raw: "soon".into(),
                    expected: PropType::Number,
                    editable,
                },
            )
        };
        assert_eq!(
            editor_kind(&mismatch(true)),
            EditorKind::Field(Mode::Raw, "soon".into())
        );
        assert_eq!(editor_kind(&mismatch(false)), EditorKind::None);
    }

    #[test]
    fn read_only_values_get_no_editor() {
        let m = model(PropType::Text, RowState::ReadOnly { raw: "x".into() });
        assert_eq!(editor_kind(&m), EditorKind::None);
    }
}
