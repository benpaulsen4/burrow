//! Tables in the editor (spec ED-14, board B6): inserting one, the keys
//! inside one, re-aligning when the cursor leaves, and the hint bar. The
//! rules are `burrow_core::table`.
//!
//! - **Keys** come through `Inner::table_key` (`writing.rs`), first among
//!   the writing keys in the editor's capture-phase key controller, after
//!   the link popup (ED-16) has had its keys: Tab, Shift+Tab, Enter,
//!   Ctrl+Shift+Enter and Esc on a table's line. Moving selects a cell and
//!   changes nothing (FILE-03); adding a row or a column is one undo step.
//! - **A visit** starts when the cursor comes into a table and ends when it
//!   goes out, by a key, a click or a cursor move. The table's text is kept
//!   from the start; at the end the columns are re-aligned, as one undo step,
//!   only if that text changed. The check runs after every re-parse and
//!   cursor update, and costs a look-up of the cursor's line in the model.
//!   A load, a reload or Burrow's own edits (`apply_edits`) start a fresh
//!   visit, so only the user's typing counts.
//! - **The hint bar** (B6) is a popover under the table the cursor is in
//!   (any table, not only one just inserted), while the visit lasts and the
//!   view has focus. It never takes
//!   focus or keys.

use super::{Inner, LiveEditor};
use crate::i18n::{gettext, gettext_f};
use crate::ui::keys::Nav;
use burrow_core::edit;
use burrow_core::markdown::{ElementKind, Pos, Widget};
use burrow_core::table::{self, Key};
use relm4::gtk::{self, gdk, glib, prelude::*};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::view;
use std::cell::{Cell, RefCell};

/// The hint bar's arrow points this far into the table's first column
/// (B6: under "Column 1").
const HINT_ARROW_SPAN: i32 = 56;

/// The room the hint bar needs under the table (its 45 px and the arrow
/// and offset): it is shown there only, since a popover with no room below
/// would flip over the table's rows.
const HINT_ROOM: i32 = 64;

/// A table's first and last lines and the byte column its first line
/// starts at (after a list marker or a quote's `>`, from the model).
type Span = (i32, i32, usize);

/// The cursor is in a table (ED-14).
struct Visit {
    /// At the start of the table's first line. Left gravity, so it stays
    /// there while rows are added below.
    mark: gtk::TextMark,
    /// At the end of the table's last line. Right gravity, so it follows
    /// rows added at the end; when the table is deleted the two meet.
    end: gtk::TextMark,
    /// The table's text when the cursor came in.
    text: String,
    /// The hint bar shows (the view has focus).
    hint: bool,
    /// The view may scroll once so the hint bar fits under the new table.
    fit: bool,
}

impl Visit {
    fn drop_marks(&self, b: &gtk::TextBuffer) {
        for m in [&self.mark, &self.end] {
            if !m.is_deleted() {
                b.delete_mark(m);
            }
        }
    }

    /// The visited table is still there: its text wasn't deleted (another
    /// table moving up onto its line isn't it).
    fn alive(&self, b: &gtk::TextBuffer) -> bool {
        !self.mark.is_deleted()
            && !self.end.is_deleted()
            && b.iter_at_mark(&self.mark).offset() < b.iter_at_mark(&self.end).offset()
    }
}

pub(super) struct Tables {
    visit: RefCell<Option<Visit>>,
    hint: gtk::Popover,
    /// Counts loads, reloads and Burrow's own edits: a re-alignment queued
    /// before one is dropped (the text it was for is gone).
    generation: Cell<u32>,
    /// Focus left the view and hasn't come back: no hint bar.
    blurred: Cell<bool>,
}

impl Tables {
    /// The hint bar is parented to `view`, as the link popup is.
    pub(super) fn new(view: &gtk::TextView) -> Self {
        let hint = hint_bar();
        hint.set_parent(view);
        Self {
            visit: RefCell::new(None),
            hint,
            generation: Cell::new(0),
            blurred: Cell::new(false),
        }
    }

    /// Before the view goes: a popover left parented to it would warn.
    pub(super) fn dispose(&self) {
        self.hint.popdown();
        self.hint.unparent();
    }
}

/// B6's hint bar: each key in a keycap, then what it does.
#[expect(
    clippy::disallowed_methods,
    reason = "the popover's offset has x 0 and only drops it clear of the line (spec 6.1); popover_anchor owns the x"
)]
fn hint_bar() -> gtk::Popover {
    view! {
        popover = gtk::Popover {
            // The editor keeps the focus and the keys; the bar only shows.
            set_autohide: false,
            set_focusable: false,
            set_position: gtk::PositionType::Bottom,
            set_halign: gtk::Align::Start,
            set_offset: (0, 2),
            add_css_class: "table-hints",

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 14,

                gtk::Box {
                    set_spacing: 4,
                    gtk::Label {
                        set_label: &gettext("Tab"),
                        add_css_class: "keycap",
                    },
                    gtk::Label {
                        set_label: &gettext("Next cell"),
                    },
                },
                gtk::Box {
                    set_spacing: 4,
                    gtk::Label {
                        set_label: &gettext("Shift+Tab"),
                        add_css_class: "keycap",
                    },
                    gtk::Label {
                        set_label: &gettext("Previous"),
                    },
                },
                gtk::Box {
                    set_spacing: 4,
                    gtk::Label {
                        set_label: &gettext("Enter"),
                        add_css_class: "keycap",
                    },
                    gtk::Label {
                        set_label: &gettext("New row"),
                    },
                },
                gtk::Box {
                    set_spacing: 4,
                    gtk::Label {
                        set_label: &gettext("Ctrl+Shift+Enter"),
                        add_css_class: "keycap",
                    },
                    gtk::Label {
                        set_label: &gettext("New column"),
                    },
                },
                gtk::Box {
                    set_spacing: 4,
                    gtk::Label {
                        set_label: &gettext("Esc"),
                        add_css_class: "keycap",
                    },
                    gtk::Label {
                        set_label: &gettext("Done"),
                    },
                },
            }
        }
    }
    popover
}

impl Inner {
    /// The table holding `line`, from the model as it is (the caller makes
    /// sure it isn't stale).
    fn table_lines(&self, line: i32) -> Option<Span> {
        let st = self.state.borrow();
        let m = &st.model;
        st.index.elements(m, line, line).find_map(|ei| {
            let r = m.elements[ei].range;
            if m.elements[ei].kind != ElementKind::Table || r.start.line > line || line > r.end.line
            {
                return None;
            }
            let col = match st.index.widget_of(ei).map(|wi| &m.widgets[wi]) {
                Some(Widget::Table { start_col, .. }) => *start_col as usize,
                _ => 0,
            };
            Some((r.start.line, r.end.line, col))
        })
    }

    /// Lines `first..=last`, each without its line break.
    fn table_text(&self, first: i32, last: i32) -> Vec<String> {
        (first..=last).map(|l| self.line_text(l)).collect()
    }

    /// The table on the cursor's line, re-parsing first if an edit is
    /// waiting (docs/editor-notes.md), for the key handler.
    pub(super) fn table_at_cursor(&self) -> Option<Span> {
        self.reparse_if_stale();
        let b = &self.buffer;
        self.table_lines(b.iter_at_mark(&b.get_insert()).line())
    }

    /// A table key (ED-14, §14) on a line of the table `span`. True:
    /// taken. Keys with other modifiers (Shift+Enter, Ctrl+Tab) go on to
    /// GTK.
    pub(super) fn table_command(&self, key: gdk::Key, mods: gdk::ModifierType, span: Span) -> bool {
        let (first, last, col) = span;
        use gdk::Key as K;
        use gdk::ModifierType as M;
        let tab = matches!(key, K::Tab | K::KP_Tab | K::ISO_Left_Tab);
        let enter = Nav::key(key) == Some(Nav::Enter);
        let cmd = if tab && mods.is_empty() && key != K::ISO_Left_Tab {
            Key::Next
        } else if tab && (mods == M::SHIFT_MASK || (mods.is_empty() && key == K::ISO_Left_Tab)) {
            Key::Previous
        } else if enter && mods.is_empty() {
            Key::Down
        } else if enter && mods == M::CONTROL_MASK | M::SHIFT_MASK {
            Key::AddColumn
        } else if key == K::Escape && mods.is_empty() {
            self.leave_table(last);
            return true;
        } else {
            return false;
        };
        let b = &self.buffer;
        let cur = b.iter_at_mark(&b.get_insert());
        let owned = self.table_text(first, last);
        let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
        let at = (cur.line() - first) as usize;
        // Shift+Tab in the first cell: nothing to do, and still taken (no
        // unindent inside a table).
        let Some(step) = table::step(&lines, col, at, cur.line_index() as usize, cmd) else {
            return true;
        };
        if !step.splices.is_empty() {
            b.begin_user_action();
            self.splice_lines(first, &step.splices);
        }
        let line = first + step.line as i32;
        b.select_range(
            &self.iter(Pos::new(line, step.select.end as i32)),
            &self.iter(Pos::new(line, step.select.start as i32)),
        );
        if !step.splices.is_empty() {
            b.end_user_action();
        }
        self.view.scroll_mark_onscreen(&b.get_insert());
        true
    }

    /// Esc (ED-14): the cursor goes to the start of the line after the
    /// table, which is added when the table ends the note. The visit ends,
    /// so the table renders (and re-aligns if it changed).
    fn leave_table(&self, last: i32) {
        let b = &self.buffer;
        if last + 1 < b.line_count() {
            b.place_cursor(&self.iter(Pos::new(last + 1, 0)));
        } else {
            b.begin_user_action();
            let mut end = b.end_iter();
            // Converted to the note's line ending as it goes in (FILE-01).
            b.insert(&mut end, "\n");
            b.place_cursor(&b.end_iter());
            b.end_user_action();
        }
        self.view.scroll_mark_onscreen(&b.get_insert());
    }

    /// Start, keep or end the visit after a re-parse or a cursor update
    /// (ED-14). Not while a button is down (the release updates again) or
    /// a re-parse is due (it calls this).
    pub(super) fn track_table(&self) {
        {
            let st = self.state.borrow();
            if st.scheduled || st.pointer_down {
                return;
            }
        }
        let b = &self.buffer;
        let here = self.table_lines(b.iter_at_mark(&b.get_insert()).line());
        let ended = {
            let mut visit = self.tables.visit.borrow_mut();
            match visit.as_ref() {
                Some(v) => {
                    let at = b.iter_at_mark(&v.mark).line();
                    if here.is_some() && v.alive(b.upcast_ref()) && self.table_lines(at) == here {
                        if v.hint {
                            self.schedule_position();
                        }
                        return;
                    }
                    visit.take()
                }
                None => None,
            }
        };
        if let Some(v) = ended {
            self.tables.hint.popdown();
            self.schedule_realign(v);
        }
        if let Some((first, last, _)) = here {
            let mark = b.create_mark(None, &self.iter(Pos::new(first, 0)), true);
            let end = b.create_mark(None, &self.iter(Pos::new(last, i32::MAX)), false);
            *self.tables.visit.borrow_mut() = Some(Visit {
                mark,
                end,
                text: self.table_text(first, last).join("\n"),
                // Any table the cursor comes into shows the bar, while the view has focus.
                hint: self.hint_allowed(),
                fit: false,
            });
            if self.hint_allowed() {
                self.schedule_position();
            }
        }
    }

    /// The visit ended: re-align once the key or click that ended it is
    /// over (never from inside a buffer signal).
    fn schedule_realign(&self, v: Visit) {
        let w = self.weak();
        let generation = self.tables.generation.get();
        let mut v = Some(v);
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            if let (Some(i), Some(v)) = (w.upgrade(), v.take()) {
                if i.tables.generation.get() == generation {
                    i.realign(v);
                } else {
                    v.drop_marks(i.buffer.upcast_ref());
                }
            }
            glib::ControlFlow::Break
        });
    }

    /// ED-14: re-align the visited table, as one undo step, if its text
    /// changed during the visit; else change nothing (FILE-03).
    fn realign(&self, v: Visit) {
        let b = &self.buffer;
        // The table was deleted: what is on its line now is another's.
        if !v.alive(b.upcast_ref()) {
            v.drop_marks(b.upcast_ref());
            return;
        }
        self.reparse_if_stale();
        let at = b.iter_at_mark(&v.mark).line();
        let table = self.table_lines(at);
        let cur = b.iter_at_mark(&b.get_insert()).line();
        if let Some((first, last, _)) = table
            && (first..=last).contains(&cur)
        {
            // The cursor is back in it: the visit goes on, from the text
            // it started with.
            let mut visit = self.tables.visit.borrow_mut();
            match visit.as_mut() {
                Some(now) => {
                    now.text = v.text.clone();
                    v.drop_marks(b.upcast_ref());
                }
                None => *visit = Some(v),
            }
            return;
        }
        v.drop_marks(b.upcast_ref());
        let Some((first, last, col)) = table else {
            return;
        };
        let owned = self.table_text(first, last);
        if owned.join("\n") == v.text {
            return;
        }
        let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
        self.splice_lines(first, &table::align(&lines, col));
    }

    /// A load, a reload or Burrow's own edit: the visit so far is over
    /// without re-aligning (the user didn't make those changes), and the
    /// next update starts a fresh one.
    pub(super) fn forget_table_visit(&self) {
        let g = &self.tables.generation;
        g.set(g.get().wrapping_add(1));
        if let Some(v) = self.tables.visit.borrow_mut().take() {
            v.drop_marks(self.buffer.upcast_ref());
        }
        self.tables.hint.popdown();
    }

    /// The hint bar may show: the view has focus (and never lost it since)
    /// and can be edited, so the keys it lists work (ED-14).
    fn hint_allowed(&self) -> bool {
        self.view.is_focus() && self.view.is_editable() && !self.tables.blurred.get()
    }

    /// Another popover (the insert menu, the callout picker, the link
    /// popup) takes over: the bar hides but the visit keeps it, to return
    /// when that popover closes (`watch_popovers`).
    pub(super) fn hide_table_hint(&self) {
        self.tables.hint.popdown();
    }

    /// Focus left the view: the hint bar goes until focus returns.
    pub(super) fn end_table_hint(&self) {
        self.tables.blurred.set(true);
        if let Some(v) = self.tables.visit.borrow_mut().as_mut() {
            v.hint = false;
        }
        self.tables.hint.popdown();
    }

    /// Focus came back to the view: the bar returns if the cursor is still
    /// in a table.
    pub(super) fn resume_table_hint(&self) {
        self.tables.blurred.set(false);
        self.show_table_hint();
    }

    /// Show the bar for the visit under way, if it may show.
    fn show_table_hint(&self) {
        if self.hint_allowed()
            && let Some(v) = self.tables.visit.borrow_mut().as_mut()
        {
            v.hint = true;
        }
        self.schedule_position();
    }

    /// One of the other popovers closed: the bar comes back if the cursor
    /// is still in a table (`place_table_hint` keeps it hidden while one
    /// shows). Called once, as the view is made.
    pub(super) fn watch_popovers(inner: &std::rc::Rc<Inner>) {
        for p in [
            inner.insert_menu.popover(),
            inner.callouts.popover(),
            inner.complete.popover(),
        ] {
            let w = std::rc::Rc::downgrade(inner);
            p.connect_closed(move |_| {
                if let Some(i) = w.upgrade() {
                    i.show_table_hint();
                }
            });
        }
        // The note becomes editable or read-only with the cursor in a table.
        let w = std::rc::Rc::downgrade(inner);
        inner.view.connect_editable_notify(move |_| {
            if let Some(i) = w.upgrade() {
                i.show_table_hint();
            }
        });
    }

    /// Point the hint bar under the visited table's last line, its arrow
    /// under the first column (B6), with the cursor's own locations (§6.1
    /// G1). Shown only with room under that line: right after an insert the
    /// view scrolls once to make the room; otherwise the bar hides while the
    /// line is out of view or too near the bottom.
    pub(super) fn place_table_hint(&self) {
        let b = &self.buffer;
        let (at, fit) = match self.tables.visit.borrow().as_ref() {
            Some(v) if v.hint => (b.iter_at_mark(&v.mark).line(), v.fit),
            _ => return,
        };
        // The scroll is made once, the first time the bar is placed with
        // the table's rows measured.
        let fitted = || {
            if let Some(v) = self.tables.visit.borrow_mut().as_mut() {
                v.fit = false;
            }
        };
        let p = &self.tables.hint;
        // Not over another popover, and only where its keys work.
        if !self.view.is_editable()
            || self.insert_menu.is_open()
            || self.callouts.is_open()
            || self.complete.is_open()
        {
            p.popdown();
            return;
        }
        let Some((first, last, col)) = self.table_lines(at) else {
            p.popdown();
            return;
        };
        // §6.1 G9: until GTK has measured the new rows they count 0 px, and
        // the table's place is wrong; the adjustment's `changed` signal
        // brings the next pass, once they are.
        let unmeasured = (first..=last)
            .any(|l| self.view.line_yrange(&self.view.iter_at(Pos::new(l, 0))).1 <= 0);
        if unmeasured {
            p.popdown();
            return;
        }
        let text = self.line_text(last);
        let lead = if last == first {
            col
        } else {
            table::row_start(&text)
        };
        let start = self.view.pos_rect(&self.iter(Pos::new(last, lead as i32)));
        // The line's last display line, if it wraps.
        let end = self
            .view
            .pos_rect(&self.iter(Pos::new(last, text.len() as i32)));
        let (x, y) =
            self.view
                .buffer_to_window_coords(gtk::TextWindowType::Widget, start.x(), end.y());
        let short = y + end.height() + HINT_ROOM - self.view.height();
        if fit
            && short > 0
            && let Some(adj) = self.view.vadjustment()
        {
            // Scrolling re-runs the position pass, which places the bar.
            fitted();
            adj.set_value(adj.value() + f64::from(short));
            return;
        }
        if y + end.height() < 0 || short > 0 {
            p.popdown();
            return;
        }
        crate::popover_anchor::point_span(p, x, y, HINT_ARROW_SPAN, end.height());
        fitted();
        if p.is_visible() {
            p.present();
        } else {
            p.popup();
        }
    }
}

impl LiveEditor {
    /// ED-14, board B6: insert a table with a header row ("Column 1" to
    /// "Column 3") and one empty row at the cursor's line: in place of a
    /// blank line, or on a new line after a line with text, with a blank
    /// line around it where needed (ED-13). "Column 1" is selected and the
    /// hint bar shows. One undo step. The insert menu calls this.
    pub fn insert_table(&self) {
        let i = &self.inner;
        if !i.view.is_editable() {
            return;
        }
        let heads: Vec<String> = (1..=3)
            .map(|n| {
                // Translators: the header of a new table's nth column.
                gettext_f("Column {n}", &[("n", &n.to_string())])
            })
            .collect();
        let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
        let t = table::new_table(&heads);
        let b = &i.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        let prev = (line > 0).then(|| i.line_text(line - 1));
        let next = (line + 1 < b.line_count()).then(|| i.line_text(line + 1));
        let placed = edit::place_block(
            prev.as_deref(),
            &i.line_text(line),
            next.as_deref(),
            &t.text,
        );
        let first = line + placed.splice.text[..placed.block_at].matches('\n').count() as i32;
        b.begin_user_action();
        let mut s = i.iter(Pos::new(line, placed.splice.range.start as i32));
        let mut e = i.iter(Pos::new(line, placed.splice.range.end as i32));
        if s != e {
            b.delete(&mut s, &mut e);
        }
        b.insert(&mut s, &placed.splice.text);
        b.select_range(
            &i.iter(Pos::new(first, t.select.end as i32)),
            &i.iter(Pos::new(first, t.select.start as i32)),
        );
        b.end_user_action();
        // The re-parse starts the visit (`track_table`).
        i.reparse_if_stale();
        if let Some(v) = i.tables.visit.borrow_mut().as_mut() {
            v.hint = true;
            v.fit = true;
        }
        i.schedule_position();
        i.view.scroll_mark_onscreen(&b.get_insert());
    }
}

#[cfg(feature = "dev")]
impl LiveEditor {
    /// The hint bar (ED-14) is showing.
    pub fn table_hint_shown(&self) -> bool {
        self.inner.tables.hint.is_visible()
    }

    /// A visit is under way (the cursor is in a table, ED-14).
    pub fn in_table_visit(&self) -> bool {
        self.inner.tables.visit.borrow().is_some()
    }
}
