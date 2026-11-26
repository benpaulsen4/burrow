//! ED-21: find in note. A `GtkSourceSearchContext` finds the matches: the
//! G2 audit (docs/editor-notes.md) found that it only walks buffer
//! iterators, never `gtk_text_view_get_iter_at_location` (§6.1 G2). Its own
//! highlighting is off (`highlight` false): the editor has no style scheme,
//! so the matches are drawn by Burrow's match layer (`LiveView::set_matches`,
//! as the sidebar search's are, NAV-05).
//!
//! The current match is selected in the buffer, which reveals the syntax of
//! the element it is in (ED-03), and scrolled into view (§6.1 G10). With the
//! properties block showing, a match in the hidden front matter is its
//! property row's instead (§20): stepping onto it selects nothing, and the
//! pane highlights and scrolls to the row. A match in a key, a delimiter or
//! a comment of hidden front matter isn't counted.

use super::{LiveEditor, WeakEditor, to_pos};
use burrow_core::markdown::{Pos, Range};
use burrow_core::search::front_value_keys;
use relm4::gtk::{glib, prelude::*};
use sourceview5::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

/// One match: where it is in the text, and the property row it belongs to
/// when it is in a value of hidden front matter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub range: Range,
    pub row: Option<String>,
}

/// Hears that the matches or the current one changed. `moved` is true when
/// the current match was stepped to (or jumped to as the text was typed),
/// so a row match's row should scroll into view.
type ChangeHandler = Rc<dyn Fn(bool)>;

/// What an edit did to the text, for moving the matches along until the
/// search context has found them again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    /// Text inserted at `at`: `lines` line breaks, and `tail` bytes after
    /// the last one (all of it, without a break).
    Insert { at: Pos, lines: i32, tail: i32 },
    /// The text from `from` to `to` deleted.
    Delete { from: Pos, to: Pos },
}

impl Edit {
    pub(crate) fn insert(at: Pos, text: &str) -> Edit {
        // GTK's line breaks: \n, \r\n, \r and U+2029 (ED-01 keeps them all).
        let mut lines = 0;
        let mut tail = 0;
        let mut chars = text.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            let brk = match c {
                '\r' => {
                    if chars.peek().is_some_and(|(_, n)| *n == '\n') {
                        chars.next();
                        i + 2
                    } else {
                        i + 1
                    }
                }
                '\n' => i + 1,
                '\u{2029}' => i + c.len_utf8(),
                _ => continue,
            };
            lines += 1;
            tail = brk;
        }
        Edit::Insert {
            at,
            lines,
            tail: (text.len() - tail) as i32,
        }
    }

    /// Where `p` is after the edit, or `None` if the edit took it.
    fn map(self, p: Pos) -> Option<Pos> {
        match self {
            Edit::Insert { at, lines, tail } => Some(if p < at {
                p
            } else if p.line == at.line {
                if lines == 0 {
                    Pos::new(p.line, p.col + tail)
                } else {
                    Pos::new(p.line + lines, p.col - at.col + tail)
                }
            } else {
                Pos::new(p.line + lines, p.col)
            }),
            Edit::Delete { from, to } => {
                if p <= from {
                    Some(p)
                } else if p < to {
                    None
                } else if p.line == to.line {
                    Some(Pos::new(from.line, from.col + p.col - to.col))
                } else {
                    Some(Pos::new(p.line - (to.line - from.line), p.col))
                }
            }
        }
    }

    /// `r` after the edit, or `None` if the edit was inside it (the search
    /// context finds what is there now).
    pub(crate) fn shift(self, r: Range) -> Option<Range> {
        let (a, b) = match self {
            Edit::Insert { at, .. } => (at, at),
            Edit::Delete { from, to } => (from, to),
        };
        if r.end <= a {
            Some(r)
        } else if r.start >= b {
            Some(Range::new(self.map(r.start)?, self.map(r.end)?))
        } else {
            None
        }
    }
}

/// Which match Next (`forward`) or Previous goes to, among `spots` in text
/// order. From `current` when it is still where the user left it
/// (`on_current`: its text is still selected, or it is a row); otherwise
/// from the selection (`sel`, start and end): the first match after it, or
/// the last before it. Wraps around.
pub(crate) fn next_index(
    spots: &[Range],
    current: Option<usize>,
    on_current: bool,
    sel: (Pos, Pos),
    forward: bool,
) -> Option<usize> {
    let n = spots.len();
    if n == 0 {
        return None;
    }
    if let Some(i) = current.filter(|i| on_current && *i < n) {
        return Some(if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        });
    }
    let (a, b) = sel;
    Some(if forward {
        spots.iter().position(|r| r.start >= b).unwrap_or(0)
    } else {
        spots.iter().rposition(|r| r.start < a).unwrap_or(n - 1)
    })
}

/// "N of M" (or "M matches", "No matches"): the find bar's count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    /// The current match, counted from 1.
    pub current: Option<usize>,
    pub total: usize,
}

struct Shared {
    editor: WeakEditor,
    settings: sourceview5::SearchSettings,
    /// The search, while the bar is open.
    ctx: RefCell<Option<sourceview5::SearchContext>>,
    /// The matches, in text order.
    spots: RefCell<Vec<Spot>>,
    current: Cell<Option<usize>>,
    /// The text was typed: once its matches are in, go to the first at or
    /// after `anchor`.
    jump: Cell<bool>,
    anchor: Cell<Pos>,
    on_change: RefCell<Option<ChangeHandler>>,
    /// The buffer's insert and delete handlers that move the matches.
    handlers: RefCell<Vec<glib::SignalHandlerId>>,
}

/// One note's find in note (ED-21). Cheap to clone.
#[derive(Clone)]
pub struct Finder(Rc<Shared>);

impl Finder {
    pub fn new(editor: &LiveEditor) -> Finder {
        let settings = sourceview5::SearchSettings::new();
        // Case-insensitive, literal text (no regex, no escapes), and the
        // finder wraps around itself. Hidden text is searched too (its
        // default is visible text only): a match there reveals its element
        // (ED-21), and what is hidden depends on where the cursor is.
        settings.set_case_sensitive(false);
        settings.set_visible_only(false);
        settings.set_regex_enabled(false);
        settings.set_wrap_around(false);
        settings.set_at_word_boundaries(false);
        Finder(Rc::new(Shared {
            editor: editor.downgrade(),
            settings,
            ctx: RefCell::default(),
            spots: RefCell::default(),
            current: Cell::new(None),
            jump: Cell::new(false),
            anchor: Cell::new(Pos::default()),
            on_change: RefCell::default(),
            handlers: RefCell::default(),
        }))
    }

    /// `f` hears every change to the matches or the current one.
    pub fn connect_changed(&self, f: impl Fn(bool) + 'static) {
        *self.0.on_change.borrow_mut() = Some(Rc::new(f));
    }

    pub fn is_active(&self) -> bool {
        self.0.ctx.borrow().is_some()
    }

    /// Start finding (the bar opened). Typing goes to the first match at
    /// or after `anchor`.
    pub fn start(&self, anchor: Pos) {
        self.0.anchor.set(anchor);
        if self.is_active() {
            return;
        }
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        let buffer = ed.buffer().clone();
        // `highlight` false at construction: with it on and no style scheme,
        // GtkSourceView warns that it has no match style.
        let ctx = sourceview5::SearchContext::builder()
            .buffer(&buffer)
            .settings(&self.0.settings)
            .highlight(false)
            .build();
        let weak = Rc::downgrade(&self.0);
        ctx.connect_occurrences_count_notify(move |c| {
            // -1 while the context is still scanning; it notifies again.
            if c.occurrences_count() >= 0
                && let Some(s) = weak.upgrade()
            {
                Finder(s).refresh();
            }
        });
        *self.0.ctx.borrow_mut() = Some(ctx);
        ed.set_find_active(true);
        // The matches move with an edit until the context, which re-scans
        // the edited lines in an idle, has found them again: no flicker.
        // Both run before the buffer's own handler, while the iterators
        // still describe the text before the edit.
        let weak = Rc::downgrade(&self.0);
        let ins = buffer.connect_insert_text(move |_, at, text| {
            shift_all(&weak, Edit::insert(to_pos(at), text));
        });
        let weak = Rc::downgrade(&self.0);
        let del = buffer.connect_delete_range(move |_, a, b| {
            let (a, b) = (to_pos(a).min(to_pos(b)), to_pos(a).max(to_pos(b)));
            shift_all(&weak, Edit::Delete { from: a, to: b });
        });
        self.0.handlers.borrow_mut().extend([ins, del]);
    }

    /// Stop finding (the bar closed): no matches drawn, and an edit clears
    /// matches as before. The selection stays.
    pub fn stop(&self) {
        let Some(ctx) = self.0.ctx.borrow_mut().take() else {
            return;
        };
        // Dropping the last reference disposes the context, which takes its
        // tag out of the buffer.
        drop(ctx);
        self.0.spots.borrow_mut().clear();
        self.0.current.set(None);
        self.0.jump.set(false);
        if let Some(ed) = self.0.editor.upgrade() {
            for h in self.0.handlers.take() {
                ed.buffer().disconnect(h);
            }
            ed.set_find_active(false);
            ed.view().set_matches(Vec::new());
            ed.view().set_current_match(None);
        }
        self.emit(false);
    }

    /// Search for `text` (as typed: case-insensitive, literal), and go to
    /// the first match at or after the anchor once they are found.
    pub fn set_text(&self, text: &str) {
        if !self.is_active() {
            return;
        }
        let text = (!text.is_empty()).then_some(text);
        self.0.jump.set(text.is_some());
        let same = self.0.settings.search_text().as_deref() == text;
        if !same {
            // The old matches go now; the new ones come when the context
            // has scanned (`occurrences-count`).
            self.0.spots.borrow_mut().clear();
            self.0.current.set(None);
            self.draw();
            self.emit(false);
            self.0.settings.set_search_text(text);
        }
        // The same text isn't scanned again, and no text has no matches:
        // neither waits for the context.
        if same || text.is_none() {
            self.refresh();
        }
    }

    /// The text being found ("" for none).
    pub fn text(&self) -> String {
        (self.0.settings.search_text())
            .map(|t| t.to_string())
            .unwrap_or_default()
    }

    /// The matches, in text order.
    pub fn spots(&self) -> Vec<Spot> {
        self.0.spots.borrow().clone()
    }

    /// The current match.
    pub fn current(&self) -> Option<Spot> {
        let i = self.0.current.get()?;
        self.0.spots.borrow().get(i).cloned()
    }

    pub fn count(&self) -> Count {
        Count {
            current: self.0.current.get().map(|i| i + 1),
            total: self.0.spots.borrow().len(),
        }
    }

    /// Next (Enter, Ctrl+G) or previous (Shift+Enter, Ctrl+Shift+G) match,
    /// wrapping around.
    pub fn step(&self, forward: bool) {
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        let (a, b) = selection(&ed);
        let on_current = self
            .current()
            .is_some_and(|s| s.row.is_some() || (s.range.start == a && s.range.end == b));
        let ranges: Vec<Range> = self.0.spots.borrow().iter().map(|s| s.range).collect();
        let i = next_index(&ranges, self.0.current.get(), on_current, (a, b), forward);
        self.go(&ed, i);
    }

    /// Find the matches again: the context has scanned, Show Markdown
    /// Syntax was switched, or the text was typed again.
    pub fn refresh(&self) {
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        let Some(ctx) = self.0.ctx.borrow().clone() else {
            return;
        };
        let was = self.current().map(|s| s.range);
        let ranges = if self.0.settings.search_text().is_some() {
            occurrences(&ctx, ed.buffer())
        } else {
            Vec::new()
        };
        let spots = classify(&ed, ranges);
        let current = was.and_then(|r| spots.iter().position(|s| s.range == r));
        *self.0.spots.borrow_mut() = spots;
        self.0.current.set(current);
        if self.0.jump.replace(false) {
            let anchor = self.0.anchor.get();
            let ranges: Vec<Range> = self.0.spots.borrow().iter().map(|s| s.range).collect();
            let i = next_index(&ranges, None, false, (anchor, anchor), true);
            self.go(&ed, i);
        } else {
            self.draw();
            self.emit(false);
        }
    }

    /// Make match `i` the current one: select it and scroll to it, or, for
    /// a row's match, leave the text alone (the pane shows the row).
    fn go(&self, ed: &LiveEditor, i: Option<usize>) {
        self.0.current.set(i);
        if let Some(spot) = self.current() {
            let b = ed.buffer();
            if spot.row.is_none() {
                let v = ed.view();
                b.select_range(&v.iter_at(spot.range.end), &v.iter_at(spot.range.start));
                v.scroll_into_view(spot.range.start);
            } else {
                // The row shows the match: an earlier match's text doesn't
                // stay selected.
                let (a, z) = selection(ed);
                if a != z {
                    b.place_cursor(&ed.view().iter_at(a));
                }
            }
        }
        self.draw();
        self.emit(true);
    }

    /// Hand the text matches to the match layer.
    fn draw(&self) {
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        let spots = self.0.spots.borrow();
        let text: Vec<Range> = (spots.iter())
            .filter(|s| s.row.is_none())
            .map(|s| s.range)
            .collect();
        let current = (self.0.current.get())
            .and_then(|i| spots.get(i))
            .filter(|s| s.row.is_none())
            .map(|s| s.range);
        ed.view().set_matches(text);
        ed.view().set_current_match(current);
    }

    fn emit(&self, moved: bool) {
        let f = self.0.on_change.borrow().clone();
        if let Some(f) = f {
            f(moved);
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        if let Some(ed) = self.editor.upgrade() {
            for h in self.handlers.take() {
                ed.buffer().disconnect(h);
            }
        }
    }
}

/// An edit is on its way into the buffer: move the matches with it.
fn shift_all(weak: &Weak<Shared>, edit: Edit) {
    let Some(s) = weak.upgrade() else { return };
    let current = s.current.get();
    let mut kept = None;
    let spots: Vec<Spot> = {
        let old = s.spots.borrow();
        (old.iter().enumerate())
            .filter_map(|(i, spot)| {
                let range = edit.shift(spot.range)?;
                Some((
                    i,
                    Spot {
                        range,
                        row: spot.row.clone(),
                    },
                ))
            })
            .enumerate()
            .map(|(j, (i, spot))| {
                if Some(i) == current {
                    kept = Some(j);
                }
                spot
            })
            .collect()
    };
    *s.spots.borrow_mut() = spots;
    s.current.set(kept);
    Finder(s).draw();
}

/// The selection's start and end (both the cursor when there is none).
fn selection(ed: &LiveEditor) -> (Pos, Pos) {
    let b = ed.buffer();
    let c = to_pos(&b.iter_at_mark(&b.get_insert()));
    let s = to_pos(&b.iter_at_mark(&b.selection_bound()));
    (c.min(s), c.max(s))
}

/// Every match the context has found, in text order. Called once it has
/// scanned the whole buffer, so `forward` follows its tag and doesn't search.
fn occurrences(ctx: &sourceview5::SearchContext, buffer: &sourceview5::Buffer) -> Vec<Range> {
    let mut out = Vec::new();
    let mut it = buffer.start_iter();
    while let Some((start, end, wrapped)) = ctx.forward(&it) {
        // The settings don't wrap; this is a guard.
        if wrapped || end <= it && !out.is_empty() {
            break;
        }
        out.push(Range::new(to_pos(&start), to_pos(&end)));
        it = end;
    }
    out
}

/// §20: with the front matter hidden (the properties block shows it), a
/// match in a value is that row's, and a match anywhere else in it (a key,
/// a delimiter, a comment) isn't counted. Elsewhere a match is text.
fn classify(ed: &LiveEditor, ranges: Vec<Range>) -> Vec<Spot> {
    let front = ed.hidden_front_matter();
    let in_front = |r: &Range| front.is_some_and(|f| r.start < f.end);
    if !ranges.iter().any(in_front) {
        return (ranges.into_iter())
            .map(|range| Spot { range, row: None })
            .collect();
    }
    let b = ed.buffer();
    let offsets: Vec<usize> = (ranges.iter())
        .filter(|r| in_front(r))
        .map(|r| {
            b.text(&b.start_iter(), &ed.view().iter_at(r.start), true)
                .len()
        })
        .collect();
    let mut keys = front_value_keys(&ed.text(), &offsets).into_iter();
    (ranges.into_iter())
        .filter_map(|range| {
            if in_front(&range) {
                let key = keys.next().flatten()?;
                Some(Spot {
                    range,
                    row: Some(key),
                })
            } else {
                Some(Spot { range, row: None })
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l1: i32, c1: i32, l2: i32, c2: i32) -> Range {
        Range::new(Pos::new(l1, c1), Pos::new(l2, c2))
    }

    #[test]
    fn an_insert_counts_its_line_breaks_and_tail() {
        let at = Pos::new(2, 3);
        assert_eq!(
            Edit::insert(at, "ab"),
            Edit::Insert {
                at,
                lines: 0,
                tail: 2
            }
        );
        assert_eq!(
            Edit::insert(at, "a\nbc\r\nd\re\u{2029}fgh"),
            Edit::Insert {
                at,
                lines: 4,
                tail: 3
            }
        );
        assert_eq!(
            Edit::insert(at, "é\n"),
            Edit::Insert {
                at,
                lines: 1,
                tail: 0
            }
        );
    }

    #[test]
    fn matches_move_with_an_insert() {
        let e = Edit::insert(Pos::new(1, 4), "xy");
        // Before it, on its line and after, or on a later line.
        assert_eq!(e.shift(r(1, 0, 1, 4)), Some(r(1, 0, 1, 4)));
        assert_eq!(e.shift(r(1, 4, 1, 7)), Some(r(1, 6, 1, 9)));
        assert_eq!(e.shift(r(2, 1, 2, 3)), Some(r(2, 1, 2, 3)));
        assert_eq!(e.shift(r(0, 1, 0, 3)), Some(r(0, 1, 0, 3)));
        // Inside it: found again by the context.
        assert_eq!(e.shift(r(1, 2, 1, 6)), None);
        let e = Edit::insert(Pos::new(1, 4), "a\nbc");
        assert_eq!(e.shift(r(1, 5, 1, 8)), Some(r(2, 3, 2, 6)));
        assert_eq!(e.shift(r(3, 0, 3, 2)), Some(r(4, 0, 4, 2)));
    }

    #[test]
    fn matches_move_with_a_delete() {
        let e = Edit::Delete {
            from: Pos::new(1, 2),
            to: Pos::new(3, 5),
        };
        assert_eq!(e.shift(r(1, 0, 1, 2)), Some(r(1, 0, 1, 2)));
        assert_eq!(e.shift(r(3, 5, 3, 9)), Some(r(1, 2, 1, 6)));
        assert_eq!(e.shift(r(4, 1, 4, 3)), Some(r(2, 1, 2, 3)));
        assert_eq!(e.shift(r(2, 0, 2, 4)), None);
        assert_eq!(e.shift(r(1, 1, 1, 4)), None);
        let e = Edit::Delete {
            from: Pos::new(0, 1),
            to: Pos::new(0, 3),
        };
        assert_eq!(e.shift(r(0, 4, 0, 6)), Some(r(0, 2, 0, 4)));
        assert_eq!(e.shift(r(1, 4, 1, 6)), Some(r(1, 4, 1, 6)));
    }

    #[test]
    fn next_and_previous_wrap_and_follow_the_cursor() {
        let spots = [r(0, 0, 0, 2), r(2, 0, 2, 2), r(5, 3, 5, 5)];
        let at = |l, c| (Pos::new(l, c), Pos::new(l, c));
        // From the current match.
        assert_eq!(next_index(&spots, Some(0), true, at(9, 9), true), Some(1));
        assert_eq!(next_index(&spots, Some(2), true, at(0, 0), true), Some(0));
        assert_eq!(next_index(&spots, Some(0), true, at(9, 9), false), Some(2));
        // The user moved: from the cursor, or the selection's ends.
        assert_eq!(next_index(&spots, Some(0), false, at(3, 0), true), Some(2));
        assert_eq!(next_index(&spots, Some(0), false, at(3, 0), false), Some(1));
        assert_eq!(next_index(&spots, None, false, at(6, 0), true), Some(0));
        assert_eq!(next_index(&spots, None, false, at(0, 0), false), Some(2));
        assert_eq!(next_index(&spots, None, false, at(0, 0), true), Some(0));
        let sel = (Pos::new(2, 0), Pos::new(2, 2));
        assert_eq!(next_index(&spots, None, false, sel, true), Some(2));
        assert_eq!(next_index(&spots, None, false, sel, false), Some(0));
        assert_eq!(next_index(&[], None, false, at(0, 0), true), None);
    }
}
