//! The vertical space between lines (spec §6.1 G11, G14).
//!
//! GTK crashes on a bottom margin of a line that holds hidden text (G11), so
//! every line's space is totalled here and put above it with one shared
//! `pixels-above-lines` tag: its heading or block padding, what the line
//! before carries over, a widget's room, and the gaps between list items and
//! after a callout's title. A fully hidden line's space moves to the next line
//! that shows, and the empty last line's to the line before it (G14).

use super::{Inner, State, tags};
use burrow_core::markdown::{Pos, Range, Widget};
use relm4::gtk::{self, prelude::*};

/// How far from the last line a line can be and still be the one that takes
/// the empty last line's space (§6.1 G14): the only lines that are fully
/// hidden between them are single closing fences.
const TAIL_REACH: i32 = 2;

impl Inner {
    /// The shared space tag for a height of space above (or, when `above`
    /// is false, below) a line (§6.1 G11, G4).
    pub(super) fn space_tag(&self, above: bool, height: i32) -> gtk::TextTag {
        self.space_tags
            .borrow_mut()
            .entry((above, height))
            .or_insert_with(|| {
                let b = gtk::TextTag::builder();
                let t = if above {
                    b.pixels_above_lines(height).build()
                } else {
                    b.pixels_below_lines(height).build()
                };
                self.buffer.tag_table().add(&t);
                t
            })
            .clone()
    }

    /// Every space tag made so far, for clearing a span.
    pub(super) fn space_tags(&self) -> Vec<gtk::TextTag> {
        self.space_tags.borrow().values().cloned().collect()
    }

    /// Whether a marker of a hidden element covers any text of `line`.
    fn line_has_hidden_text(&self, st: &State, line: i32) -> bool {
        let (top, bottom) = (Pos::new(line, 0), Pos::new(line + 1, 0));
        st.index.elements(&st.model, line, line).any(|i| {
            let el = &st.model.elements[i];
            !Self::shown(st, i)
                && el
                    .markers
                    .iter()
                    .enumerate()
                    .any(|(k, m)| !Self::ghosted(el, k) && m.start < bottom && m.end > top)
        })
    }

    /// Whether `line`, newline included, is hidden whole: such a line has
    /// no height, and GTK drops its space above too (§6.1 G7, G11).
    pub(super) fn line_fully_hidden(&self, st: &State, line: i32) -> bool {
        let (top, bottom) = (Pos::new(line, 0), Pos::new(line + 1, 0));
        st.index.elements(&st.model, line, line).any(|i| {
            let el = &st.model.elements[i];
            !Self::shown(st, i)
                && el
                    .markers
                    .iter()
                    .enumerate()
                    .any(|(k, m)| !Self::ghosted(el, k) && m.start <= top && m.end >= bottom)
        })
    }

    /// The room widgets reserve on `line` right now, as (above, below).
    /// A table's room (while its grid shows) is above its collapsed
    /// newline. An image's is below its line while its source shows and the
    /// line has no hidden text, so the picture follows the source (board
    /// R1); otherwise it's above (§6.1 G11).
    fn rooms_on(&self, st: &State, line: i32) -> (i32, i32) {
        let (mut above, mut below) = (0, 0);
        let mut has_hidden = None;
        for wi in st.index.widgets_on(line, line) {
            let w = &st.model.widgets[wi];
            let Some(h) = self.reserved_height(&st.model, w) else {
                continue;
            };
            match w {
                Widget::Image { element, .. } => {
                    let hidden =
                        *has_hidden.get_or_insert_with(|| self.line_has_hidden_text(st, line));
                    if Self::shown(st, *element) && !hidden {
                        below = below.max(h);
                    } else {
                        above = above.max(h);
                    }
                }
                Widget::Table { element, .. } if !Self::shown(st, *element) => {
                    above = above.max(h);
                }
                _ => {}
            }
        }
        (above, below)
    }

    /// §6.1 G11: the space that belongs on `line`'s own account: its heading
    /// or block padding, the heading or block padding carried from the line
    /// before, and a widget's room above it. Spaces add up the way a below
    /// margin and an above margin did, with one exception that keeps
    /// parity: block padding below a widget's line was always overridden by
    /// the widget's room, so it's dropped.
    fn own_space(&self, st: &State, line: i32) -> i32 {
        use burrow_core::markdown::Style;
        let (mut block_first, mut heading) = (false, 0);
        let (mut block_after, mut heading_after) = (false, 0);
        for si in st.index.styles(&st.model, line, line) {
            match st.model.styles[si].0 {
                Style::BlockFirst => block_first = true,
                Style::Heading(l) => heading = heading.max(tags::heading_above(l)),
                Style::BlockAfter => block_after = true,
                Style::HeadingAfter(l) => heading_after = heading_after.max(tags::heading_below(l)),
                _ => {}
            }
        }
        // A block's padding wins over a heading's, as its tag did.
        let own = if block_first {
            tags::BLOCK_SPACE
        } else {
            heading
        };
        let carried = if block_after {
            tags::BLOCK_SPACE
        } else {
            heading_after
        };
        let carried = if carried > 0 && line > 0 && {
            let (a, b) = self.rooms_on(st, line - 1);
            a + b > 0
        } {
            0
        } else {
            carried
        };
        own + carried
            + self.rooms_on(st, line).0
            + self.item_gap(st, line)
            + self.title_gap(st, line)
    }

    /// The gap R1 puts between a callout's title and its first body line,
    /// inside the box (so `block_skip` leaves it in the box).
    fn title_gap(&self, st: &State, line: i32) -> i32 {
        use burrow_core::markdown::Style;
        let has = |l: i32, f: fn(&Style) -> bool| {
            l >= 0
                && st
                    .index
                    .styles(&st.model, l, l)
                    .any(|si| f(&st.model.styles[si].0))
        };
        let title = |s: &Style| matches!(s, Style::CalloutTitle(_));
        let body = |s: &Style| matches!(s, Style::Callout(_));
        if has(line, body) && !has(line, title) && has(line - 1, title) {
            tags::CALLOUT_TITLE_GAP
        } else {
            0
        }
    }

    /// Whether `line` starts a list item: `Some(true)` for a task.
    fn item_kind(&self, st: &State, line: i32) -> Option<bool> {
        use burrow_core::markdown::Style;
        if st
            .index
            .widgets_on(line, line)
            .any(|wi| matches!(st.model.widgets[wi], Widget::Task { .. }))
        {
            return Some(true);
        }
        st.index
            .styles(&st.model, line, line)
            .any(|si| st.model.styles[si].0 == Style::ListMarker)
            .then_some(false)
    }

    /// Space between consecutive list items or tasks. The body's line height
    /// is R1's wrapped-paragraph pitch, and R1 sets its items further apart
    /// than that (ED-08); it's above the later item (§6.1 G11).
    fn item_gap(&self, st: &State, line: i32) -> i32 {
        if line == 0 {
            return 0;
        }
        match (self.item_kind(st, line), self.item_kind(st, line - 1)) {
            (Some(task), Some(_)) => tags::item_gap(task),
            _ => 0,
        }
    }

    /// The buffer's last line, when it's empty: it has no character, so no
    /// tag reaches it (§6.1 G14).
    pub(super) fn bare_end(&self) -> Option<i32> {
        let end = self.buffer.line_count() - 1;
        (end > 0 && self.buffer.end_iter().line_offset() == 0).then_some(end)
    }

    /// §6.1 G14: the space that belongs above the empty last line, as (the
    /// line below which it goes, its pixels). It goes below the last line
    /// that shows before it, unless that line holds hidden text (G11), when
    /// it's dropped (the pixels are 0, the line is still given).
    fn tail_space(&self, st: &State) -> Option<(i32, i32)> {
        let end = self.bare_end()?;
        let mut above = self.own_space(st, end);
        let mut v = end - 1;
        while v > 0 && self.line_fully_hidden(st, v) {
            above += self.own_space(st, v);
            v -= 1;
        }
        let px = if self.line_has_hidden_text(st, v) {
            0
        } else {
            above
        };
        Some((v, px))
    }

    /// All the vertical space around `line`, as (above, below) pixels
    /// (§6.1 G11). A line that can hold hidden text never gets a below
    /// margin, so space that belongs below a line is above the line after
    /// it. A fully hidden line (a fence, front matter) has no height and
    /// GTK drops its space too, so its space moves to the next line. The
    /// empty last line can't carry space, so its space moves to the line
    /// before it instead (§6.1 G14).
    pub(super) fn space_around(&self, st: &State, line: i32) -> (i32, i32) {
        // Only the last lines can be the empty last line or the line that
        // takes its space, so the rest of a long note doesn't pay for it.
        let end = if line + TAIL_REACH >= self.buffer.line_count() - 1 {
            self.bare_end()
        } else {
            None
        };
        if self.line_fully_hidden(st, line) || end == Some(line) {
            return (0, 0);
        }
        let mut above = self.own_space(st, line);
        let mut k = line - 1;
        while k >= 0 && self.line_fully_hidden(st, k) {
            above += self.own_space(st, k);
            k -= 1;
        }
        let mut below = self.rooms_on(st, line).1;
        // Only the last line that shows before the empty last line can be
        // that line: everything between is hidden (a closing fence).
        if let Some(end) = end
            && (line + 1 == end || self.line_fully_hidden(st, line + 1))
            && let Some((v, px)) = self.tail_space(st)
            && v == line
        {
            below += px;
        }
        (above, below)
    }

    /// The space carried onto a block's first visible line from the line
    /// before it: the box starts below it, not at the line's top. Its first
    /// line may be a hidden fence, so look for the first line that shows;
    /// the block's own top padding (`BlockFirst`, on the fence) is inside
    /// the box, wherever it was carried to.
    pub(super) fn block_skip(&self, st: &State, first: i32) -> i32 {
        use burrow_core::markdown::Style;
        let padded = |l: i32| {
            st.index
                .styles(&st.model, l, l)
                .any(|si| st.model.styles[si].0 == Style::BlockFirst)
        };
        let mut n = first;
        let mut pad = if padded(n) { tags::BLOCK_SPACE } else { 0 };
        while n + 1 < self.buffer.line_count() && self.line_fully_hidden(st, n) {
            n += 1;
            if padded(n) {
                pad = tags::BLOCK_SPACE;
            }
        }
        // A widget's room on that line is inside the box.
        (self.space_around(st, n).0 - pad - self.rooms_on(st, n).0).max(0)
    }

    /// Put `line`'s space on it (§6.1 G11): replace any shared space tag on
    /// it with the ones for its current totals.
    pub(super) fn refresh_space_line(&self, st: &State, line: i32) {
        if line < 0 || line >= self.buffer.line_count() {
            return;
        }
        let r = Range::new(Pos::new(line, 0), Pos::new(line + 1, 0));
        for t in self.space_tags() {
            self.unapply(&t, r);
        }
        self.apply_space(st, line, r);
    }

    pub(super) fn apply_space(&self, st: &State, line: i32, r: Range) {
        let (above, below) = self.space_around(st, line);
        if above > 0 {
            self.apply(&self.space_tag(true, above), r);
        }
        if below > 0 {
            self.apply(&self.space_tag(false, below), r);
        }
    }
}
