//! The front-matter guard (spec ED-05, PROP-01, PROP-06, §20).
//!
//! Hidden front matter can't be entered or partly deleted: the cursor is
//! moved out of it and a deletion that reaches into it without taking all
//! of it is refused. Undo and redo are let through, since refusing one would
//! consume its history entry. Front matter that isn't valid, or that the
//! user is typing in, stays open as text until the cursor leaves it; the
//! properties pane hears what the front matter says once it closes.

use super::{Inner, LiveEditor, State, to_pos, view};
use burrow_core::frontmatter::{self, Parsed};
use burrow_core::markdown::{ElementKind, Model, Pos, Range};
use relm4::gtk::{self, prelude::*};
use std::rc::Rc;

/// Hears what the note's front matter says now (PROP-01).
pub(super) type FrontMatterHandler = Rc<dyn Fn(&Parsed)>;

/// Whether the cursor is in the front matter `block`. A block that ends the
/// note has no body to leave for, so its very end still counts.
fn cursor_in_block(block: Range, cursor: Pos, at_buffer_end: bool) -> bool {
    cursor < block.end || (cursor == block.end && at_buffer_end)
}

impl LiveEditor {
    /// PROP-01: `f` runs whenever the front matter's text has changed, after
    /// the re-parse that found it.
    pub fn connect_front_matter(&self, f: impl Fn(&Parsed) + 'static) {
        *self.inner.on_front_matter.borrow_mut() = Some(Rc::new(f));
    }

    /// ED-05: the front matter's range while it is hidden (the properties
    /// block shows it instead), or `None`: Show Markdown Syntax is on, the
    /// block is open for typing or isn't valid, or there is none.
    pub fn hidden_front_matter(&self) -> Option<Range> {
        self.inner.hidden_front_matter()
    }

    /// §20: front matter the user is typing in closes now, as if the cursor
    /// had left it, and the pane hears what it says: a property edit acts
    /// on the note as it is, even one that changes nothing or is refused.
    /// Invalid front matter stays open (PROP-06).
    pub fn close_front_matter(&self) {
        {
            let mut st = self.inner.state.borrow_mut();
            if !st.front_open {
                return;
            }
            st.burrow_edit = true;
        }
        self.inner.reparse_now();
        self.inner.leave_front_matter();
    }
}

impl Inner {
    /// ED-05: the guard's signals. `new` calls this before the list-start
    /// reader and the edit recorder connect to `delete-range`, so a refused
    /// deletion is never recorded.
    pub(super) fn install_front_guard(self: &Rc<Self>) {
        // ED-05: the front-matter guard lets undo and redo through (see
        // `undoing`): note when the buffer is running one.
        for name in ["undo", "redo"] {
            for after in [false, true] {
                let w = Rc::downgrade(self);
                self.buffer.connect_local(name, after, move |_| {
                    if let Some(i) = w.upgrade() {
                        let mut st = i.state.borrow_mut();
                        st.undoing = !after;
                        st.undid = true;
                    }
                    None
                });
            }
        }
        // ED-05: refuse deletions that cross into hidden front matter. The
        // handler runs before the default one (delete-range is RUN_LAST).
        let w = Rc::downgrade(self);
        self.buffer.connect_delete_range(move |b, s, e| {
            if let Some(i) = w.upgrade()
                && !i.deletion_allowed(s, e)
            {
                b.stop_signal_emission_by_name("delete-range");
            }
        });
    }

    /// The hidden front matter, unless Show Markdown Syntax is on or an
    /// undo or redo is running (the guard must let those through).
    ///
    /// While a re-parse is pending the model may be stale, and the guard
    /// can't re-parse from inside a delete-range handler. The model's range
    /// still holds if every pending edit is below it; otherwise read it
    /// again from the buffer's leading lines, which is cheap.
    pub(super) fn hidden_front_matter(&self) -> Option<Range> {
        let st = self.state.borrow();
        // §20: an open block is judged again only at a re-parse, never in
        // the middle of the edit that is changing it.
        if st.raw || st.undoing || st.front_open {
            return None;
        }
        if !st.scheduled {
            return st.model.front_matter;
        }
        // A block being typed from nothing: the re-parse decides.
        st.model.front_matter?;
        if let (Some(fm), Some(edit)) = (st.model.front_matter, st.pending_edit)
            && Pos::new(edit.first, 0) >= fm.end
        {
            return Some(fm);
        }
        drop(st);
        let b = &self.buffer;
        let lines = (0..b.line_count()).filter_map(|l| Some(view::line_str(&b.iter_at_line(l)?)));
        burrow_core::markdown::front_matter_in_lines(lines)
    }

    /// Read the front matter from the buffer, and parse it if its text
    /// changed. Open front matter (PROP-06, §20) leaves `model` without its
    /// hidden range or markers, so ED-05's hiding and guard don't apply to
    /// it. Returns whether the pane should hear what it says now.
    pub(super) fn read_front_matter(&self, model: &mut Model) -> bool {
        let range = model.front_matter;
        let b = &self.buffer;
        let text = range.map(|r| b.text(&b.start_iter(), &self.iter(r.end), true).to_string());
        let cursor = b.iter_at_mark(&b.get_insert());
        let inside = range.is_some_and(|r| cursor_in_block(r, to_pos(&cursor), cursor.is_end()));
        let mut st = self.state.borrow_mut();
        let changed = st.front_text != text;
        // Burrow's own edit is never typing: it closes a block the user had
        // open, and a block it wrote from nothing (Add property on an empty
        // note) isn't open either.
        let burrow_edit = std::mem::take(&mut st.burrow_edit);
        // Typed, not loaded or brought back by an undo.
        let appeared = st.front_text.is_none() && text.is_some() && !st.full_restyle && !st.undid;
        if changed {
            st.front_parsed = text.as_deref().map(|t| Rc::new(frontmatter::parse(t)));
            st.front_text = text;
        }
        st.undid = false;
        let invalid = matches!(st.front_parsed.as_deref(), Some(Parsed::Invalid { .. }));
        let typing = inside && !burrow_edit && (st.front_open || appeared);
        let open = range.is_some() && (invalid || typing);
        // Every line of the block changes between hidden and shown.
        st.full_restyle |= open != st.front_open;
        st.front_open = open;
        st.front_range = range;
        if open {
            model.front_matter = None;
            for el in &mut model.elements {
                if el.kind == ElementKind::FrontMatter {
                    el.markers.clear();
                }
            }
        }
        st.front_held |= changed;
        let tell = st.front_held && (!open || invalid);
        if tell {
            st.front_held = false;
        }
        tell
    }

    /// §20: the cursor has left open front matter that is valid now, so
    /// ED-05 applies to it again.
    pub(super) fn left_open_front_matter(&self, st: &State) -> bool {
        let valid = !matches!(st.front_parsed.as_deref(), Some(Parsed::Invalid { .. }));
        let cursor = self.buffer.iter_at_mark(&self.buffer.get_insert());
        st.front_open
            && valid
            && st
                .front_range
                .is_some_and(|r| !cursor_in_block(r, to_pos(&cursor), cursor.is_end()))
    }

    /// Tell the pane what the front matter says now.
    pub(super) fn emit_front_matter(&self) {
        let handler = self.on_front_matter.borrow().clone();
        let parsed = self.state.borrow().front_parsed.clone();
        if let Some(f) = handler {
            f(parsed.as_deref().unwrap_or(&Parsed::None));
        }
    }

    /// ED-05: a deletion may not reach into hidden front matter, unless it
    /// takes all of it.
    fn deletion_allowed(&self, s: &gtk::TextIter, e: &gtk::TextIter) -> bool {
        let Some(fm) = self.hidden_front_matter() else {
            return true;
        };
        let (a, b) = (to_pos(s).min(to_pos(e)), to_pos(s).max(to_pos(e)));
        a >= fm.end || (a <= fm.start && b >= fm.end)
    }

    /// ED-05, after a re-parse: an undo or redo (which the guard lets
    /// through) or switching Show Markdown Syntax off can leave the cursor
    /// in front matter that's now hidden. Move it out, and recompute what
    /// it reveals.
    pub(super) fn leave_front_matter(&self) {
        if self.keep_cursor_out_of_front_matter() {
            self.update_active();
        }
    }

    /// ED-05: a cursor inside hidden front matter moves to the first body
    /// position. Returns true if it moved.
    pub(super) fn keep_cursor_out_of_front_matter(&self) -> bool {
        let Some(fm) = self.hidden_front_matter() else {
            return false;
        };
        let b = &self.buffer;
        let insert = b.iter_at_mark(&b.get_insert());
        let bound = b.iter_at_mark(&b.selection_bound());
        if to_pos(&insert) >= fm.end {
            return false;
        }
        // A selection over all of it (Ctrl+A) may start there.
        let (a, z) = (
            to_pos(&insert).min(to_pos(&bound)),
            to_pos(&insert).max(to_pos(&bound)),
        );
        if a <= fm.start && z >= fm.end {
            return false;
        }
        let body = self.iter(fm.end);
        if insert == body {
            return false; // already as far as it can go (end of buffer)
        }
        self.state.borrow_mut().guarding = true;
        if insert == bound {
            b.place_cursor(&body);
        } else {
            b.move_mark(&b.get_insert(), &body);
        }
        self.state.borrow_mut().guarding = false;
        true
    }
}
