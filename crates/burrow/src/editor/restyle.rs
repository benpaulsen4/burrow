//! Incremental restyling (spec PERF-01 to PERF-03).
//!
//! Every edit re-parses the whole note (about 3 ms for 5,000 lines), then
//! compares per-line model signatures with the previous ones to find the
//! lines whose styling changed. Those lines are restyled:
//! - all at once when there are few of them (an ordinary keystroke)
//! - otherwise the visible ones at once, and the rest in idle chunks of at
//!   most `CHUNK_BUDGET` (a structural edit such as typing a fence, or
//!   opening a note).
//!
//! Tags move with the text, so lines outside the dirty spans keep their
//! styling even when an edit shifts them. Which lines an edit touched comes
//! from the buffer's own change signals (`note_edit`).

use super::{Inner, Timing};
use burrow_core::markdown::{
    Edit, ElementKind, LineSpan, Model, active_elements, dirty_spans, line_signatures, merge_spans,
    parse, shift_spans,
};
use relm4::gtk::{glib, prelude::*};
use std::time::{Duration, Instant};

/// Up to this many dirty lines are restyled synchronously.
const SYNC_LINES: i32 = 400;
/// An edit over fewer lines than this in a code block has those lines
/// highlighted on its own frame (B5); its block follows after a pause.
const SYNC_HL_LINES: i32 = 4;
/// Lines either side of the visible ones that count as visible.
const VISIBLE_SLACK: i32 = 60;
/// Time an idle restyle chunk may take (PERF-01: at most 8 ms).
const CHUNK_BUDGET: Duration = Duration::from_millis(6);
/// Lines restyled between budget checks.
const CHUNK_LINES: i32 = 40;
/// No text line is shorter than this (`first_screen`).
const MIN_LINE_PX: i32 = 8;
/// The viewport height assumed before the view is allocated (the window's
/// default height, rounded up).
const UNALLOCATED_HEIGHT: i32 = 1200;

/// GTK line breaks in `s`: `\n`, `\r\n`, a lone `\r`, U+2029 (FILE-01).
pub(super) fn line_breaks(s: &str) -> i32 {
    let mut n = 0;
    let mut prev_cr = false;
    for c in s.chars() {
        match c {
            '\n' if prev_cr => {}
            '\n' | '\r' | '\u{2029}' => n += 1,
            _ => {}
        }
        prev_cr = c == '\r';
    }
    n
}

/// A hash of each GTK line's text (debug builds: checks that lines outside
/// an edit really are unchanged).
#[cfg(debug_assertions)]
fn line_hashes(s: &str) -> Vec<u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = s.as_bytes();
    let mut i = 0;
    let push = |a: usize, b: usize, out: &mut Vec<u64>| {
        let mut h = DefaultHasher::new();
        s[a..b].hash(&mut h);
        out.push(h.finish());
    };
    while i < bytes.len() {
        let (brk, len) = match bytes[i] {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => (true, 2),
            b'\n' | b'\r' => (true, 1),
            0xE2 if bytes[i..].starts_with("\u{2029}".as_bytes()) => (true, 3),
            _ => (false, 1),
        };
        if brk {
            push(start, i, &mut out);
            start = i + len;
        }
        i += len;
    }
    push(start, s.len(), &mut out);
    out
}

/// `spans` minus the lines `top..=bottom`.
pub(super) fn outside(spans: &[LineSpan], top: i32, bottom: i32) -> Vec<LineSpan> {
    let mut out = Vec::new();
    for s in spans {
        if s.first < top {
            out.push(LineSpan {
                first: s.first,
                last: s.last.min(top - 1),
            });
        }
        if s.last > bottom {
            out.push(LineSpan {
                first: s.first.max(bottom + 1),
                last: s.last,
            });
        }
    }
    out
}

/// The idle queue, nearest the screen first: the spans below `bottom` in
/// order, then those above `top` from the bottom up, in chunk-sized pieces
/// (a chunk takes each span from its first line). `spans` lie outside
/// `top..=bottom`.
fn order_queue(spans: Vec<LineSpan>, top: i32, bottom: i32) -> Vec<LineSpan> {
    let (mut below, above): (Vec<LineSpan>, Vec<LineSpan>) =
        spans.into_iter().partition(|s| s.first > bottom);
    below.sort_by_key(|s| s.first);
    let mut pieces: Vec<LineSpan> = above
        .iter()
        .flat_map(|s| {
            let last = s.last.min(top - 1);
            (s.first..=last)
                .step_by(CHUNK_LINES as usize)
                .map(move |a| LineSpan {
                    first: a,
                    last: (a + CHUNK_LINES - 1).min(last),
                })
        })
        .collect();
    pieces.sort_by_key(|s| std::cmp::Reverse(s.first));
    below.extend(pieces);
    below
}

/// The model's styles and elements by line, so restyling a few lines
/// doesn't walk the whole model (PERF-01). Each entry is listed on every
/// line its range touches (compressed rows: `items[off[l]..off[l + 1]]`).
#[derive(Default)]
pub(super) struct LineIndex {
    style_off: Vec<u32>,
    styles: Vec<u32>,
    element_off: Vec<u32>,
    elements: Vec<u32>,
    /// The links that show as links: every `Model::links` entry except
    /// those in a table cell, which the grid shows as raw text (ED-12).
    link_ids: Vec<u32>,
    link_off: Vec<u32>,
    link_rows: Vec<u32>,
    /// The tags that show as pills (ED-10's clicks and Alt+Enter): every
    /// `Model::tags` entry except those in a table cell, which the grid
    /// shows as raw text (LINK-04). In line order, as the parser finds them.
    tag_ids: Vec<u32>,
    /// Per element: the index of its widget, or `u32::MAX`.
    widget_of: Vec<u32>,
    /// Widget indices and the lines their overlays hang from, by line.
    by_anchor: Vec<(i32, u32)>,
}

/// Compressed rows from (first line, last line) per item.
fn rows(spans: impl Iterator<Item = (i32, i32)> + Clone, lines: i32) -> (Vec<u32>, Vec<u32>) {
    let n = lines.max(1) as usize;
    let clamp = |a: i32, b: i32| (a.clamp(0, n as i32 - 1), b.clamp(0, n as i32 - 1));
    let mut off = vec![0u32; n + 1];
    for (a, b) in spans.clone() {
        let (a, b) = clamp(a, b);
        for l in a..=b {
            off[l as usize + 1] += 1;
        }
    }
    for l in 0..n {
        off[l + 1] += off[l];
    }
    let mut fill = off.clone();
    let mut items = vec![0u32; off[n] as usize];
    for (i, (a, b)) in spans.enumerate() {
        let (a, b) = clamp(a, b);
        for l in a..=b {
            items[fill[l as usize] as usize] = i as u32;
            fill[l as usize] += 1;
        }
    }
    (off, items)
}

impl LineIndex {
    pub(super) fn build(m: &Model, lines: i32) -> Self {
        let (style_off, styles) = rows(
            m.styles.iter().map(|(_, r)| (r.start.line, r.end.line)),
            lines,
        );
        let (element_off, elements) = rows(
            m.elements
                .iter()
                .map(|e| (e.range.start.line, e.range.end.line)),
            lines,
        );
        // Tables don't overlap, so the link's line finds its table by search.
        let mut tables: Vec<(i32, i32)> = m
            .elements
            .iter()
            .filter(|e| e.kind == ElementKind::Table)
            .map(|e| (e.range.start.line, e.range.end.line))
            .collect();
        tables.sort_unstable();
        let in_table = |line: i32| {
            let at = tables.partition_point(|(first, _)| *first <= line);
            at > 0 && tables[at - 1].1 >= line
        };
        let link_ids: Vec<u32> = (0..m.links.len())
            .filter(|i| !in_table(m.links[*i].range.start.line))
            .map(|i| i as u32)
            .collect();
        let tag_ids: Vec<u32> = (0..m.tags.len())
            .filter(|i| !in_table(m.tags[*i].range.start.line))
            .map(|i| i as u32)
            .collect();
        let (link_off, link_rows) = rows(
            link_ids.iter().map(|i| {
                let r = m.links[*i as usize].range;
                (r.start.line, r.end.line)
            }),
            lines,
        );
        let mut widget_of = vec![u32::MAX; m.elements.len()];
        for (wi, w) in m.widgets.iter().enumerate() {
            if let Some(slot) = widget_of.get_mut(w.element()) {
                *slot = wi as u32;
            }
        }
        let mut by_anchor: Vec<(i32, u32)> = m
            .widgets
            .iter()
            .enumerate()
            .map(|(wi, w)| (super::overlays::anchor_line(w), wi as u32))
            .collect();
        by_anchor.sort_unstable();
        Self {
            style_off,
            styles,
            element_off,
            elements,
            link_ids,
            link_off,
            link_rows,
            tag_ids,
            widget_of,
            by_anchor,
        }
    }

    /// The widgets whose overlays hang from lines `top..=bottom`.
    pub(super) fn widgets_on(&self, top: i32, bottom: i32) -> impl Iterator<Item = usize> + '_ {
        let start = self.by_anchor.partition_point(|(l, _)| *l < top);
        self.by_anchor[start..]
            .iter()
            .take_while(move |(l, _)| *l <= bottom)
            .map(|(_, wi)| *wi as usize)
    }

    /// Each item touching lines `first..=last`, once.
    fn query<'a>(
        off: &'a [u32],
        items: &'a [u32],
        first: i32,
        last: i32,
        start_line: impl Fn(usize) -> i32 + Copy + 'a,
    ) -> impl Iterator<Item = usize> + 'a {
        let n = off.len() as i32 - 1;
        let (a, b) = (first.max(0), last.min(n - 1));
        (a..=b).flat_map(move |l| {
            items[off[l as usize] as usize..off[l as usize + 1] as usize]
                .iter()
                .map(|i| *i as usize)
                .filter(move |i| start_line(*i).max(a).min(n - 1) == l)
        })
    }

    pub(super) fn styles<'a>(
        &'a self,
        m: &'a Model,
        first: i32,
        last: i32,
    ) -> impl Iterator<Item = usize> + 'a {
        Self::query(&self.style_off, &self.styles, first, last, move |i| {
            m.styles[i].1.start.line
        })
    }

    pub(super) fn elements<'a>(
        &'a self,
        m: &'a Model,
        first: i32,
        last: i32,
    ) -> impl Iterator<Item = usize> + 'a {
        Self::query(&self.element_off, &self.elements, first, last, move |i| {
            m.elements[i].range.start.line
        })
    }

    /// Every link that shows as one.
    pub(super) fn all_links(&self) -> impl Iterator<Item = usize> + '_ {
        self.link_ids.iter().map(|i| *i as usize)
    }

    /// Each link (an index into `Model::links`) starting on lines
    /// `first..=last`, once.
    pub(super) fn links<'a>(
        &'a self,
        m: &'a Model,
        first: i32,
        last: i32,
    ) -> impl Iterator<Item = usize> + 'a {
        Self::query(&self.link_off, &self.link_rows, first, last, move |i| {
            m.links[self.link_ids[i] as usize].range.start.line
        })
        .map(|i| self.link_ids[i] as usize)
    }

    /// Each pill tag (an index into `Model::tags`) on lines `first..=last`.
    /// A tag is one line, and the model lists them in line order.
    pub(super) fn tags<'a>(
        &'a self,
        m: &'a Model,
        first: i32,
        last: i32,
    ) -> impl Iterator<Item = usize> + 'a {
        let line = move |i: &u32| m.tags[*i as usize].range.start.line;
        let start = self.tag_ids.partition_point(|i| line(i) < first);
        self.tag_ids[start..]
            .iter()
            .take_while(move |i| line(i) <= last)
            .map(|i| *i as usize)
    }

    /// The widget belonging to element `i`.
    pub(super) fn widget_of(&self, i: usize) -> Option<usize> {
        self.widget_of
            .get(i)
            .filter(|w| **w != u32::MAX)
            .map(|w| *w as usize)
    }
}

impl Inner {
    /// Record an edit, before GTK applies it, for the next re-parse.
    pub(super) fn note_edit(&self, edit: Edit) {
        let mut st = self.state.borrow_mut();
        st.pending_edit = Some(match st.pending_edit {
            Some(prev) => prev.then(edit),
            None => edit,
        });
    }

    /// The model is stale between an edit and its HIGH_IDLE re-parse. A
    /// key or click handler that reads the model calls this first
    /// (docs/editor-notes.md). The idle restyle queue doesn't make the model
    /// stale, only the styling, so it doesn't count.
    pub(super) fn reparse_if_stale(&self) {
        if self.state.borrow().scheduled {
            self.reparse_now();
        }
    }

    /// Re-parse, then restyle what changed (PERF-01).
    pub(super) fn reparse_now(&self) -> Timing {
        let t0 = Instant::now();
        let text = self.text();
        let mut model = parse(&text);
        let front_changed = self.read_front_matter(&mut model);
        let t1 = Instant::now();
        let lines = self.buffer.line_count();
        let sigs = line_signatures(&model, lines);
        let index = LineIndex::build(&model, lines);
        let revealed = active_elements(&model, self.cursor());
        let mut edited = None;
        let (dirty, full) = {
            let mut st = self.state.borrow_mut();
            let edit = st.pending_edit.take().unwrap_or(Edit {
                first: lines,
                last: lines - 1,
                delta: 0,
            });
            // ED-04: with a button down the held-back cursor reveals
            // nothing yet. Keep what was revealed (matched by its range
            // moved past the edit), and reveal the rest on release.
            let active = if st.pointer_down {
                st.deferred = true;
                let held: Vec<burrow_core::markdown::Range> = st
                    .active
                    .iter()
                    .zip(&st.model.elements)
                    .filter(|(on, _)| **on)
                    .map(|(_, e)| {
                        burrow_core::markdown::Range::new(
                            burrow_core::markdown::Pos::new(
                                edit.map_line(e.range.start.line),
                                e.range.start.col,
                            ),
                            burrow_core::markdown::Pos::new(
                                edit.map_line(e.range.end.line),
                                e.range.end.col,
                            ),
                        )
                    })
                    .collect();
                model
                    .elements
                    .iter()
                    .map(|e| held.contains(&e.range))
                    .collect()
            } else {
                revealed
            };
            // A full restyle when asked, on the first parse, or when the
            // edit's line count doesn't add up (an inserted `\n` that joined
            // a `\r` before it into one `\r\n`, say).
            let full = std::mem::take(&mut st.full_restyle)
                || st.sigs.is_empty()
                || st.sigs.len() as i32 + edit.delta != lines;
            #[cfg(debug_assertions)]
            {
                let hashes = line_hashes(&text);
                debug_assert_eq!(hashes.len() as i32, lines, "GTK line split");
                if !full {
                    for (l, h) in hashes.iter().enumerate() {
                        let l = l as i32;
                        if l >= edit.first && l <= edit.last {
                            continue;
                        }
                        let o = if l < edit.first { l } else { l - edit.delta };
                        debug_assert_eq!(
                            st.line_hashes.get(o as usize),
                            Some(h),
                            "line {l} (old {o}) changed outside the recorded edit {edit:?}"
                        );
                    }
                }
                st.line_hashes = hashes;
            }
            // B5: a keystroke's lines, for highlighting them at once.
            if !full && edit.first <= edit.last && edit.last - edit.first < SYNC_HL_LINES {
                edited = Some((edit.first, edit.last));
            }
            let mut spans = if full {
                vec![LineSpan {
                    first: 0,
                    last: lines - 1,
                }]
            } else {
                let mut s = dirty_spans(&st.sigs, &sigs, edit);
                s.extend(shift_spans(&st.queue, edit));
                // Elements that were active may need hiding again.
                for (i, on) in st.active.iter().enumerate() {
                    if *on && let Some(e) = st.model.elements.get(i) {
                        s.push(LineSpan {
                            first: edit.map_line(e.range.start.line),
                            last: edit.map_line(e.range.end.line),
                        });
                    }
                }
                s
            };
            for (i, on) in active.iter().enumerate() {
                if *on {
                    let r = model.elements[i].range;
                    spans.push(LineSpan {
                        first: r.start.line,
                        last: r.end.line,
                    });
                }
            }
            // The empty last line's space is below the last line that shows
            // before it (§6.1 G14), so a span reaching the last line, which
            // may turn it empty or not, takes that line too, and the line
            // before the span. They're found once the new model is in.
            let reaches_end: Vec<i32> = spans
                .iter()
                .filter(|s| s.last >= lines - 1)
                .map(|s| s.first - 1)
                .collect();
            // A line's space depends on the line before it (carried heading
            // or block padding, a widget's room, a collapsed fence), and
            // signatures don't say so: always restyle the line after.
            for s in &mut spans {
                s.last += 1;
            }
            st.hl_pending = if full {
                Vec::new()
            } else {
                shift_spans(&st.hl_pending, edit)
            };
            st.queue.clear();
            st.scheduled = false;
            st.model = model;
            st.index = index;
            st.active = active;
            st.sigs = sigs;
            // The new last line before the empty one, and the line before
            // the edit, which may have held it until now.
            for at in reaches_end.into_iter().chain([lines - 2]) {
                let mut v = at.min(lines - 1);
                while v > 0 && self.line_fully_hidden(&st, v) {
                    v -= 1;
                }
                if v >= 0 {
                    spans.push(LineSpan { first: v, last: v });
                }
            }
            let dirty = merge_spans(spans)
                .into_iter()
                .map(|s| LineSpan {
                    first: s.first.max(0),
                    last: s.last.min(lines - 1),
                })
                .filter(|s| s.first <= s.last)
                .collect::<Vec<_>>();
            (dirty, full)
        };
        self.restyle_spans(&dirty);
        self.sync_tail_inset();
        self.sync_code_tabs();
        self.note_highlights(&dirty, full);
        if let Some((a, b)) = edited {
            self.highlight_edited(a, b);
        }
        self.refresh_decos();
        if full {
            // A load or raw-mode switch: no line is measured yet (§6.1 G9).
            // Overlays hide, and are placed once GTK has measured the
            // lines: its validation idle runs before the scheduled pass.
            self.unbind_overlays(true);
            self.schedule_position();
        } else {
            // An edit: only the edited lines changed height, and the pass
            // that follows GTK's re-measure corrects anything below them.
            self.unbind_overlays(false);
            self.position_overlays();
        }
        let timing = Timing {
            parse_us: (t1 - t0).as_micros(),
            style_us: t1.elapsed().as_micros(),
        };
        self.state.borrow_mut().timing = timing;
        // ED-14: an edit may have taken the cursor into or out of a table.
        self.track_table();
        if front_changed {
            self.emit_front_matter();
        }
        timing
    }

    /// B1, B4: the empty last line takes the code's inset when an unclosed
    /// fence runs into it (no tag reaches that line, §6.1 G14). Only that
    /// line uses the view's own margin, so the inset stays while the note
    /// ends in a top-level unclosed fence, whether or not its last line is
    /// empty yet: setting the view's margin re-lays out the whole note, so
    /// it changes only when such a fence opens or closes, never per
    /// keystroke while code is typed at the note's end.
    fn sync_tail_inset(&self) {
        let end = self.buffer.line_count() - 1;
        let on = {
            let st = self.state.borrow();
            st.index.elements(&st.model, end, end).any(|i| {
                let e = &st.model.elements[i];
                e.kind.is_code_block()
                    && e.markers.len() == 1
                    && e.parent.is_none()
                    && e.range.end.line == end
            })
        };
        self.view.set_tail_inset(on);
    }

    /// Restyle `spans` now if they're few, else the visible part now and
    /// the rest in idle chunks.
    pub(super) fn restyle_spans(&self, spans: &[LineSpan]) {
        let total: i32 = spans.iter().map(|s| s.last - s.first + 1).sum();
        if total <= SYNC_LINES {
            for s in spans {
                self.restyle_lines(s.first, s.last);
            }
            return;
        }
        let (top, bottom) = self.first_screen();
        let (top, bottom) = (top - VISIBLE_SLACK, bottom + VISIBLE_SLACK);
        for s in spans {
            let (a, b) = (s.first.max(top), s.last.min(bottom));
            if a <= b {
                self.restyle_lines(a, b);
            }
        }
        self.state.borrow_mut().queue = order_queue(outside(spans, top, bottom), top, bottom);
        self.schedule_chunks();
    }

    /// The lines the viewport shows, from its top line: as many as its
    /// height holds at `MIN_LINE_PX` a line, not counting lines that
    /// collapse (hidden front matter, a hidden table's rows). GTK's own
    /// visible range can't be trusted here: it counts lines it hasn't
    /// measured yet as 0 px tall (§6.1 G9), so right after a load it can
    /// reach the end of the note, or stop at the first line.
    pub(super) fn first_screen(&self) -> (i32, i32) {
        let top = self.view.visible_lines().0.max(0);
        let height = match self.view.visible_rect().height() {
            h if h > 0 => h,
            _ => UNALLOCATED_HEIGHT,
        };
        let lines = self.buffer.line_count();
        let st = self.state.borrow();
        // Collapsed runs at or below `top`, sorted.
        let mut collapsed: Vec<(i32, i32)> = Vec::new();
        if !st.raw
            && let Some(fm) = st.model.front_matter
        {
            collapsed.push((fm.start.line, fm.end.line - 1));
        }
        for w in &st.model.widgets {
            if let burrow_core::markdown::Widget::Table {
                element,
                first_line,
                last_line,
                ..
            } = w
                && *last_line > top
                && !st.raw
                && !st.active.get(*element).copied().unwrap_or(false)
            {
                collapsed.push((*first_line, *last_line - 1));
            }
        }
        collapsed.sort_unstable();
        let mut budget = height / MIN_LINE_PX + 1;
        let mut l = top;
        let mut runs = collapsed.iter().peekable();
        while l < lines - 1 && budget > 0 {
            while runs.next_if(|(_, b)| *b < l).is_some() {}
            if !runs.peek().is_some_and(|(a, b)| *a <= l && l <= *b) {
                budget -= 1;
            }
            l += 1;
        }
        (top, l)
    }

    /// Restyle now the queued lines within `top..=bottom` (± the slack):
    /// they've scrolled into view before the idle chunks reached them.
    pub(super) fn restyle_shown_queue(&self, top: i32, bottom: i32) {
        let (top, bottom) = (top - VISIBLE_SLACK, bottom + VISIBLE_SLACK);
        let shown: Vec<LineSpan> = {
            let mut st = self.state.borrow_mut();
            if st.scheduled || st.queue.is_empty() {
                return;
            }
            let shown = st
                .queue
                .iter()
                .map(|s| LineSpan {
                    first: s.first.max(top),
                    last: s.last.min(bottom),
                })
                .filter(|s| s.first <= s.last)
                .collect();
            let rest = outside(&st.queue, top, bottom);
            st.queue = order_queue(rest, top, bottom);
            shown
        };
        for s in shown {
            self.restyle_lines(s.first, s.last);
        }
    }

    /// Restyle lines `first..=last` now, or, while a re-parse is pending
    /// (the model is stale), queue them for it: the queue moves with the
    /// pending edit.
    pub(super) fn refresh_lines(&self, first: i32, last: i32) {
        let stale = {
            let mut st = self.state.borrow_mut();
            if st.scheduled {
                st.queue.push(LineSpan { first, last });
            }
            st.scheduled
        };
        if !stale {
            self.restyle_lines(first, last);
        }
    }

    fn schedule_chunks(&self) {
        if self.chunks_pending.replace(true) {
            return;
        }
        let w = self.me.borrow().clone();
        glib::idle_add_local(move || {
            let Some(i) = w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if i.restyle_chunk().is_some() && !i.state.borrow().queue.is_empty() {
                glib::ControlFlow::Continue
            } else {
                i.chunks_pending.set(false);
                glib::ControlFlow::Break
            }
        });
    }

    /// Restyle queued lines for up to `CHUNK_BUDGET`. Returns how long it
    /// took (µs), or None if nothing was done. Waits while a re-parse is
    /// pending: the queue is in the last model's lines.
    pub(super) fn restyle_chunk(&self) -> Option<u128> {
        let t = Instant::now();
        let mut did = false;
        let mut slowest = Duration::ZERO;
        // Stop before a piece as slow as the slowest so far would overrun.
        while t.elapsed() + slowest < CHUNK_BUDGET {
            let next = {
                let mut st = self.state.borrow_mut();
                if st.scheduled {
                    break;
                }
                let Some(s) = st.queue.first_mut() else { break };
                let piece = LineSpan {
                    first: s.first,
                    last: (s.first + CHUNK_LINES - 1).min(s.last),
                };
                if piece.last == s.last {
                    st.queue.remove(0);
                } else {
                    s.first = piece.last + 1;
                }
                piece
            };
            let p = Instant::now();
            self.restyle_lines(next.first, next.last);
            slowest = slowest.max(p.elapsed());
            did = true;
        }
        if did {
            self.schedule_position();
        }
        did.then(|| t.elapsed().as_micros())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_gtk_line_breaks() {
        assert_eq!(line_breaks("a\nb\r\nc\rd\u{2029}e"), 4);
        assert_eq!(line_breaks("plain"), 0);
        assert_eq!(line_breaks("\r\n\r\n"), 2);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn hashes_one_per_gtk_line() {
        assert_eq!(line_hashes("a\nb\r\nc\rd\u{2029}e").len(), 5);
        assert_eq!(line_hashes("").len(), 1);
        assert_eq!(line_hashes("x\n").len(), 2);
        let h = line_hashes("a\r\na\na");
        assert!(h[0] == h[1] && h[1] == h[2]);
    }

    #[test]
    fn queue_is_nearest_the_screen_first() {
        let s = |a, b| LineSpan { first: a, last: b };
        let q = order_queue(vec![s(0, 99), s(300, 310), s(200, 250)], 100, 150);
        assert_eq!(
            q,
            [s(200, 250), s(300, 310), s(80, 99), s(40, 79), s(0, 39)]
        );
    }

    #[test]
    fn outside_cuts_out_the_visible_lines() {
        let s = |a, b| LineSpan { first: a, last: b };
        assert_eq!(outside(&[s(0, 100)], 10, 20), [s(0, 9), s(21, 100)]);
        assert_eq!(outside(&[s(12, 15)], 10, 20), []);
        assert_eq!(outside(&[s(0, 5), s(30, 40)], 10, 20), [s(0, 5), s(30, 40)]);
    }

    #[test]
    fn index_lists_each_item_once_per_query() {
        let m = parse("# A\n\n```\ncode\nmore\n```\n\n**b** and *c*\n");
        let idx = LineIndex::build(&m, 9);
        let mut got: Vec<usize> = idx.elements(&m, 3, 7).collect();
        got.sort_unstable();
        let mut want: Vec<usize> = (0..m.elements.len())
            .filter(|i| {
                let r = m.elements[*i].range;
                r.end.line >= 3 && r.start.line <= 7
            })
            .collect();
        want.sort_unstable();
        assert_eq!(got, want);
        let styles: Vec<usize> = idx.styles(&m, 0, 8).collect();
        assert_eq!(styles.len(), m.styles.len());
    }
}
