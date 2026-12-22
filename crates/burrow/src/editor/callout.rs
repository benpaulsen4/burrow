//! Callouts in the editor (spec ED-15, board B7): inserting one, and the
//! Callout Type picker. The text rules are `burrow_core::callout`.
//!
//! - **Inserting** puts `> [!note] Note` and a second line `> ` at the
//!   cursor's line (as the insert menu places blocks, ED-13), with "Note"
//!   selected, and opens the picker pointing at the title. Choosing a type
//!   there changes it as below, its default title too, and keeps the title
//!   selected; Esc keeps Note. The insertion and the choice are an undo
//!   step each.
//! - **The picker reopens** from a callout's icon (a click, hit-tested by
//!   `LiveView::callout_icon_at`, §6.1 G1/G2) or, from the keyboard,
//!   Ctrl+Enter on a callout's first line (ED-23, as Ctrl+Enter toggles a
//!   task). The callout's type is selected; choosing another rewrites the
//!   `[!type]` text (and a default title), as one undo step. Choosing the
//!   same type, Esc, a click elsewhere or focus leaving changes nothing
//!   (FILE-03).
//! - **Keys:** the editor keeps the focus. While the picker is open, Up,
//!   Down, Enter and Esc go to it from the editor's capture-phase key
//!   controller (`Inner::editor_key`); any other key closes it and goes on
//!   to the text, so typing replaces the selected title.

use super::view::callout_icon;
use super::{Inner, LiveEditor};
use crate::i18n::{gettext, gettext_f};
use crate::ui::keys::{self, Nav};
use burrow_core::callout::{self, KINDS};
use burrow_core::edit;
use burrow_core::markdown::{CalloutKind, ElementKind, Pos};
use relm4::gtk::{self, gdk, prelude::*};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::view;
use std::cell::{Cell, RefCell};

/// What the picker points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Anchor {
    /// The title of a callout just inserted (B7).
    Title,
    /// The callout's icon, which was clicked.
    Icon,
    /// The `[!type]` text, showing while the cursor is on the line.
    Type,
}

/// The callout the picker is open for.
struct Target {
    /// At the start of the callout's first line. Left gravity, so it stays
    /// there while that line is rewritten.
    mark: gtk::TextMark,
    /// The byte column of the callout's `>` on that line.
    col: usize,
    /// The type it has, if its written type is one of the four's names or
    /// aliases.
    current: Option<CalloutKind>,
    /// Just inserted: a choice leaves the title selected.
    inserted: bool,
    anchor: Anchor,
}

pub(super) struct Callouts {
    picker: gtk::Popover,
    list: gtk::ListBox,
    /// "Keep Note" in the footer: Esc keeps the callout's type.
    esc_hint: gtk::Label,
    target: RefCell<Option<Target>>,
    /// Burrow is making the change chosen: its own edits and cursor moves
    /// don't close the picker.
    busy: Cell<bool>,
}

/// A type's name in the picker, and a new callout's default title.
pub(super) fn kind_label(kind: CalloutKind) -> String {
    match kind {
        // Translators: a callout type, in the Callout Type picker; also the
        // title a new callout of that type gets (and so for Tip, Warning
        // and Danger).
        CalloutKind::Note => gettext("Note"),
        CalloutKind::Tip => gettext("Tip"),
        CalloutKind::Warning => gettext("Warning"),
        CalloutKind::Danger => gettext("Danger"),
    }
}

/// B7's picker: the title, a row per type, and the key hints.
#[expect(
    clippy::disallowed_methods,
    reason = "the popover's offset has x 0 and only drops it clear of the line (spec 6.1); popover_anchor owns the x"
)]
fn picker() -> (gtk::Popover, gtk::ListBox, gtk::Label) {
    view! {
        popover = gtk::Popover {
            // The editor keeps the focus and the keys; the picker only
            // shows (ED-15, as the link popup, ED-16).
            set_autohide: false,
            set_focusable: false,
            set_position: gtk::PositionType::Bottom,
            set_halign: gtk::Align::Start,
            set_offset: (0, 4),
            add_css_class: "callout-picker",

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_width_request: 308,

                gtk::Label {
                    set_label: &gettext("Callout Type"),
                    set_xalign: 0.0,
                    add_css_class: "picker-title",
                },

                #[name = "list"]
                gtk::ListBox {
                    set_selection_mode: gtk::SelectionMode::Browse,
                    set_focusable: false,
                    add_css_class: "navigation-sidebar",
                    update_property: &[gtk::accessible::Property::Label(&gettext("Callout Type"))],
                },

                gtk::Box {
                    add_css_class: "complete-hints",
                    set_spacing: 12,

                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: "↑↓",
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Choose"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Enter"),
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Apply"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Esc"),
                            add_css_class: "keycap",
                        },
                        #[name = "esc_hint"]
                        gtk::Label {
                            add_css_class: "dim-label",
                        },
                    },
                },
            }
        }
    }
    for kind in KINDS {
        list.append(&row(kind));
    }
    (popover, list, esc_hint)
}

/// B7's hint beside a type: another name it is written with.
fn alias_hint(kind: CalloutKind) -> String {
    kind.alias()
        // Translators: beside a callout type in the picker; {alias} is
        // another Markdown name for it (info, success, error), as written.
        .map(|a| gettext_f("also {alias}", &[("alias", a)]))
        .unwrap_or_default()
}

/// What a screen reader says for a type's row.
fn spoken(kind: CalloutKind) -> String {
    let alias = alias_hint(kind);
    if alias.is_empty() {
        kind_label(kind)
    } else {
        format!("{}, {alias}", kind_label(kind))
    }
}

/// A type's row: its icon in its colour, its name, and its alias.
fn row(kind: CalloutKind) -> gtk::ListBoxRow {
    let alias = alias_hint(kind);
    view! {
        row = gtk::ListBoxRow {
            set_focusable: false,

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 10,

                gtk::Image {
                    set_icon_name: Some(callout_icon(kind)),
                    add_css_class: &format!("callout-{}", kind.name()),
                },
                gtk::Label {
                    set_label: &kind_label(kind),
                    set_xalign: 0.0,
                    set_hexpand: true,
                },
                gtk::Label {
                    set_label: &alias,
                    set_visible: !alias.is_empty(),
                    add_css_class: "dim-label",
                    add_css_class: "alias",
                },
            },
        }
    }
    row.update_property(&[gtk::accessible::Property::Label(&spoken(kind))]);
    row
}

impl Callouts {
    /// The picker is parented to `view`, as the link popup is.
    pub(super) fn new(view: &gtk::TextView) -> Self {
        let (picker, list, esc_hint) = picker();
        picker.set_parent(view);
        Self {
            picker,
            list,
            esc_hint,
            target: RefCell::new(None),
            busy: Cell::new(false),
        }
    }

    /// Before the view goes: a popover left parented to it would warn.
    pub(super) fn dispose(&self) {
        self.close();
        self.picker.unparent();
    }

    /// Close without a choice: nothing changes.
    fn close(&self) {
        if let Some(t) = self.target.borrow_mut().take()
            && !t.mark.is_deleted()
            && let Some(b) = t.mark.buffer()
        {
            b.delete_mark(&t.mark);
        }
        self.picker.popdown();
    }

    pub(super) fn popover(&self) -> &gtk::Popover {
        &self.picker
    }

    pub(super) fn is_open(&self) -> bool {
        self.target.borrow().is_some()
    }

    /// The selected row's type.
    fn selected(&self) -> CalloutKind {
        let at = self.list.selected_row().map_or(0, |r| r.index().max(0));
        KINDS[(at as usize).min(KINDS.len() - 1)]
    }

    fn select(&self, kind: CalloutKind) {
        let at = KINDS.iter().position(|k| *k == kind).unwrap_or(0);
        // Unselected first, so the row is announced even when it was
        // selected last time.
        self.list.unselect_all();
        if let Some(r) = self.list.row_at_index(at as i32) {
            self.list.select_row(Some(&r));
        }
    }
}

/// A key that only modifies others: it leaves the picker open.
fn is_modifier(key: gdk::Key) -> bool {
    use gdk::Key as K;
    matches!(
        key,
        K::Shift_L
            | K::Shift_R
            | K::Control_L
            | K::Control_R
            | K::Alt_L
            | K::Alt_R
            | K::Meta_L
            | K::Meta_R
            | K::Super_L
            | K::Super_R
            | K::ISO_Level3_Shift
            | K::Caps_Lock
            | K::Num_Lock
    )
}

impl Inner {
    /// Wire the picker to this editor: row clicks, the announcement of the
    /// selection, and closing when the text or the cursor changes. Called
    /// once, after the editor is in its `Rc`.
    pub(super) fn install_callouts(self: &std::rc::Rc<Self>) {
        let w = std::rc::Rc::downgrade(self);
        self.callouts.list.connect_row_activated(move |_, row| {
            if let Some(i) = w.upgrade() {
                let at = (row.index().max(0) as usize).min(KINDS.len() - 1);
                i.choose_callout(KINDS[at]);
            }
        });
        // The focus stays in the editor, so the selection is announced.
        let w = self.callouts.picker.downgrade();
        self.callouts.list.connect_row_selected(move |_, row| {
            if let (Some(p), Some(row)) = (w.upgrade(), row) {
                let at = (row.index().max(0) as usize).min(KINDS.len() - 1);
                p.announce(
                    &spoken(KINDS[at]),
                    gtk::AccessibleAnnouncementPriority::Medium,
                );
            }
        });
        // Accessibility (ED-23), as the link popup does: the view says
        // which lists it controls (the link popup's set this first, so
        // both are named here), and that one is open while the picker
        // shows.
        self.view
            .update_relation(&[gtk::accessible::Relation::Controls(&[
                self.complete_list().upcast_ref(),
                self.callouts.list.upcast_ref(),
            ])]);
        let w = self.view.downgrade();
        self.callouts.picker.connect_map(move |_| {
            if let Some(v) = w.upgrade() {
                v.update_state(&[gtk::accessible::State::Expanded(Some(true))]);
            }
        });
        let w = self.view.downgrade();
        self.callouts.picker.connect_unmap(move |_| {
            if let Some(v) = w.upgrade() {
                v.update_state(&[gtk::accessible::State::Expanded(Some(false))]);
            }
        });
        // An edit or a cursor move that isn't Burrow's own closes the
        // picker, changing nothing (FILE-03).
        let w = std::rc::Rc::downgrade(self);
        self.buffer.connect_changed(move |_| {
            if let Some(i) = w.upgrade() {
                i.callout_moved_on();
            }
        });
        let w = std::rc::Rc::downgrade(self);
        self.buffer
            .connect_notify_local(Some("cursor-position"), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.callout_moved_on();
                }
            });
        let w = std::rc::Rc::downgrade(self);
        self.buffer.connect_mark_set(move |b, _, mark| {
            if mark == &b.selection_bound()
                && let Some(i) = w.upgrade()
            {
                i.callout_moved_on();
            }
        });
    }

    fn callout_moved_on(&self) {
        let c = &self.callouts;
        if !c.busy.get() && c.is_open() {
            c.close();
        }
    }

    /// The picker's list (the view's `Controls` relation names it with the
    /// link popup's and the insert menu's, ED-23).
    pub(super) fn callout_list(&self) -> &gtk::ListBox {
        &self.callouts.list
    }

    /// Focus left the view, or the note is going: the picker closes,
    /// changing nothing.
    pub(super) fn close_callout_picker(&self) {
        self.callouts.close();
    }

    /// The callout whose first line is `line`: the column of its `>`.
    fn callout_on(&self, line: i32) -> Option<usize> {
        let st = self.state.borrow();
        let m = &st.model;
        st.index.elements(m, line, line).find_map(|ei| {
            let e = &m.elements[ei];
            (e.kind == ElementKind::Callout && e.range.start.line == line)
                .then(|| e.markers.first().map(|r| r.start.col as usize))
                .flatten()
        })
    }

    /// Enter and Tab on a callout's header line (ED-15, §20, Ben
    /// 2026-12-01): the title stays, and the cursor goes to the start of the
    /// body's first line, after its `> `; a callout with no body line gets
    /// one (`> `). One undo step. False, the key going on, when the cursor
    /// isn't on a callout's header (or the selection leaves the line).
    pub(super) fn callout_header_next(&self) -> bool {
        let b = &self.buffer;
        let (s, e) = b.selection_bounds().unwrap_or_else(|| {
            let i = b.iter_at_mark(&b.get_insert());
            (i, i)
        });
        let line = s.line();
        if e.line() != line {
            return false;
        }
        self.reparse_if_stale();
        let end = {
            let st = self.state.borrow();
            let m = &st.model;
            st.index.elements(m, line, line).find_map(|ei| {
                let el = &m.elements[ei];
                (el.kind == ElementKind::Callout && el.range.start.line == line)
                    .then_some(el.range.end.line)
            })
        };
        let Some(end) = end else {
            return false;
        };
        let text = self.line_text(line);
        let p = edit::prefix(&text);
        b.begin_user_action();
        let body = if end > line && line + 1 < b.line_count() {
            self.line_text(line + 1)
        } else {
            // No body line: add `> ` (the header's own markers).
            let mut at = self.iter(Pos::new(line, text.len() as i32));
            // In a list item (`- > [!note] T`) the line is indented to the
            // callout's `>`, with any quote markers before the item kept.
            let col = self.callout_on(line).unwrap_or(0);
            let prefix = if col > p.quote {
                let blank: String = text[p.quote..col]
                    .chars()
                    .map(|c| if c == '\t' { c } else { ' ' })
                    .collect();
                format!("{}{blank}> ", &text[..p.quote])
            } else {
                text[..p.quote].to_string()
            };
            b.insert(&mut at, &format!("\n{prefix}"));
            self.line_text(line + 1)
        };
        let col = edit::prefix(&body).quote.min(body.len());
        b.place_cursor(&self.iter(Pos::new(line + 1, col as i32)));
        b.end_user_action();
        self.reparse_if_stale();
        self.view.scroll_mark_onscreen(&b.get_insert());
        true
    }

    /// Open the picker for the callout on `line`, its type selected.
    fn open_callout_picker(&self, line: i32, anchor: Anchor, inserted: bool) -> bool {
        self.reparse_if_stale();
        let Some(col) = self.callout_on(line) else {
            return false;
        };
        let text = self.line_text(line);
        let Some(h) = callout::header(&text, col) else {
            return false;
        };
        let current = CalloutKind::known(&text[h.ty]);
        let c = &self.callouts;
        c.close();
        // One popover at a time: an icon click doesn't move the cursor, so
        // the link popup (ED-16) and the table hint bar (ED-14) would stay.
        self.complete.close();
        self.hide_table_hint();
        let b = &self.buffer;
        let mark = b.create_mark(None, &self.iter(Pos::new(line, 0)), true);
        *c.target.borrow_mut() = Some(Target {
            mark,
            col,
            current,
            inserted,
            anchor,
        });
        c.esc_hint.set_label(&match current {
            // Translators: the Esc key's hint in the Callout Type picker:
            // it keeps the callout's type ("Keep Note").
            Some(k) => gettext_f("Keep {type}", &[("type", &kind_label(k))]),
            // A type that isn't one of the four: Esc leaves it as written.
            None => gettext("Close"),
        });
        c.select(current.unwrap_or(CalloutKind::Note));
        // Shown by the position pass, once the line is laid out.
        self.schedule_position();
        true
    }

    /// Point the picker at its callout (§6.1 G1: the cursor's own
    /// locations), and show it. It hides while its line is out of view and
    /// shows again when the line comes back (a scroll brings the next
    /// pass); keys meanwhile close it (`callout_key`).
    pub(super) fn place_callout_picker(&self) {
        let b = &self.buffer;
        let (line, col, anchor) = match self.callouts.target.borrow().as_ref() {
            Some(t) => (b.iter_at_mark(&t.mark).line(), t.col, t.anchor),
            None => return,
        };
        let p = &self.callouts.picker;
        // §6.1 G9: until GTK has measured the line it counts 0 px; the
        // adjustment's `changed` signal brings the next pass.
        if self
            .view
            .line_yrange(&self.view.iter_at(Pos::new(line, 0)))
            .1
            <= 0
        {
            return;
        }
        let text = self.line_text(line);
        let Some(h) = callout::header(&text, col) else {
            self.callouts.close();
            return;
        };
        let span = |a: usize, z: usize| {
            let s = self.view.pos_rect(&self.iter(Pos::new(line, a as i32)));
            let e = self.view.pos_rect(&self.iter(Pos::new(line, z as i32)));
            let w = if e.y() == s.y() { e.x() - s.x() } else { 1 };
            gdk::Rectangle::new(s.x(), s.y(), w.max(1), s.height())
        };
        let r = match anchor {
            Anchor::Title => span(h.title.start, h.title.end),
            Anchor::Type => span(h.ty.start, h.ty.end),
            Anchor::Icon => self
                .view
                .callout_icon_rect(Pos::new(line, h.title.start as i32)),
        };
        let (x, y) = self
            .view
            .buffer_to_window_coords(gtk::TextWindowType::Widget, r.x(), r.y());
        if y + r.height() < 0 || y > self.view.height() {
            // Not closed: right after an insert at the bottom of the view,
            // this pass can run before GTK applies the scroll to the new
            // lines, and the next one shows it.
            p.popdown();
            return;
        }
        crate::popover_anchor::point_span(p, x, y, r.width(), r.height());
        if p.is_visible() {
            p.present();
        } else {
            p.popup();
        }
    }

    /// A key while the picker is open, from the editor's key controller.
    /// True: taken. Up and Down choose, Enter applies, Esc closes; any
    /// other key closes it and goes on.
    pub(super) fn callout_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        let c = &self.callouts;
        if !c.is_open() || self.preedit.composing() {
            return false;
        }
        // Open but not on screen (its line is out of view, or it isn't
        // placed yet): no key goes to a picker that can't be seen.
        if !c.picker.is_visible() {
            if !is_modifier(key) {
                c.close();
            }
            return false;
        }
        use gdk::Key as K;
        if mods.is_empty() {
            let at = KINDS.iter().position(|k| *k == c.selected()).unwrap_or(0);
            match (Nav::of(key, mods), key) {
                (Some(n @ (Nav::Up | Nav::Down)), _) => {
                    if let Some(to) = keys::step(Some(at), n.by(), KINDS.len()) {
                        c.select(KINDS[to]);
                    }
                }
                (Some(Nav::Enter), _) => self.choose_callout(c.selected()),
                (_, K::Escape) => c.close(),
                _ if is_modifier(key) => return false,
                _ => {
                    c.close();
                    return false;
                }
            }
            return true;
        }
        if !is_modifier(key) {
            c.close();
        }
        false
    }

    /// Make the picker's callout a `kind` one (ED-15), as one undo step;
    /// its own type changes nothing (FILE-03). A callout just inserted
    /// keeps its title selected, so typing replaces it.
    fn choose_callout(&self, kind: CalloutKind) {
        let c = &self.callouts;
        let Some(t) = c.target.borrow_mut().take() else {
            return;
        };
        c.picker.popdown();
        let b = &self.buffer;
        let line = b.iter_at_mark(&t.mark).line();
        b.delete_mark(&t.mark);
        if t.current == Some(kind) || !self.view.is_editable() {
            return;
        }
        self.reparse_if_stale();
        let text = self.line_text(line);
        let Some(r) = callout::retype(&text, t.col, kind, kind_label) else {
            return;
        };
        c.busy.set(true);
        b.begin_user_action();
        // Back to front, so earlier columns stay valid. Each splice puts
        // its text in after the old text and then deletes the old text, so
        // a selection over the old title is never empty on the way.
        // Measured under Xvfb: deleting the selected title and then
        // selecting the new one left the selection empty a moment later
        // (GTK gives up the PRIMARY selection when it empties and claims it
        // again, the likely cause).
        for (k, sp) in r.splices.iter().enumerate().rev() {
            let (s, e) = (sp.range.start as i32, sp.range.end as i32);
            let mut at = self.iter(Pos::new(line, e));
            b.insert(&mut at, &sp.text);
            // `retype`'s second splice is the title's: a callout just
            // inserted selects the new title before the old one goes.
            if t.inserted && k == 1 {
                let n = sp.text.len() as i32;
                b.select_range(
                    &self.iter(Pos::new(line, e + n)),
                    &self.iter(Pos::new(line, e)),
                );
            }
            let mut from = self.iter(Pos::new(line, s));
            let mut to = self.iter(Pos::new(line, e));
            b.delete(&mut from, &mut to);
        }
        b.end_user_action();
        c.busy.set(false);
        self.reparse_if_stale();
    }

    /// Put a new `kind` callout at the cursor's line, its title selected,
    /// as one undo step (ED-15, placed as ED-13 places blocks). Returns its
    /// first line.
    fn place_callout(&self, kind: CalloutKind) -> i32 {
        let (text, title) = callout::new_callout(kind, &kind_label(kind));
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        let prev = (line > 0).then(|| self.line_text(line - 1));
        let next = (line + 1 < b.line_count()).then(|| self.line_text(line + 1));
        let placed = edit::place_block(
            prev.as_deref(),
            &self.line_text(line),
            next.as_deref(),
            &text,
        );
        let first = line + placed.splice.text[..placed.block_at].matches('\n').count() as i32;
        b.begin_user_action();
        let mut s = self.iter(Pos::new(line, placed.splice.range.start as i32));
        let mut e = self.iter(Pos::new(line, placed.splice.range.end as i32));
        if s != e {
            b.delete(&mut s, &mut e);
        }
        // Its line breaks become the note's as it goes in (FILE-01).
        b.insert(&mut s, &placed.splice.text);
        b.select_range(
            &self.iter(Pos::new(first, title.end as i32)),
            &self.iter(Pos::new(first, title.start as i32)),
        );
        b.end_user_action();
        self.reparse_if_stale();
        self.view.scroll_mark_onscreen(&b.get_insert());
        first
    }

    /// ED-23: Ctrl+Enter on a callout's first line opens the picker. False
    /// anywhere else, so the key goes on.
    pub(super) fn callout_picker_at_cursor(&self) -> bool {
        if !self.view.is_editable() {
            return false;
        }
        self.reparse_if_stale();
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        self.open_callout_picker(line, Anchor::Type, false)
    }

    /// A press at (x, y), in the view's widget coordinates, on a callout's
    /// icon (ED-15). True: it is the icon's, and the text view mustn't see
    /// it. The picker opens on the first press only.
    pub(super) fn click_callout_icon(&self, x: f64, y: f64, n_press: i32) -> bool {
        if !self.view.is_editable() {
            return false;
        }
        self.reparse_if_stale();
        let Some(at) = self.view.callout_icon_at(x, y) else {
            return false;
        };
        if n_press == 1 {
            self.view.grab_focus();
            self.open_callout_picker(at.line, Anchor::Icon, false);
        }
        true
    }
}

impl LiveEditor {
    /// ED-15, board B7: insert a callout at the cursor's line, in place of
    /// a blank line or on a new line after a line with text, with a blank
    /// line around it where needed (ED-13), its title selected. `None`: a
    /// Note, with the Callout Type picker open; `Some`: that type, the
    /// picker not opened (the insert menu's `/warn`). One undo step (a
    /// choice in the picker is another). The insert menu calls this.
    pub fn insert_callout(&self, kind: Option<CalloutKind>) {
        let i = &self.inner;
        if !i.view.is_editable() {
            return;
        }
        i.callouts.close();
        let first = i.place_callout(kind.unwrap_or(CalloutKind::Note));
        if kind.is_none() {
            i.open_callout_picker(first, Anchor::Title, true);
        }
    }
}

#[cfg(feature = "dev")]
impl LiveEditor {
    /// The picker is open (it takes keys once it shows), and
    /// its selected type.
    pub fn callout_picker(&self) -> Option<CalloutKind> {
        let c = &self.inner.callouts;
        c.is_open().then(|| c.selected())
    }

    /// The picker is on screen.
    pub fn callout_picker_shown(&self) -> bool {
        self.inner.callouts.picker.is_visible()
    }

    /// The picker's Esc hint.
    pub fn callout_picker_esc_hint(&self) -> String {
        self.inner.callouts.esc_hint.label().to_string()
    }

    /// Click the picker's row for `kind`.
    pub fn click_callout_row(&self, kind: CalloutKind) {
        let at = KINDS.iter().position(|k| *k == kind).unwrap_or(0);
        if let Some(r) = self.inner.callouts.list.row_at_index(at as i32) {
            r.emit_activate();
        }
    }

    /// The centre of the icon of the callout whose first line is
    /// `line`, in the view's widget coordinates, if it is drawn.
    pub fn callout_icon_centre(&self, line: i32) -> Option<(f64, f64)> {
        let i = &self.inner;
        let col = i.callout_on(line)?;
        let h = callout::header(&i.line_text(line), col)?;
        let at = Pos::new(line, h.title.start as i32);
        if !i.view.callout_icon_drawn(at) {
            return None;
        }
        let r = i.view.callout_icon_rect(at);
        let (x, y) = i.view.buffer_to_window_coords(
            gtk::TextWindowType::Widget,
            r.x() + r.width() / 2,
            r.y() + r.height() / 2,
        );
        Some((x as f64, y as f64))
    }
}
