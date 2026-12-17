//! The chip editor of a List, Tags or Aliases value (PROP-02, board A1):
//! each item is a chip, and an entry after the last chip adds items, with
//! suggestions from the vault (§20). Every add or remove is one
//! `PropEdit::Set` with the whole new list, so one undo step; the core keeps
//! the list's flow or block style (PROP-05).
//!
//! The keyboard model is GtkEntry's own neighbourhood, as in GNOME's tag
//! and recipient entries: the row is one Tab stop, the entry. Left at the
//! entry's start, or Backspace in the empty entry, moves to the last chip;
//! Left and Right move between chips and back to the entry; Backspace or
//! Delete on a chip removes it. Tab and Shift+Tab leave the row.
//!
//! A tag chip opens the tag filter (NAV-06, §20): a click on its name, or
//! Enter while it has focus. A click beside the name selects the chip.

use super::display::{RowModel, ValueLink};
use super::editors::{Commit, flatten};
use super::link_entry::{EntryLinks, KeyOutcome};
use super::links::LinkText;
use super::suggest::{MAX_SUGGESTIONS, SuggestList, Take, rank};
use super::{Host, PropEdit};
use crate::entry::{mark_entry_invalid, set_entry_invalid};
use crate::i18n::{gettext, gettext_f};
use burrow_core::frontmatter::PropType;
use burrow_core::frontmatter::edit::is_line_break;
use relm4::adw;
use relm4::gtk::{self, gdk, gio, glib, pango, prelude::*, subclass::prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// How long a chip is marked when the same item is typed again.
const FLASH: Duration = Duration::from_millis(700);

/// The entry's width in characters at rest after chips, and while typing
/// or in an empty list.
const ENTRY_REST: i32 = 3;
const ENTRY_WIDE: i32 = 12;

/// An item as it is stored: trimmed, and a tag without its `#` (PROP-02).
/// `None` if nothing is left.
pub fn clean_item(text: &str, tags: bool) -> Option<String> {
    let text = text.trim();
    let text = if tags {
        text.trim_start_matches('#').trim()
    } else {
        text
    };
    (!text.is_empty()).then(|| text.to_string())
}

/// Whether two items are the same: tags compare without `#` and without
/// case, as the tag index does (LINK-04); other items exactly.
pub fn same_item(tags: bool, a: &str, b: &str) -> bool {
    if tags {
        let key = |s: &str| burrow_core::title::fold(s.trim().trim_start_matches('#'));
        key(a) == key(b)
    } else {
        a.trim() == b.trim()
    }
}

/// What a chip shows: a tag without its `#` (A1).
pub fn chip_text(item: &str, tags: bool) -> &str {
    if tags {
        item.trim_start_matches('#')
    } else {
        item
    }
}

/// What ends an item: a comma or a line break, and in `tags` any space too,
/// since a tag can't hold one (§20).
fn is_separator(c: char, tags: bool) -> bool {
    c == ',' || is_line_break(c) || (tags && c.is_whitespace())
}

/// Typed text cut at separators that aren't inside a `[[…]]`: the finished
/// pieces, and the text after the last cut (still being typed).
pub fn split_typed(text: &str, tags: bool) -> (Vec<String>, String) {
    let mut done = Vec::new();
    let mut piece = String::new();
    let mut depth = 0usize;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '[' if chars.peek() == Some(&'[') => {
                chars.next();
                depth += 1;
                piece.push_str("[[");
            }
            ']' if depth > 0 && chars.peek() == Some(&']') => {
                chars.next();
                depth -= 1;
                piece.push_str("]]");
            }
            c if depth == 0 && is_separator(c, tags) => {
                done.push(std::mem::take(&mut piece));
            }
            c => piece.push(c),
        }
    }
    (done, piece)
}

/// The items typed text adds, cut at separators.
pub fn typed_items(text: &str, tags: bool) -> Vec<String> {
    let (mut pieces, rest) = split_typed(text, tags);
    pieces.push(rest);
    pieces
        .iter()
        .filter_map(|p| clean_item(&flatten(p), tags))
        .collect()
}

/// Whether some typed tag has no name the tag index would read (an
/// all-digit one): it would be written and never shown.
fn has_no_tag_name(typed: &[String], tags: bool) -> bool {
    tags && typed
        .iter()
        .any(|t| burrow_core::tags::tag_names([t.as_str()]).is_empty())
}

/// The list after adding `typed` to `items`. An item that is there already
/// is left out quietly: `duplicate` is the first such item's index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub items: Vec<String>,
    pub duplicate: Option<usize>,
}

pub fn add_items(items: &[String], typed: &[String], tags: bool) -> Added {
    let mut out = items.to_vec();
    let mut duplicate = None;
    for t in typed {
        match out.iter().position(|i| same_item(tags, i, t)) {
            Some(at) => {
                if duplicate.is_none() && at < items.len() {
                    duplicate = Some(at);
                }
            }
            None => out.push(t.clone()),
        }
    }
    Added {
        items: out,
        duplicate,
    }
}

mod chip {
    use super::*;

    #[derive(Default)]
    pub struct Chip {
        pub text: RefCell<Option<LinkText>>,
        pub remove: RefCell<Option<gtk::Button>>,
        pub hovered: Cell<bool>,
        pub focused: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Chip {
        const NAME: &'static str = "BurrowChip";
        type Type = super::Chip;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_layout_manager_type::<gtk::BoxLayout>();
        }
    }

    impl ObjectImpl for Chip {
        fn dispose(&self) {
            self.text.take();
            self.remove.take();
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Chip {
        // Not a Tab stop: the row's one stop is its entry. The arrow keys
        // and Backspace reach the chips (see the module comment).
        fn focus(&self, _direction: gtk::DirectionType) -> bool {
            false
        }
    }
}

glib::wrapper! {
    /// One item of a list, with its remove button.
    pub struct Chip(ObjectSubclass<chip::Chip>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Chip {
    /// A chip showing `shown`. A tag chip (`tag`) shows its name as plain
    /// text: a tag is a name, not a link.
    fn new(shown: &str, resolves: &dyn Fn(&str) -> bool, tag: bool) -> Self {
        let chip: Self = glib::Object::builder()
            .property("accessible-role", gtk::AccessibleRole::ListItem)
            .property("focusable", true)
            .build();
        chip.add_css_class("property-chip");
        let text = LinkText::new();
        let label = text.label();
        label.set_ellipsize(pango::EllipsizeMode::End);
        if tag {
            text.set_plain(shown);
        } else {
            text.set_value(shown, resolves);
        }
        text.set_parent(&chip);
        // Outside `view!`: xgettext skips a macro called by its path (§15).
        let remove_label = gettext_f("Remove “{item}”", &[("item", &label.label())]);
        relm4::view! {
            remove = gtk::Button {
                set_icon_name: "window-close-symbolic",
                set_focusable: false,
                set_visible: false,
                set_valign: gtk::Align::Center,
                add_css_class: "flat",
                add_css_class: "circular",
                add_css_class: "chip-remove",
                update_property: &[gtk::accessible::Property::Label(&remove_label)],
            }
        }
        remove.set_parent(&chip);
        // What the chip's keys do, since a list item doesn't say.
        let keys = if tag {
            gettext("Tag. Press Enter to show its notes, or Delete to remove it.")
        } else if text.has_links() {
            gettext("Link. Press Enter to open it, or Delete to remove it.")
        } else {
            gettext("Press Delete to remove it.")
        };
        chip.update_property(&[
            gtk::accessible::Property::Label(&label.label()),
            gtk::accessible::Property::Description(&keys),
        ]);
        *chip.imp().text.borrow_mut() = Some(text);
        *chip.imp().remove.borrow_mut() = Some(remove);
        // The remove button shows on hover and on keyboard focus.
        let motion = gtk::EventControllerMotion::new();
        motion.connect_enter(|m, _, _| {
            if let Some(c) = m.widget().and_downcast::<Chip>() {
                c.imp().hovered.set(true);
                c.sync_remove();
            }
        });
        motion.connect_leave(|m| {
            if let Some(c) = m.widget().and_downcast::<Chip>() {
                c.imp().hovered.set(false);
                c.sync_remove();
            }
        });
        chip.add_controller(motion);
        let focus = gtk::EventControllerFocus::new();
        for (focused, signal) in [(true, "enter"), (false, "leave")] {
            focus.connect_local(signal, false, move |args| {
                let f = args[0].get::<gtk::EventControllerFocus>().ok()?;
                if let Some(c) = f.widget().and_downcast::<Chip>() {
                    c.imp().focused.set(focused);
                    c.sync_remove();
                }
                None
            });
        }
        chip.add_controller(focus);
        // A click beside a link selects the chip.
        let click = gtk::GestureClick::new();
        click.connect_pressed(|g, _, x, y| {
            let Some(c) = g.widget().and_downcast::<Chip>() else {
                return;
            };
            // The remove button takes its own clicks.
            let button = c.remove_button();
            let on_button = c
                .pick(x, y, gtk::PickFlags::DEFAULT)
                .is_some_and(|w| w == button || w.is_ancestor(&button));
            if on_button {
                return;
            }
            // Not on to the row, whose click starts typing in the entry.
            g.set_state(gtk::EventSequenceState::Claimed);
            c.grab_focus();
        });
        chip.add_controller(click);
        chip
    }

    fn sync_remove(&self) {
        let show = self.imp().hovered.get() || self.imp().focused.get();
        if let Some(b) = self.imp().remove.borrow().as_ref() {
            b.set_visible(show);
        }
    }

    fn text(&self) -> LinkText {
        self.imp().text.borrow().clone().expect("built in new")
    }

    fn remove_button(&self) -> gtk::Button {
        self.imp().remove.borrow().clone().expect("built in new")
    }

    /// Mark the chip for a moment: the item typed is this one.
    fn flash(&self) {
        self.add_css_class("flash");
        let weak = self.downgrade();
        glib::timeout_add_local_once(FLASH, move || {
            if let Some(c) = weak.upgrade() {
                c.remove_css_class("flash");
            }
        });
    }
}

/// A key's values across the vault, with how many notes use each.
type Values = Vec<(String, usize)>;

struct ChipState {
    root: gtk::Box,
    wrap: adw::WrapBox,
    entry: gtk::Entry,
    suggest: SuggestList,
    chips: RefCell<Vec<Chip>>,
    /// The items the note holds, as written.
    items: RefCell<Vec<String>>,
    tags: bool,
    /// The vault's values for the key, asked once per visit to the row:
    /// the index walks every note to answer.
    values: RefCell<Option<Rc<Values>>>,
    /// The user has typed since the program last set the text.
    touched: Cell<bool>,
    /// An input method is composing text in the entry.
    preedit: Cell<bool>,
    ty: PropType,
    programmatic: Cell<bool>,
    index: usize,
    key: String,
    host: Host,
    /// ED-16: `[[` in a List's entry completes a link. Set once the field
    /// is built.
    links: RefCell<Option<EntryLinks>>,
}

impl Drop for ChipState {
    fn drop(&mut self) {
        // A popover can't outlive the widget it is parented to.
        if self.suggest.popover.parent().is_some() {
            self.suggest.popover.unparent();
        }
    }
}

impl ChipState {
    fn set_text(&self, text: &str) {
        self.programmatic.set(true);
        self.entry.set_text(text);
        self.entry.set_position(-1);
        self.programmatic.set(false);
        self.touched.set(false);
    }

    /// Send the list as `items` (one undo step), against the list the row
    /// shows (a list that changed meanwhile refuses the edit as stale).
    /// True if the note now holds `items`: the edit goes into the buffer and
    /// is parsed back into this row before `edit` returns.
    fn send(&self, items: Vec<String>) -> bool {
        let base = self.items.borrow().clone();
        if base == items {
            return true;
        }
        self.host.edit(PropEdit::SetList {
            index: self.index,
            key: self.key.clone(),
            ty: self.ty,
            base,
            items: items.clone(),
        });
        // A tag item typed with a space reads back as the names the index
        // derives from it.
        let held = if self.tags {
            burrow_core::tags::tag_names(items.iter().map(String::as_str))
        } else {
            items
        };
        *self.items.borrow() == held
    }

    /// The add couldn't go in: the entry keeps the text and says so.
    fn refused(&self) {
        mark_entry_invalid(&self.entry, true);
    }

    fn clear_refused(&self) {
        set_entry_invalid(&self.entry, None);
    }

    /// Add what is typed. True if it went in, and the entry is cleared.
    /// An item that is there already refuses the add (§20): the text stays,
    /// the existing chip is highlighted and a screen reader hears why.
    fn add(&self, typed: &[String]) -> bool {
        if has_no_tag_name(typed, self.tags) {
            // The tag index never lists a tag made only of digits, so the
            // chip would never show: nothing is written.
            let why = gettext("A tag needs at least one letter");
            set_entry_invalid(&self.entry, Some(&why));
            self.entry
                .announce(&why, gtk::AccessibleAnnouncementPriority::Medium);
            return false;
        }
        let added = add_items(&self.items.borrow(), typed, self.tags);
        if let Some(at) = added.duplicate {
            let chip = self.chips.borrow().get(at).cloned();
            if let Some(chip) = chip {
                chip.flash();
                let item = chip.text().label().label();
                self.entry.announce(
                    &gettext_f("“{item}” is already in the list", &[("item", &item)]),
                    gtk::AccessibleAnnouncementPriority::Medium,
                );
            }
            return false;
        }
        if !self.send(added.items) {
            // Refused: a toast has said why.
            self.refused();
            return false;
        }
        self.suggest.close();
        self.set_text("");
        true
    }

    fn remove(&self, at: usize) {
        let mut items = self.items.borrow().clone();
        if at < items.len() {
            items.remove(at);
            self.send(items);
        }
    }

    /// Enter, a choice, or focus leaving: add what is typed.
    fn commit(&self, how: Commit) {
        if how == Commit::Leave {
            self.suggest.close();
        }
        if !self.touched.get() {
            return;
        }
        let typed = typed_items(&self.entry.text(), self.tags);
        if typed.is_empty() {
            if how == Commit::Leave {
                self.set_text("");
            }
            return;
        }
        self.add(&typed);
    }

    fn links(&self) -> Option<EntryLinks> {
        self.links.borrow().clone()
    }

    /// The suggestions for what is typed. None before the index is ready.
    /// Inside a `[[…` the link list shows instead (ED-16).
    fn update_suggestions(&self) {
        if let Some(links) = self.links() {
            links.edited();
            if links.in_link() {
                self.suggest.close();
                return;
            }
        }
        let cached = self.values.borrow().clone();
        let values = match cached {
            Some(v) => v,
            None => {
                let Some(v) = self.host.values(&self.key) else {
                    self.suggest.close();
                    return;
                };
                let v = Rc::new(v);
                *self.values.borrow_mut() = Some(v.clone());
                v
            }
        };
        let found = rank(
            &values,
            &self.entry.text(),
            self.tags,
            &self.items.borrow(),
            MAX_SUGGESTIONS,
        );
        if !found.is_empty() {
            self.point_suggestions();
        }
        self.suggest.show(found);
    }

    fn point_suggestions(&self) {
        if let Some(b) = self.entry.compute_bounds(&self.root) {
            crate::popover_anchor::point_plain(
                &self.suggest.popover,
                &gdk::Rectangle::new(b.x() as i32, b.y() as i32, 1, b.height() as i32),
            );
        }
    }

    fn take_suggestion(&self, value: Option<String>) {
        if let Some(value) = value {
            // A suggestion taken replaces what was typed, even if refused.
            self.set_text(&value);
            self.touched.set(true);
            self.add(&[value]);
        }
    }

    fn focus_chip(&self, at: usize) {
        let chip = self.chips.borrow().get(at).cloned();
        if let Some(c) = chip {
            c.grab_focus();
        }
    }

    fn chip_index(&self, chip: &Chip) -> Option<usize> {
        self.chips.borrow().iter().position(|c| c == chip)
    }

    fn sync_width(&self) {
        let wide = self.items.borrow().is_empty() || focus_within(&self.root);
        self.entry
            .set_width_chars(if wide { ENTRY_WIDE } else { ENTRY_REST });
    }

    /// The chips for `items`, before the entry. A chip with focus hands it
    /// to the entry.
    fn build_chips(self: &Rc<Self>) {
        let had_focus = self.chips.borrow().iter().any(|c| c.is_focus());
        for chip in self.chips.take() {
            self.wrap.remove(&chip);
        }
        let host = self.host.clone();
        let resolves = |t: &str| host.resolves(t);
        let items = self.items.borrow().clone();
        let mut chips = Vec::with_capacity(items.len());
        for item in &items {
            let shown = chip_text(item, self.tags);
            let chip = Chip::new(shown, &resolves, self.tags);
            self.wrap.insert_child_after(&chip, chips.last());
            self.connect_chip(&chip, shown);
            chips.push(chip);
        }
        *self.chips.borrow_mut() = chips;
        self.sync_width();
        if had_focus {
            self.entry.grab_focus_without_selecting();
        }
    }

    /// `shown` is the chip's text: for a tag chip, the tag.
    fn connect_chip(self: &Rc<Self>, chip: &Chip, shown: &str) {
        let weak = Rc::downgrade(self);
        chip.remove_button().connect_clicked(move |b| {
            let Some(st) = weak.upgrade() else { return };
            let chip = b.parent().and_downcast::<Chip>();
            if let Some(at) = chip.and_then(|c| st.chip_index(&c)) {
                st.remove(at);
            }
        });
        let host = self.host.clone();
        if self.tags {
            let tag = shown.to_string();
            chip.text().connect_text_click(move || host.tag(&tag));
        } else {
            chip.text().connect_follow(move |link, new_window| {
                host.follow(link, new_window);
            });
        }
        let tag = self.tags.then(|| shown.to_string());
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |ctl, key, _, mods| {
            let (Some(st), Some(chip)) = (weak.upgrade(), ctl.widget().and_downcast::<Chip>())
            else {
                return glib::Propagation::Proceed;
            };
            // Caps Lock and Num Lock don't count as modifiers.
            let mods = mods & gtk::accelerator_get_default_mod_mask();
            if !mods.is_empty() && mods != gdk::ModifierType::CONTROL_MASK {
                return glib::Propagation::Proceed;
            }
            let Some(at) = st.chip_index(&chip) else {
                return glib::Propagation::Proceed;
            };
            let ctrl = mods == gdk::ModifierType::CONTROL_MASK;
            match key {
                gdk::Key::BackSpace | gdk::Key::Delete | gdk::Key::KP_Delete if !ctrl => {
                    st.entry.grab_focus_without_selecting();
                    st.remove(at);
                }
                gdk::Key::Left | gdk::Key::KP_Left if !ctrl => {
                    st.focus_chip(at.saturating_sub(1));
                }
                gdk::Key::Right | gdk::Key::KP_Right if !ctrl => {
                    if at + 1 < st.chips.borrow().len() {
                        st.focus_chip(at + 1);
                    } else {
                        st.entry.grab_focus_without_selecting();
                    }
                }
                gdk::Key::Escape if !ctrl => {
                    st.entry.grab_focus_without_selecting();
                }
                // NAV-06 (§20): Enter on a tag chip opens the tag filter.
                gdk::Key::Return | gdk::Key::KP_Enter if tag.is_some() => {
                    st.host.tag(tag.as_deref().unwrap_or_default());
                }
                // ED-10's keyboard follow, for a chip that is a link.
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    let link: Option<ValueLink> = chip.text().first_link();
                    match link {
                        Some(link) => st.host.follow(&link, ctrl),
                        None => return glib::Propagation::Proceed,
                    }
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        chip.add_controller(keys);
    }

    /// The entry's keys, ahead of the entry: the suggestion list's, and the
    /// moves onto the chips.
    fn key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        // The link list's keys first (ED-16). Enter on a result writes the
        // link, and the item goes in as typed text does.
        match self.links().map(|l| l.key(key, mods)) {
            Some(KeyOutcome::Took) => return true,
            Some(KeyOutcome::Chose) => {
                self.commit(Commit::Enter);
                return true;
            }
            _ => {}
        }
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        // An input method composing text owns the keys until it commits:
        // the preedit isn't in the entry's text, so it would look empty
        // (as in `editor/complete.rs`).
        if !mods.is_empty() || self.preedit.get() {
            return false;
        }
        let empty = self.entry.text().is_empty();
        if self.suggest.is_open() {
            match key {
                gdk::Key::Up | gdk::Key::KP_Up => self.suggest.step(-1),
                gdk::Key::Down | gdk::Key::KP_Down => self.suggest.step(1),
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => {
                    // §20: Enter takes a suggestion only if the user arrowed
                    // to it; otherwise it adds the text as typed.
                    match self.suggest.take(Take::Enter) {
                        Some(v) => self.take_suggestion(Some(v)),
                        None => {
                            self.suggest.close();
                            self.commit(Commit::Enter);
                        }
                    }
                }
                gdk::Key::Tab => self.take_suggestion(self.suggest.take(Take::Tab)),
                gdk::Key::Escape => self.suggest.close(),
                _ => return false,
            }
            return true;
        }
        let at_start = self.entry.position() == 0 && self.entry.selection_bounds().is_none();
        let last = self.chips.borrow().len().checked_sub(1);
        match (key, last) {
            (gdk::Key::Down | gdk::Key::KP_Down, _) => {
                self.update_suggestions();
                true
            }
            (gdk::Key::BackSpace, Some(last)) if empty => {
                self.focus_chip(last);
                true
            }
            (gdk::Key::Left | gdk::Key::KP_Left, Some(last)) if at_start => {
                self.focus_chip(last);
                true
            }
            (gdk::Key::Escape, _) if !empty && self.touched.get() => {
                self.set_text("");
                true
            }
            // Enter adds what is typed. Handled here rather than left to
            // the entry's `activate`, so nothing between the key and the
            // entry (an input method) can swallow it.
            (gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter, _) => {
                self.commit(Commit::Enter);
                true
            }
            _ => false,
        }
    }
}

/// A list's chips and the entry that adds to them.
#[derive(Clone)]
pub struct ChipField(Rc<ChipState>);

impl ChipField {
    /// `menu` is the row menu, added to the entry's own context menu.
    pub fn new(model: &RowModel, items: &[String], menu: &gio::Menu, host: Host) -> Self {
        relm4::view! {
            root = gtk::Box {
                add_css_class: "property-chip-field",
                set_hexpand: true,

                #[name = "wrap"]
                adw::WrapBox::builder().accessible_role(gtk::AccessibleRole::List).build() {
                    set_child_spacing: 6,
                    set_line_spacing: 6,
                    set_hexpand: true,
                    add_css_class: "property-chips",

                    #[name = "entry"]
                    gtk::Entry {
                        set_has_frame: false,
                        set_width_chars: ENTRY_REST,
                        set_valign: gtk::Align::Center,
                        set_extra_menu: Some(menu),
                        add_css_class: "chip-entry",
                    },
                },
            }
        }
        entry.update_property(&[gtk::accessible::Property::Label(&model.label)]);
        let suggest = SuggestList::new();
        suggest.popover.set_parent(&root);
        let field = Self(Rc::new(ChipState {
            root,
            wrap,
            entry,
            suggest,
            chips: RefCell::default(),
            items: RefCell::new(items.to_vec()),
            values: RefCell::default(),
            tags: model.ty == PropType::Tags,
            touched: Cell::new(false),
            preedit: Cell::new(false),
            ty: model.ty,
            programmatic: Cell::new(false),
            index: model.index,
            key: model.key.clone(),
            host,
            links: RefCell::default(),
        }));
        // A List's items can be links; tags and aliases are names, not links.
        if model.ty == PropType::List {
            let weak = Rc::downgrade(&field.0);
            let links = EntryLinks::new(
                &field.0.entry,
                &field.0.root,
                field.0.host.clone(),
                || true,
                move || {
                    if let Some(st) = weak.upgrade() {
                        st.commit(Commit::Enter);
                    }
                },
            );
            *field.0.links.borrow_mut() = Some(links);
        }
        field.0.build_chips();
        field.connect();
        field
    }

    fn connect(&self) {
        let st = &self.0;
        let weak = Rc::downgrade(st);
        st.entry.connect_changed(move |_| {
            let Some(st) = weak.upgrade() else { return };
            if !st.programmatic.get() {
                st.touched.set(true);
                st.clear_refused();
                // Typing opens the suggestions (§20).
                st.update_suggestions();
            }
        });
        // A comma or a line break ends an item (a space too in `tags`),
        // unless it is inside a `[[…]]`. GtkEntry delegates to a GtkText,
        // which is where the signals run.
        if let Some(delegate) = st.entry.delegate() {
            let weak = Rc::downgrade(st);
            delegate.connect_insert_text(move |ed, text, pos| {
                let Some(st) = weak.upgrade() else { return };
                let tags = st.tags;
                if st.programmatic.get() || !text.contains(|c| is_separator(c, tags)) {
                    return;
                }
                let now = st.entry.text().to_string();
                let at = now
                    .char_indices()
                    .nth(*pos as usize)
                    .map_or(now.len(), |(i, _)| i);
                let full = format!("{}{text}{}", &now[..at], &now[at..]);
                let (done, rest) = split_typed(&full, tags);
                ed.stop_signal_emission_by_name("insert-text");
                // The text goes in as typed text, through this handler's
                // emission again: marked, so it isn't cut again (an
                // unmarked insert recursed until the stack overflowed).
                let insert_as_typed = |text: &str, pos: &mut i32| {
                    st.programmatic.set(true);
                    ed.insert_text(text, pos);
                    st.programmatic.set(false);
                    // What `changed` does for typed text, which it skipped.
                    st.touched.set(true);
                    st.update_suggestions();
                };
                if done.is_empty() {
                    // Inside a link: one line, as a text field takes it.
                    st.clear_refused();
                    insert_as_typed(&flatten(text), pos);
                    return;
                }
                let typed: Vec<String> = (done.iter())
                    .filter_map(|p| clean_item(&flatten(p), tags))
                    .collect();
                if !typed.is_empty() && !st.add(&typed) {
                    // Refused (§20): the typed text stays. A single typed
                    // separator isn't inserted; a paste goes in as text.
                    if text.chars().count() > 1 {
                        insert_as_typed(&flatten(text), pos);
                    }
                    return;
                }
                let rest = flatten(&rest);
                let rest = rest.trim_start();
                st.set_text(rest);
                st.touched.set(!rest.is_empty());
                if !rest.is_empty() {
                    st.update_suggestions();
                }
            });
            // GtkText reports an input method's composition.
            if let Ok(text) = delegate.downcast::<gtk::Text>() {
                let weak = Rc::downgrade(st);
                text.connect_preedit_changed(move |_, preedit| {
                    if let Some(st) = weak.upgrade() {
                        st.preedit.set(!preedit.is_empty());
                    }
                });
            }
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
        keys.connect_key_pressed(move |_, key, _, mods| match weak.upgrade() {
            Some(st) if st.key(key, mods) => glib::Propagation::Stop,
            _ => glib::Propagation::Proceed,
        });
        st.entry.add_controller(keys);
        // A click on a suggestion takes it.
        let weak = Rc::downgrade(st);
        st.suggest.list().connect_row_activated(move |_, row| {
            if let Some(st) = weak.upgrade() {
                st.take_suggestion(st.suggest.value_at(row.index()));
                st.entry.grab_focus_without_selecting();
            }
        });
        // Focus stays in the entry, so the choice is announced (ED-16).
        let weak = Rc::downgrade(st);
        st.suggest.list().connect_row_selected(move |_, row| {
            let (Some(st), Some(row)) = (weak.upgrade(), row) else {
                return;
            };
            if let Some(v) = st.suggest.value_at(row.index()) {
                st.suggest
                    .popover
                    .announce(&v, gtk::AccessibleAnnouncementPriority::Medium);
            }
        });
        // Accessibility: the entry says it has a list open, and which.
        let link_list = st.links().map(|l| l.list());
        let mut lists: Vec<&gtk::Accessible> = vec![st.suggest.list().upcast_ref()];
        lists.extend(
            link_list
                .as_ref()
                .map(|l| l.upcast_ref::<gtk::Accessible>()),
        );
        st.entry
            .update_relation(&[gtk::accessible::Relation::Controls(&lists)]);
        st.entry
            .update_state(&[gtk::accessible::State::Expanded(Some(false))]);
        for (signal, open) in [("map", true), ("unmap", false)] {
            let entry = st.entry.downgrade();
            st.suggest.popover.connect_local(signal, false, move |_| {
                if let Some(e) = entry.upgrade() {
                    e.update_state(&[gtk::accessible::State::Expanded(Some(open))]);
                }
                None
            });
        }
        // Focus leaving the row adds what was typed; moving between the
        // chips and the entry doesn't.
        let focus = gtk::EventControllerFocus::new();
        let weak = Rc::downgrade(st);
        focus.connect_enter(move |_| {
            if let Some(st) = weak.upgrade() {
                st.root.add_css_class("editing");
                st.sync_width();
            }
        });
        let weak = Rc::downgrade(st);
        focus.connect_leave(move |_| {
            let Some(st) = weak.upgrade() else { return };
            st.root.remove_css_class("editing");
            st.suggest.close();
            st.values.take();
            // §6.1 G13: an unfocused GtkText draws its selection as a grey box.
            let pos = st.entry.position();
            st.entry.select_region(pos, pos);
            commit_after_focus_change(Rc::downgrade(&st));
        });
        st.root.add_controller(focus);
        // A click on the empty part of the value column starts typing.
        let click = gtk::GestureClick::new();
        let entry = st.entry.downgrade();
        click.connect_pressed(move |_, _, _, _| {
            if let Some(e) = entry.upgrade()
                && !focus_within(&e)
            {
                e.grab_focus_without_selecting();
            }
        });
        st.wrap.add_controller(click);
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.0.root
    }

    /// The note's list changed: the chips follow. Text being typed stays.
    pub fn set_items(&self, items: &[String]) {
        if *self.0.items.borrow() == items {
            return;
        }
        *self.0.items.borrow_mut() = items.to_vec();
        self.0.build_chips();
    }

    pub fn commit(&self, how: Commit) {
        self.0.commit(how);
    }

    pub fn grab(&self) {
        self.0.entry.grab_focus_without_selecting();
    }

    /// LINK-05, THEME-01: restyle the chips' links.
    pub fn restyle(&self) {
        let host = self.0.host.clone();
        // Cloned out: no borrow is held across GTK calls or the lookup.
        let chips = self.0.chips.borrow().clone();
        for chip in chips {
            chip.text().restyle(&|t| host.resolves(t));
        }
    }

    /// The add couldn't be written: the entry says so and keeps the text.
    pub fn refused(&self) {
        self.0.refused();
    }
}

fn focus_within(w: &impl IsA<gtk::Widget>) -> bool {
    w.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN)
}

/// Focus is moving now, and a commit changes the row: it waits until the
/// change is over, ahead of any input that follows.
fn commit_after_focus_change(field: Weak<ChipState>) {
    glib::idle_add_local_full(glib::Priority::HIGH, move || {
        if let Some(st) = field.upgrade()
            && !focus_within(&st.root)
        {
            st.sync_width();
            st.commit(Commit::Leave);
        }
        glib::ControlFlow::Break
    });
}

/// Chips for a list on a note that can't be edited: links still open, and
/// a tag chip's name opens the tag filter (NAV-06).
pub fn display_chips(items: &[String], tags: bool, host: &Host) -> adw::WrapBox {
    relm4::view! {
        wrap = adw::WrapBox {
            set_child_spacing: 6,
            set_line_spacing: 6,
            set_hexpand: true,
            add_css_class: "property-chips",
        }
    }
    let resolves = |t: &str| host.resolves(t);
    for item in items {
        let text = LinkText::new();
        text.label().set_ellipsize(pango::EllipsizeMode::End);
        let shown = chip_text(item, tags);
        text.add_css_class("property-chip");
        let h = host.clone();
        if tags {
            text.set_plain(shown);
            let tag = shown.to_string();
            text.connect_text_click(move || h.tag(&tag));
        } else {
            text.set_value(shown, &resolves);
            text.connect_follow(move |link, new_window| h.follow(link, new_window));
        }
        wrap.append(&text);
    }
    wrap
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn typed_text_is_cut_at_commas_and_line_breaks() {
        assert_eq!(typed_items("a, b,,c ", false), s(&["a", "b", "c"]));
        assert_eq!(
            typed_items("one\ntwo\r\nthree", false),
            s(&["one", "two", "three"])
        );
        assert_eq!(typed_items("  ", false), s(&[]));
        assert_eq!(typed_items("Power supply", false), s(&["Power supply"]));
    }

    #[test]
    fn a_comma_inside_a_link_is_part_of_it() {
        assert_eq!(
            typed_items("[[Salt, pepper]], x", false),
            s(&["[[Salt, pepper]]", "x"])
        );
        assert_eq!(
            split_typed("[[a, b", false),
            (Vec::new(), "[[a, b".to_string())
        );
        assert_eq!(split_typed("a,b", false), (s(&["a"]), "b".to_string()));
        assert_eq!(split_typed("a,", false), (s(&["a"]), String::new()));
    }

    #[test]
    fn a_space_ends_a_tag_but_not_another_item() {
        assert_eq!(typed_items("foo bar", true), s(&["foo", "bar"]));
        assert_eq!(typed_items("a b, c", true), s(&["a", "b", "c"]));
        assert_eq!(typed_items("foo bar", false), s(&["foo bar"]));
        assert_eq!(typed_items("[[My note]] x", true), s(&["[[My note]]", "x"]));
        assert_eq!(split_typed("foo ", true), (s(&["foo"]), String::new()));
        assert_eq!(split_typed("foo ", false), (Vec::new(), "foo ".to_string()));
    }

    #[test]
    fn a_tag_is_stored_without_its_hash() {
        assert_eq!(clean_item("#homelab", true), Some("homelab".into()));
        assert_eq!(clean_item(" ##x ", true), Some("x".into()));
        assert_eq!(clean_item("#", true), None);
        // Other lists keep a `#`.
        assert_eq!(clean_item("#1", false), Some("#1".into()));
        assert_eq!(typed_items("#a, #b", true), s(&["a", "b"]));
    }

    #[test]
    fn tags_show_without_their_hash() {
        assert_eq!(chip_text("#homelab", true), "homelab");
        assert_eq!(chip_text("#homelab", false), "#homelab");
    }

    #[test]
    fn duplicates_are_refused_and_reported() {
        let items = s(&["homelab", "Linux"]);
        assert_eq!(
            add_items(&items, &s(&["linux"]), true),
            Added {
                items: items.clone(),
                duplicate: Some(1)
            }
        );
        assert_eq!(
            add_items(&items, &s(&["linux"]), false),
            Added {
                items: s(&["homelab", "Linux", "linux"]),
                duplicate: None
            }
        );
        // New items are added once, in order, and a duplicate among them is
        // dropped too.
        assert_eq!(
            add_items(&items, &s(&["x", "homelab", "x", "y"]), true),
            Added {
                items: s(&["homelab", "Linux", "x", "y"]),
                duplicate: Some(0)
            }
        );
        assert!(same_item(true, "#A", "a"));
        // One tag, two spellings of the accent (NFC).
        assert!(same_item(true, "#caf\u{e9}", "cafe\u{301}"));
        assert!(!same_item(false, "caf\u{e9}", "cafe\u{301}"));
        assert!(!same_item(false, "A", "a"));
    }

    #[test]
    fn a_tag_of_only_digits_has_no_name() {
        assert!(has_no_tag_name(&s(&["2024"]), true));
        assert!(has_no_tag_name(&s(&["ok", "2024"]), true));
        assert!(!has_no_tag_name(&s(&["2024a", "y2024", "a/1"]), true));
        // Other lists take digits as they are.
        assert!(!has_no_tag_name(&s(&["2024"]), false));
        // Typing `2024` writes nothing: the add is refused before any send.
        assert_eq!(typed_items("2024", true), s(&["2024"]));
    }

    #[test]
    fn the_first_item_goes_into_an_empty_list() {
        assert_eq!(
            add_items(&[], &s(&["first"]), false),
            Added {
                items: s(&["first"]),
                duplicate: None
            }
        );
    }
}
