//! ED-21: find in note. It matches as the vault search does (NAV-05; §20,
//! "Find in note matches as vault search does"): Burrow's own matcher,
//! `burrow_core::search`, case- and accent-folded, words and "quoted
//! phrases" as a vault query, and across formatting marks once the core
//! does that (§20). The matches are drawn by Burrow's match layer
//! (`LiveView::set_matches`), as the sidebar search's are.
//!
//! The current match is selected in the buffer, which reveals the syntax of
//! the element it is in (ED-03), and scrolled into view (§6.1 G10). With the
//! properties block showing, a match in the hidden front matter is its
//! property row's instead (§20): stepping onto it selects nothing, and the
//! pane highlights and scrolls to the row. Front-matter keys aren't
//! searched (NAV-05).
//!
//! An edit moves the drawn matches along at once; matching runs again
//! after a pause in the edits (`REFIND_DELAY`), off the keystroke path
//! (PERF-01).

use super::{LiveEditor, WeakEditor, to_pos};
use burrow_core::markdown::{Pos, Range};
use burrow_core::search::{Query, matches_in};
use relm4::gtk::{glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// How long after the last edit the note is matched again.
const REFIND_DELAY: Duration = Duration::from_millis(150);

/// One match, as the core's `match_groups` gives it: its line, its visible
/// pieces (bytes in the line; several when it spans formatting marks), and
/// the property whose value holds it.
// TODO(core merge): delete `MatchGroup` and `match_groups` below and use
// `burrow_core::search::{MatchGroup, match_groups}` once the core branch
// that adds them is merged into m6-draft.
pub struct MatchGroup {
    pub line: i32,
    pub ranges: Vec<std::ops::Range<usize>>,
    pub property: Option<String>,
}

/// Shim over `matches_in` until the core's `match_groups` lands: one piece
/// per match. TODO(core merge): delete.
fn match_groups(text: &str, query: &Query) -> Vec<MatchGroup> {
    (matches_in(text, query).into_iter())
        .map(|(line, r, property)| MatchGroup {
            line,
            ranges: vec![r],
            property,
        })
        .collect()
}

/// One match: where it is in the text (`range`, from its first piece's
/// start to its last piece's end: what is selected), the pieces drawn, and
/// the property row it belongs to when it is in a value of hidden front
/// matter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub range: Range,
    pub pieces: Vec<Range>,
    pub row: Option<String>,
}

/// Hears that the matches or the current one changed. `moved` is true when
/// the current match was stepped to (or jumped to as the text was typed),
/// so a row match's row should scroll into view.
type ChangeHandler = Rc<dyn Fn(bool)>;

/// What an edit did to the text, for moving the matches along until they
/// are found again.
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

    /// `r` after the edit, or `None` if the edit was inside it (matching
    /// again finds what is there now).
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
    /// Finding (the bar is open).
    active: Cell<bool>,
    /// The text being found, as typed.
    text: RefCell<String>,
    /// The matches, in text order.
    spots: RefCell<Vec<Spot>>,
    current: Cell<Option<usize>>,
    /// Where typing searches from: the first match at or after it becomes
    /// current.
    anchor: Cell<Pos>,
    on_change: RefCell<Option<ChangeHandler>>,
    /// The buffer's insert and delete handlers that move the matches.
    handlers: RefCell<Vec<glib::SignalHandlerId>>,
    /// The pending match-again after an edit.
    refind: RefCell<Option<glib::SourceId>>,
}

/// One note's find in note (ED-21). Cheap to clone.
#[derive(Clone)]
pub struct Finder(Rc<Shared>);

impl Finder {
    pub fn new(editor: &LiveEditor) -> Finder {
        Finder(Rc::new(Shared {
            editor: editor.downgrade(),
            active: Cell::new(false),
            text: RefCell::default(),
            spots: RefCell::default(),
            current: Cell::new(None),
            anchor: Cell::new(Pos::default()),
            on_change: RefCell::default(),
            handlers: RefCell::default(),
            refind: RefCell::default(),
        }))
    }

    /// `f` hears every change to the matches or the current one.
    pub fn connect_changed(&self, f: impl Fn(bool) + 'static) {
        *self.0.on_change.borrow_mut() = Some(Rc::new(f));
    }

    pub fn is_active(&self) -> bool {
        self.0.active.get()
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
        self.0.active.set(true);
        ed.set_find_active(true);
        // The matches move with an edit until they are found again after a
        // pause: no flicker, and no matching on the keystroke path. Both
        // run before the buffer's own handler, while the iterators still
        // describe the text before the edit.
        let buffer = ed.buffer().clone();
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
        if !self.0.active.replace(false) {
            return;
        }
        self.cancel_refind();
        self.0.spots.borrow_mut().clear();
        self.0.current.set(None);
        if let Some(ed) = self.0.editor.upgrade() {
            for h in self.0.handlers.take() {
                ed.buffer().disconnect(h);
            }
            ed.set_find_active(false);
            ed.view().set_matches(Vec::new());
            ed.view().set_current_match(Vec::new());
        }
        self.emit(false);
    }

    /// Find `text` (a vault search query), and go to the first match at or
    /// after the anchor.
    pub fn set_text(&self, text: &str) {
        if !self.is_active() {
            return;
        }
        *self.0.text.borrow_mut() = text.to_string();
        self.0.current.set(None);
        self.find(true);
    }

    /// The text being found ("" for none).
    pub fn text(&self) -> String {
        self.0.text.borrow().clone()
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

    /// Find the matches again, keeping the current one: an edit paused, or
    /// Show Markdown Syntax was switched.
    pub fn refresh(&self) {
        if self.is_active() {
            self.cancel_refind();
            self.find(false);
        }
    }

    /// Match the note's text. `jump`: the text was typed, so the first
    /// match at or after the anchor becomes current (and is selected);
    /// otherwise the current match stays current if it is still there.
    fn find(&self, jump: bool) {
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        let was = self.current().map(|s| s.range);
        let query = Query::parse(&self.0.text.borrow());
        let groups = if query.is_empty() {
            Vec::new()
        } else {
            match_groups(&ed.text(), &query)
        };
        let spots = spots(groups, ed.hidden_front_matter());
        let current = was.and_then(|r| spots.iter().position(|s| s.range == r));
        *self.0.spots.borrow_mut() = spots;
        self.0.current.set(current);
        if jump && !query.is_empty() {
            let anchor = self.0.anchor.get();
            let ranges: Vec<Range> = self.0.spots.borrow().iter().map(|s| s.range).collect();
            let i = next_index(&ranges, None, false, (anchor, anchor), true);
            self.go(&ed, i);
        } else {
            self.draw();
            self.emit(false);
        }
    }

    /// Match again once the edits pause.
    fn schedule_refind(&self) {
        self.cancel_refind();
        let weak = Rc::downgrade(&self.0);
        let id = glib::timeout_add_local_once(REFIND_DELAY, move || {
            if let Some(s) = weak.upgrade() {
                // It has run: its id must not be removed again.
                s.refind.take();
                Finder(s).refresh();
            }
        });
        *self.0.refind.borrow_mut() = Some(id);
    }

    fn cancel_refind(&self) {
        if let Some(id) = self.0.refind.take() {
            id.remove();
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

    /// Hand the text matches' pieces to the match layer.
    fn draw(&self) {
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        let spots = self.0.spots.borrow();
        let text: Vec<Range> = (spots.iter())
            .filter(|s| s.row.is_none())
            .flat_map(|s| s.pieces.iter().copied())
            .collect();
        let current = (self.0.current.get())
            .and_then(|i| spots.get(i))
            .filter(|s| s.row.is_none())
            .map(|s| s.pieces.clone())
            .unwrap_or_default();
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
        if let Some(id) = self.refind.take() {
            id.remove();
        }
        if let Some(ed) = self.editor.upgrade() {
            for h in self.handlers.take() {
                ed.buffer().disconnect(h);
            }
        }
    }
}

/// An edit is on its way into the buffer: move the matches with it, and
/// match again once the edits pause.
fn shift_all(weak: &Weak<Shared>, edit: Edit) {
    let Some(s) = weak.upgrade() else { return };
    let current = s.current.get();
    let mut kept = None;
    let spots: Vec<Spot> = {
        let old = s.spots.borrow();
        (old.iter().enumerate())
            .filter_map(|(i, spot)| {
                let range = edit.shift(spot.range)?;
                let pieces = (spot.pieces.iter())
                    .map(|p| edit.shift(*p))
                    .collect::<Option<Vec<Range>>>()?;
                Some((
                    i,
                    Spot {
                        range,
                        pieces,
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
    let f = Finder(s);
    f.draw();
    f.schedule_refind();
}

/// The selection's start and end (both the cursor when there is none).
fn selection(ed: &LiveEditor) -> (Pos, Pos) {
    let b = ed.buffer();
    let c = to_pos(&b.iter_at_mark(&b.get_insert()));
    let s = to_pos(&b.iter_at_mark(&b.selection_bound()));
    (c.min(s), c.max(s))
}

/// The core's matches as spots. §20: with the front matter hidden (`front`:
/// the properties block shows it), a match in a value is that row's; one
/// in the rest of it isn't counted (the core masks keys anyway).
/// Elsewhere, and with the front matter showing as text, a match is text.
pub(crate) fn spots(groups: Vec<MatchGroup>, front: Option<Range>) -> Vec<Spot> {
    (groups.into_iter())
        .filter_map(|g| {
            let pieces: Vec<Range> = (g.ranges.iter())
                .map(|r| {
                    Range::new(
                        Pos::new(g.line, r.start as i32),
                        Pos::new(g.line, r.end as i32),
                    )
                })
                .collect();
            let range = Range::new(pieces.first()?.start, pieces.last()?.end);
            let row = if front.is_some_and(|f| range.start < f.end) {
                Some(g.property?)
            } else {
                None
            };
            Some(Spot { range, pieces, row })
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
    #[allow(clippy::single_range_in_vec_init)] // one piece per match is the usual case
    fn groups_become_spots_and_front_matter_rows() {
        let g = |line, ranges: Vec<std::ops::Range<usize>>, property: Option<&str>| MatchGroup {
            line,
            ranges,
            property: property.map(str::to_string),
        };
        let front = Some(r(0, 0, 3, 0));
        let spots = spots(
            vec![
                g(1, vec![8..12], Some("status")),
                g(2, vec![0..4], None),
                g(5, vec![5..9, 11..15], None),
            ],
            front,
        );
        // The value's match is its row's; the rest of hidden front matter
        // doesn't count; a match over formatting marks is one spot with
        // its pieces, selected from the first to the last.
        assert_eq!(
            spots,
            vec![
                Spot {
                    range: r(1, 8, 1, 12),
                    pieces: vec![r(1, 8, 1, 12)],
                    row: Some("status".into()),
                },
                Spot {
                    range: r(5, 5, 5, 15),
                    pieces: vec![r(5, 5, 5, 9), r(5, 11, 5, 15)],
                    row: None,
                },
            ]
        );
        // Front matter shown as text: every match is text.
        let shown = super::spots(vec![g(1, vec![8..12], Some("status"))], None);
        assert_eq!(shown[0].row, None);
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
