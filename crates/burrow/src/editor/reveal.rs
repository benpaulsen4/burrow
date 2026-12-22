//! What is revealed (spec ED-03, ED-04, ED-12, PERF-04).
//!
//! An element's syntax shows while the cursor or selection is in it or next
//! to it, and hides again when it leaves. A held mouse button holds changes
//! back until its release, so the text never shifts under the pointer; a
//! move by lines into a collapsed table lands on its first or last row; the
//! cursor is kept out of hidden front matter (`front_guard.rs`).

use super::{Inner, overlays, to_pos, view};
use burrow_core::markdown::{Caret, Cursor, ElementKind, Pos, Widget, active_elements};
use relm4::gtk::{self, glib, prelude::*};
use std::rc::Rc;

impl Inner {
    /// ED-03, ED-04, ED-12: the cursor and pointer signals that decide what
    /// is revealed, and the focus controller.
    pub(super) fn install_reveal(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.buffer
            .connect_notify_local(Some("cursor-position"), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.update_active();
                }
            });
        let w = Rc::downgrade(self);
        self.buffer.connect_mark_set(move |b, _, mark| {
            if mark == &b.selection_bound()
                && let Some(i) = w.upgrade()
            {
                i.update_active();
            }
        });
        // ED-04: while a button is held (a click or a drag selection), the
        // text mustn't shift under the pointer. A legacy controller sees
        // presses and releases without claiming them, whoever handles them.
        let pointer = gtk::EventControllerLegacy::new();
        pointer.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        pointer.connect_event(move |_, event| {
            if let Some(i) = w.upgrade() {
                match event.event_type() {
                    gtk::gdk::EventType::ButtonPress => {
                        i.links.press_at.set(event.position());
                        i.set_pointer_down(true);
                    }
                    gtk::gdk::EventType::ButtonRelease => {
                        i.set_pointer_down(false);
                        // ED-10: a click on a link follows it on release.
                        if let Some(b) = event.downcast_ref::<gtk::gdk::ButtonEvent>() {
                            i.link_released(b.button(), i.links.press_at.get(), event.position());
                        }
                    }
                    _ => {}
                }
            }
            glib::Propagation::Proceed
        });
        self.view.add_controller(pointer);
        // ED-12: note keyboard moves by lines, so the cursor can be sent
        // into a collapsed table instead of jumping over it (§6.1 G6). The
        // handler runs before the default one, which moves the cursor.
        let w = Rc::downgrade(self);
        self.view
            .connect_move_cursor(move |_, step, count, extend| {
                if let Some(i) = w.upgrade()
                    && !extend
                    && matches!(
                        step,
                        gtk::MovementStep::DisplayLines | gtk::MovementStep::Paragraphs
                    )
                {
                    i.state.borrow_mut().line_move = Some(count.signum());
                }
            });
        // After the default handler has run, the move is over: a move that
        // went nowhere sends no notify, and mustn't leave `line_move` for the
        // next, unrelated cursor change.
        let w = Rc::downgrade(self);
        self.view.connect_local("move-cursor", true, move |_| {
            if let Some(i) = w.upgrade() {
                i.state.borrow_mut().line_move = None;
            }
            None
        });
        // ED-04: a lost release (focus leaves mid-click) mustn't leave
        // reveal deferred for good.
        let focus = gtk::EventControllerFocus::new();
        let w = Rc::downgrade(self);
        focus.connect_leave(move |_| {
            if let Some(i) = w.upgrade() {
                i.set_pointer_down(false);
                // ED-14: the hint bar is for a table being edited.
                i.end_table_hint();
                // ED-15: the picker closes, changing nothing.
                i.close_callout_picker();
                // ED-13: so does the insert menu.
                i.close_insert_menu();
            }
        });
        let w = Rc::downgrade(self);
        focus.connect_enter(move |_| {
            if let Some(i) = w.upgrade() {
                // ED-14: back in a table, its hint bar returns.
                i.resume_table_hint();
            }
        });
        self.view.add_controller(focus);
    }

    /// The cursor or selection, as the reveal rules see it.
    pub(super) fn cursor(&self) -> Cursor {
        let b = &self.buffer;
        let c = b.iter_at_mark(&b.get_insert());
        let s = b.iter_at_mark(&b.selection_bound());
        if c == s {
            Cursor::Caret(Caret::new(to_pos(&c), &view::line_str(&c)))
        } else {
            Cursor::Selection(to_pos(&c), to_pos(&s))
        }
    }

    pub(super) fn set_pointer_down(&self, down: bool) {
        let apply = {
            let mut st = self.state.borrow_mut();
            st.pointer_down = down;
            !down && std::mem::take(&mut st.deferred)
        };
        if apply {
            self.update_active();
        }
    }

    /// ED-12, §6.1 G6: a collapsed table has no visible line to stop on,
    /// so moving down by a line jumps over it. Send the cursor to its first
    /// row when moving down, or its last row when moving up, instead.
    /// Returns true if it moved.
    fn redirect_into_table(&self) -> bool {
        let b = &self.buffer;
        let insert = b.iter_at_mark(&b.get_insert());
        let c = to_pos(&insert);
        let (prev, dir, stale) = {
            let mut st = self.state.borrow_mut();
            let prev = st.last_cursor.replace(c);
            let dir = st.line_move.take();
            (prev, dir, st.scheduled || st.pointer_down)
        };
        let (Some(prev), Some(dir)) = (prev, dir) else {
            return false;
        };
        if stale || insert != b.iter_at_mark(&b.selection_bound()) {
            return false;
        }
        let target = {
            let st = self.state.borrow();
            st.model.widgets.iter().find_map(|w| match w {
                Widget::Table {
                    element,
                    first_line: first,
                    last_line: last,
                    ..
                } if !st.active.get(*element).copied().unwrap_or(true) => {
                    if dir > 0 && prev.line < *first && c.line >= *first && c.line != *first {
                        Some(Pos::new(*first, 0))
                    } else if dir < 0 && prev.line > *last && c.line <= *last && c.line != *last {
                        Some(Pos::new(*last, 0))
                    } else {
                        None
                    }
                }
                _ => None,
            })
        };
        let Some(p) = target else { return false };
        self.state.borrow_mut().last_cursor = Some(p);
        b.place_cursor(&self.iter(p));
        true
    }

    /// Recompute the active set after a cursor or selection change, and
    /// show or hide only the markers that changed (PERF-04).
    pub(super) fn update_active(&self) {
        if self.state.borrow().guarding {
            return; // the guard is moving the cursor; it recomputes after
        }
        // Moving the cursor re-enters this only while `guarding`, so the
        // active set is recomputed below, once, after the move.
        self.keep_cursor_out_of_front_matter();
        if self.redirect_into_table() {
            return; // moving the cursor re-enters this
        }
        let new = {
            let mut st = self.state.borrow_mut();
            if st.scheduled {
                return; // a re-parse is coming and recomputes everything
            }
            if st.pointer_down {
                st.deferred = true;
                return;
            }
            if self.left_open_front_matter(&st) {
                drop(st);
                if let Some(me) = self.me.borrow().upgrade() {
                    Self::schedule(&me);
                }
                return;
            }
            active_elements(&st.model, self.cursor())
        };
        // ED-14: the cursor may have come into or left a table.
        self.track_table();
        let changed: Vec<usize> = {
            let st = self.state.borrow();
            new.iter()
                .zip(&st.active)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(i, _)| i)
                .collect()
        };
        if changed.is_empty() {
            return;
        }
        self.state.borrow_mut().active = new;
        let st = self.state.borrow();
        let mut decos_changed = false;
        for &i in &changed {
            let el = &st.model.elements[i];
            let shown = Self::shown(&st, i);
            for (k, m) in el.markers.iter().enumerate() {
                // Only the tags that differ between shown and hidden change.
                let now = self.marker_tags(&st, i, k, shown);
                let before = self.marker_tags(&st, i, k, !shown);
                for ((tag, wanted), (_, was)) in now.into_iter().zip(before) {
                    if wanted != was {
                        if wanted {
                            self.apply(tag, *m);
                        } else {
                            self.unapply(tag, *m);
                        }
                    }
                }
            }
            for (room, r, wanted) in self.rooms(&st, i) {
                if wanted {
                    self.apply(&room, r);
                } else {
                    self.unapply(&room, r);
                }
            }
            // Showing or hiding syntax changes the space on the lines it
            // touches: a table's room, an image's side, a fence line that
            // collapses (its space moves to the next line), and whether a
            // widget's line holds hidden text.
            let (top, bottom) = (el.range.start.line, el.range.end.line);
            // The line before the end can be the last one that shows (a
            // hidden closing fence), which takes the empty last line's
            // space (§6.1 G14).
            let mut lines = vec![top, top + 1, bottom - 1, bottom, bottom + 1];
            lines.extend(
                st.index
                    .widgets_on(top, bottom)
                    .flat_map(|wi| [overlays::anchor_line(&st.model.widgets[wi])].into_iter())
                    .flat_map(|l| [l, l + 1]),
            );
            lines.sort_unstable();
            lines.dedup();
            self.restyle_pills(&st, top, bottom);
            for l in lines {
                self.refresh_space_line(&st, l);
            }
            decos_changed |= el.kind.is_code_block()
                || matches!(
                    el.kind,
                    ElementKind::ListItem
                        | ElementKind::Rule
                        | ElementKind::Callout
                        | ElementKind::Table
                );
        }
        drop(st);
        self.sync_widgets_of(&changed);
        if decos_changed {
            self.refresh_decos();
        }
        self.schedule_position();
    }
}
