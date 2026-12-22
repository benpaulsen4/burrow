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
//!
//! Restyling a span clears its tags and applies the model's styles, the
//! markers' dim and hiding tags, the elements' rooms, the pills' room, the
//! no-spell-check ranges and each line's space (`spacing.rs`).

use super::tags::Tags;
use super::{Inner, State, Timing, palette, spell, tags, view};
use burrow_core::fs::normalize_line_endings;
use burrow_core::markdown::{
    self, BlockKind, Deco, Edit, ElementKind, LineSpan, Model, PillKind, Pos, Range, Style,
    active_elements, dirty_spans, line_signatures, merge_spans, parse, shift_spans,
};
use relm4::adw;
use relm4::gtk::{self, glib, prelude::*};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// Up to this many dirty lines are restyled synchronously.
const SYNC_LINES: i32 = 400;
/// An edit over fewer lines than this in a code block has those lines
/// highlighted on its own frame; its block follows after a pause.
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

/// GTK line breaks in `s` (FILE-01).
pub(super) fn break_count(s: &str) -> i32 {
    markdown::line_breaks(s).count() as i32 - 1
}

/// A hash of each GTK line's text (debug builds: checks that lines outside
/// an edit really are unchanged).
#[cfg(debug_assertions)]
fn line_hashes(s: &str) -> Vec<u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    markdown::line_breaks(s)
        .map(|r| {
            let mut h = DefaultHasher::new();
            s[r].hash(&mut h);
            h.finish()
        })
        .collect()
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

/// What was measured in the view's font, measured again when it changes.
#[derive(Default)]
pub(super) struct Measured {
    /// Measured table grid heights, by (rows hash, column width).
    pub(super) table_heights: RefCell<std::collections::HashMap<(u64, i32), i32>>,
    /// Width of a space in the body font, with the font and scale it was
    /// measured at; remeasured when either changes (or the monospace font does).
    pub(super) space_width: RefCell<Option<(String, f32)>>,
    /// The view's font and scale the code tab stops were measured for
    /// (empty: measure again).
    pub(super) code_tab_key: RefCell<String>,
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
    /// PERF-01: every change schedules a re-parse.
    pub(super) fn install_reparse(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.buffer.connect_changed(move |_| {
            if let Some(i) = w.upgrade() {
                // NAV-05: search matches were found in the text as it was;
                // any change (an edit, a load, a reload) clears them. Find
                // in note's follow the edit instead (ED-21, `find`).
                if !i.find_active.get() {
                    i.view.set_matches(Vec::new());
                }
                Inner::schedule(&i);
            }
        });
    }

    /// PERF-01, FILE-01: the edit recorder, and line-ending conversion
    /// between its two halves. `new` calls this after the front-matter guard,
    /// so a refused deletion is never recorded.
    pub(super) fn install_edits(self: &Rc<Self>) {
        // PERF-01: note which lines each edit touches, before GTK applies
        // it. Connected after the guard, so a refused deletion is never
        // recorded.
        let w = Rc::downgrade(self);
        self.buffer.connect_delete_range(move |_, s, e| {
            if let Some(i) = w.upgrade() {
                let (a, b) = (s.line().min(e.line()), s.line().max(e.line()));
                i.note_edit(Edit::delete(a, b));
            }
        });
        // FILE-01: typed and pasted line breaks take the file's ending. This
        // is connected before the edit recorder below, so the original
        // insertion (stopped here) is never recorded, only the converted one.
        // The converted text goes in as one insertion inside the user's
        // action, so undo stays a single step.
        let w = Rc::downgrade(self);
        self.buffer.connect_insert_text(move |b, at, text| {
            let Some(i) = w.upgrade() else { return };
            let Some(ending) = i.ending.get() else { return };
            if let std::borrow::Cow::Owned(converted) = normalize_line_endings(text, ending) {
                b.insert(at, &converted);
                b.stop_signal_emission_by_name("insert-text");
            }
        });
        let w = Rc::downgrade(self);
        self.buffer.connect_insert_text(move |_, at, text| {
            if let Some(i) = w.upgrade() {
                i.note_edit(Edit::insert(at.line(), break_count(text)));
            }
        });
    }

    /// THEME-01, THEME-03, §12: the margin, the palette, and the fonts.
    pub(super) fn install_theme(self: &Rc<Self>) {
        let w = Rc::downgrade(self);
        self.view.connect_margin_changed(move |m| {
            if let Some(i) = w.upgrade() {
                i.tags.set_margin(m);
                i.sync_code_tabs();
            }
        });
        // THEME-01: re-colour when the style or the accent changes.
        let sm = adw::StyleManager::default();
        for prop in ["dark", "accent-color"] {
            let w = Rc::downgrade(self);
            let h = sm.connect_notify_local(Some(prop), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.apply_palette();
                }
            });
            self.handlers.style.borrow_mut().push(h);
        }
        // THEME-03: the system monospace font changed.
        let w = Rc::downgrade(self);
        let h = sm.connect_notify_local(Some("monospace-font-name"), move |_, _| {
            if let Some(i) = w.upgrade() {
                i.tags.set_monospace(&tags::monospace_family());
                *i.measured.space_width.borrow_mut() = None;
                i.measured.code_tab_key.borrow_mut().clear();
                i.sync_code_tabs();
            }
        });
        self.handlers.style.borrow_mut().push(h);
        // §12, THEME-03: the editor font (or the system's) changed: what was
        // measured in the old font is measured again, and the note restyled.
        let w = Rc::downgrade(self);
        self.view.connect_font_changed(move || {
            if let Some(i) = w.upgrade() {
                i.font_changed();
            }
        });
    }

    pub(super) fn apply_palette(&self) {
        let p = palette::current();
        self.tags.apply_palette(&p);
        self.view.set_palette(p);
    }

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
            // A keystroke's lines, for highlighting them at once.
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

    /// The empty last line takes the code's inset when an unclosed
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

    pub(super) fn apply(&self, tag: &gtk::TextTag, r: Range) {
        self.buffer
            .apply_tag(tag, &self.iter(r.start), &self.iter(r.end));
    }

    /// ED-22: the part of `r` spell check skips, as buffer offsets: all of
    /// it except the punctuation it starts with. libspelling 0.4.11 never
    /// checks a word that ends exactly where a skipped range starts (its
    /// word scan stops one character short of each checked run), so the
    /// run must end in a character that isn't a letter: `**wrod**` still
    /// has its "wrod" checked. Punctuation holds no words, so leaving it in
    /// is harmless. The result is clipped to `span` after trimming, so a
    /// range the restyle meets in several chunks is skipped the same way
    /// whatever the chunks (PERF-01's incremental restyle matches a full
    /// one).
    fn spell_skip(&self, r: Range, span: Range) -> Option<(i32, i32)> {
        // Outside `span` the clip below empties it anyway: say so without
        // making iterators (a 1,000-row table's markers on each keystroke).
        if r.end <= span.start || r.start >= span.end {
            return None;
        }
        let (mut s, e) = (self.iter(r.start), self.iter(r.end));
        while s < e && !s.char().is_alphanumeric() {
            s.forward_char();
        }
        let a = s.offset().max(self.iter(span.start).offset());
        let b = e.offset().min(self.iter(span.end).offset());
        (a < b).then_some((a, b))
    }

    /// ED-22: make the no-spell-check tag cover exactly `want` (offsets)
    /// between `s` and `e`, touching the buffer only if it differs. Every
    /// apply or remove of the tag makes libspelling clear and re-check that
    /// text, and a restyle redoes unchanged lines (a reveal, an idle
    /// chunk, a whole-note restyle), which mustn't re-check them.
    fn sync_spell_skips(&self, s: &gtk::TextIter, e: &gtk::TextIter, mut want: Vec<(i32, i32)>) {
        want.sort_unstable();
        let mut merged: Vec<(i32, i32)> = Vec::with_capacity(want.len());
        for (a, b) in want {
            match merged.last_mut() {
                Some(last) if a <= last.1 => last.1 = last.1.max(b),
                _ => merged.push((a, b)),
            }
        }
        let tag = &self.tags.no_spell;
        let end = e.offset();
        let mut have = Vec::new();
        let mut it = *s;
        if !it.has_tag(tag) {
            it.forward_to_tag_toggle(Some(tag));
        }
        while it.offset() < end {
            let mut stop = it;
            stop.forward_to_tag_toggle(Some(tag));
            have.push((it.offset(), stop.offset().min(end)));
            it = stop;
            if it.offset() >= end || !it.forward_to_tag_toggle(Some(tag)) {
                break;
            }
        }
        if have == merged {
            return;
        }
        self.buffer.remove_tag(tag, s, e);
        for (a, b) in merged {
            let (a, b) = (self.buffer.iter_at_offset(a), self.buffer.iter_at_offset(b));
            self.buffer.apply_tag(tag, &a, &b);
        }
    }

    pub(super) fn unapply(&self, tag: &gtk::TextTag, r: Range) {
        self.buffer
            .remove_tag(tag, &self.iter(r.start), &self.iter(r.end));
    }

    /// The view's font changed (§12, THEME-03): table heights, the space
    /// width and code's tab stops were measured in the old one. Called from
    /// inside an allocation, so the restyle waits for an idle.
    pub(super) fn font_changed(&self) {
        self.measured.table_heights.borrow_mut().clear();
        self.measured.code_tab_key.borrow_mut().clear();
        *self.measured.space_width.borrow_mut() = None;
        self.state.borrow_mut().full_restyle = true;
        if let Some(me) = self.me.borrow().upgrade() {
            Inner::schedule(&me);
        }
        self.schedule_position();
    }

    pub(super) fn schedule(this: &Rc<Self>) {
        let mut st = this.state.borrow_mut();
        if st.scheduled {
            return;
        }
        st.scheduled = true;
        // HIGH_IDLE runs before GTK paints the next frame, so typed
        // characters never show unstyled (PERF-01).
        let w: Weak<Self> = Rc::downgrade(this);
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            // `load` (or a dev call) may have re-parsed already.
            if let Some(i) = w.upgrade()
                && i.state.borrow().scheduled
            {
                i.reparse_now();
                i.leave_front_matter();
            }
            glib::ControlFlow::Break
        });
    }

    /// Whether element `i`'s markers show (ED-03, ED-06).
    pub(super) fn shown(st: &State, i: usize) -> bool {
        st.raw || st.active.get(i).copied().unwrap_or(false)
    }

    /// The tag that hides marker `k` of element `i`. A bullet's `-` turns
    /// transparent instead, so the drawn bullet takes its place (ED-07); so
    /// does an empty code block's opening fence, which stays as the box's
    /// one line (ED-08, §6.1 G14).
    fn hiding_tag(&self, st: &State, i: usize, k: usize) -> &gtk::TextTag {
        if Self::ghosted(&st.model.elements[i], k) {
            &self.tags.ghost
        } else {
            &self.tags.hidden
        }
    }

    /// Whether marker `k` of `el` is drawn transparent while hidden, so its
    /// line keeps its height and has no hidden text (G11).
    pub(super) fn ghosted(el: &burrow_core::markdown::Element, k: usize) -> bool {
        el.kind == ElementKind::ListItem || (el.kind == ElementKind::EmptyCodeBlock && k == 0)
    }

    /// The tags marker `k` of element `i` takes, each with whether it's
    /// wanted while the markers are `shown` or not: the dim marker tag, and
    /// the hiding tag. A revealed table is body-coloured monospace, not dim
    /// syntax (ED-12); a transparent code fence is a code line, not a
    /// smaller marker, while it's hidden (ED-08). The full restyle applies
    /// the wanted ones; a reveal flips the ones that differ (PERF-04).
    pub(super) fn marker_tags(
        &self,
        st: &State,
        i: usize,
        k: usize,
        shown: bool,
    ) -> [(&gtk::TextTag, bool); 2] {
        let el = &st.model.elements[i];
        let dimmed = if shown {
            el.kind != ElementKind::Table
        } else {
            !(el.kind == ElementKind::EmptyCodeBlock && k == 0)
        };
        [
            (&self.tags.marker, dimmed),
            (self.hiding_tag(st, i, k), !shown),
        ]
    }

    /// Tags some elements need besides hiding their markers, each with the
    /// range it covers and whether it's wanted now:
    /// - a task's checkbox room (whenever the checkbox shows: hidden marker,
    ///   or raw mode, ED-06), a callout's icon room (while hidden)
    /// - a hidden image's or table's last newline, collapsed to carry the
    ///   widget's reserved space (§6.1 G7)
    /// - a revealed table, in monospace so its columns line up (ED-12).
    ///
    /// An image's or (hidden) table's reserved space isn't a room tag: it's
    /// part of its anchor line's total space above (`space_around`).
    pub(super) fn rooms(&self, st: &State, i: usize) -> Vec<(gtk::TextTag, Range, bool)> {
        let el = &st.model.elements[i];
        let active = st.active.get(i).copied().unwrap_or(false);
        let shown = Self::shown(st, i);
        let first = el.range.start.line;
        let line = Range::new(Pos::new(first, 0), Pos::new(first + 1, 0));
        let last = el.range.end.line;
        let newline = Range::new(Pos::new(last, i32::MAX), Pos::new(last + 1, 0));
        let t = |tag: &gtk::TextTag| tag.clone();
        match el.kind {
            ElementKind::Task => vec![(t(&self.tags.task_line), line, st.raw || !active)],
            ElementKind::Callout => vec![(t(&self.tags.callout_room), line, !shown)],
            ElementKind::Image => vec![(t(&self.tags.collapse), newline, !shown)],
            ElementKind::Table => vec![
                (t(&self.tags.collapse), newline, !shown),
                (t(&self.tags.table_raw), el.range, shown),
            ],
            _ => Vec::new(),
        }
    }
    /// Restyle lines `first..=last` from scratch: clear every tag there,
    /// then apply the model's styles and markers, clipped to those lines.
    fn restyle_lines(&self, first: i32, last: i32) {
        // A fully hidden line's space moves to the next line that shows
        // (§6.1 G11), so a span ending in one runs on to that line.
        let last = {
            let st = self.state.borrow();
            let mut l = last;
            while l + 1 < self.buffer.line_count() && self.line_fully_hidden(&st, l) {
                l += 1;
            }
            l
        };
        let span = Range::new(Pos::new(first, 0), Pos::new(last + 1, 0));
        let (s, e) = (self.iter(span.start), self.iter(span.end));
        // The no-spell-check tag is synced at the end instead (ED-22).
        for t in self.tags.all().iter().chain(&self.space_tags()) {
            if t != &self.tags.no_spell {
                self.buffer.remove_tag(t, &s, &e);
            }
        }
        self.buffer.apply_tag(&self.tags.body, &s, &e);
        let mut skips = Vec::new();
        let mut it = s;
        while it < e {
            if it.ends_line() && !it.is_end() {
                let mut next = it;
                next.forward_line();
                self.buffer.apply_tag(&self.tags.blank, &it, &next);
            }
            if !it.forward_line() {
                break;
            }
        }
        let st = self.state.borrow();
        let clip = |r: &Range| -> Option<Range> {
            let a = r.start.max(span.start);
            let b = r.end.min(span.end);
            (a < b).then(|| Range::new(a, b))
        };
        for si in st.index.styles(&st.model, first, last + 1) {
            let (style, r) = &st.model.styles[si];
            if let Some(clipped) = clip(r) {
                if let Some(tag) = self.tags.for_style(*style) {
                    self.apply(tag, clipped);
                }
                if spell::unchecked_style(*style) {
                    skips.extend(self.spell_skip(*r, span));
                }
            }
        }
        // ED-07: wikilinks that don't resolve are dimmed (and drawn with a
        // dashed underline by the view).
        for li in st.index.links(&st.model, first, last + 1) {
            let l = &st.model.links[li];
            if self.is_unresolved(l)
                && let Some(r) = clip(&l.range)
            {
                self.apply(&self.tags.unresolved, r);
            }
            // ED-22: a bare URL isn't prose, nor is a wikilink's target. A
            // Markdown link's URL and an aliased wikilink's `[[target|` are
            // markers; a plain `[[Note]]` shows its target, so it is skipped
            // whole. An alias is prose, and checked (§20).
            let target_shows = l.kind == burrow_core::markdown::LinkKind::Wiki && l.alias.is_none();
            if l.kind == burrow_core::markdown::LinkKind::Auto || target_shows {
                skips.extend(self.spell_skip(l.range, span));
            }
        }
        for i in st.index.elements(&st.model, first, last + 1) {
            let el = &st.model.elements[i];
            if el.range.end < span.start || el.range.start > span.end {
                continue;
            }
            let shown = Self::shown(&st, i);
            for (k, m) in el.markers.iter().enumerate() {
                // ED-22: syntax is never spell-checked, hidden or shown.
                skips.extend(self.spell_skip(*m, span));
                let Some(m) = clip(m) else { continue };
                for (tag, wanted) in self.marker_tags(&st, i, k, shown) {
                    if wanted {
                        self.apply(tag, m);
                    }
                }
            }
            for (tag, r, wanted) in self.rooms(&st, i) {
                if wanted && let Some(r) = clip(&r) {
                    self.apply(&tag, r);
                }
            }
        }
        // ED-22: `![[…]]` embeds name files and notes, so they aren't prose.
        for r in &st.model.embeds {
            if r.end.line >= first && r.start.line <= last {
                skips.extend(self.spell_skip(*r, span));
            }
        }
        self.sync_spell_skips(&s, &e, skips);
        self.restyle_pills(&st, first, last);
        // The tags above were cleared with every space tag, so only the
        // non-zero totals need applying.
        for l in first..=last.min(self.buffer.line_count() - 1) {
            self.apply_space(&st, l, Range::new(Pos::new(l, 0), Pos::new(l + 1, 0)));
        }
    }

    /// Pill room and indent for lines `first..=last`: cleared, then worked
    /// out from the pills on those lines and what is hidden beside them.
    /// Revealing syntax calls this too, so incremental equals full (PERF-01).
    pub(super) fn restyle_pills(&self, st: &State, first: i32, last: i32) {
        let last = last.min(self.buffer.line_count() - 1);
        if first > last {
            return;
        }
        let (s, e) = (
            self.iter(Pos::new(first, 0)),
            self.iter(Pos::new(last + 1, 0)),
        );
        for t in self.tags.pill_tags() {
            self.buffer.remove_tag(t, &s, &e);
        }
        for (tag, from, to) in self.pill_plan(st, first, last) {
            self.buffer.apply_tag(&tag, &from, &to);
        }
    }

    /// The pill room and indent tags lines `first..=last` should carry, as
    /// (tag, from, to). `restyle_pills` applies them; the bench's mismatch
    /// count checks them.
    fn pill_plan(
        &self,
        st: &State,
        first: i32,
        last: i32,
    ) -> Vec<(gtk::TextTag, gtk::TextIter, gtk::TextIter)> {
        let mut plan = Vec::new();
        let mut pills = Vec::new();
        for si in st.index.styles(&st.model, first, last + 1) {
            let (style, r) = &st.model.styles[si];
            if r.start.line == r.end.line
                && (first..=last).contains(&r.start.line)
                && let Some(kind) = match style {
                    Style::Tag => Some(PillKind::Tag),
                    Style::InlineCode => Some(PillKind::Code),
                    _ => None,
                }
            {
                pills.push((kind, *r));
            }
        }
        if pills.is_empty() {
            return plan;
        }
        let space = self.space_width();
        // A pill's horizontal padding and the gap between pills are letter
        // spacing on the space beside it (the buffer text stays as is,
        // ED-01). A space between two pills serves both.
        let mut room: std::collections::HashMap<(i32, i32), (f32, f32)> = Default::default();
        // The visible character beside a pill, if there is one: not the
        // line's end, and not hidden syntax.
        let beside = |it: &gtk::TextIter, line: i32| -> Option<(i32, i32, f32)> {
            let c = it.char();
            (it.line() == line && !it.is_end() && c != '\n' && !it.has_tag(&self.tags.hidden))
                .then_some((
                    it.line(),
                    it.line_index(),
                    if c == ' ' { space } else { 0.0 },
                ))
        };
        for (kind, r) in pills {
            let want = view::pill_pad_x(kind) + view::PILL_GAP / 2.0;
            let mut before = self.iter(r.start);
            let starts_line = {
                let mut p = self.iter(Pos::new(r.start.line, 0));
                while p < before && p.has_tag(&self.tags.hidden) {
                    p.forward_char();
                }
                p >= before
            };
            if starts_line {
                // Flush with the text column, as on R1.
                if let Some(tag) = self.tags.pill_indent(kind) {
                    let from = self.iter(Pos::new(r.start.line, 0));
                    plan.push((tag.clone(), from, self.iter(r.end)));
                }
            } else if before.backward_char()
                && let Some((l, c, base)) = beside(&before, r.start.line)
            {
                let e = room.entry((l, c)).or_default();
                *e = (e.0 + want, base);
            }
            let after = self.iter(r.end);
            if let Some((l, c, base)) = beside(&after, r.start.line) {
                let e = room.entry((l, c)).or_default();
                *e = (e.0 + want, base);
            }
        }
        for ((line, col), (want, base)) in room {
            let it = self.iter(Pos::new(line, col));
            let mut next = it;
            next.forward_char();
            // Where the character is already wide enough, nothing is added.
            if let Some(tag) = self.tags.pill_room(want - base) {
                plan.push((tag.clone(), it, next));
            }
        }
        plan
    }

    /// Code's tab stops every four characters of the code font, as
    /// measured in the view's font at code's scale.
    /// Measured again only when the view's font or scale changed (a text
    /// size or font setting), or the monospace font did,
    /// so the re-parse can call it on every edit.
    pub(super) fn sync_code_tabs(&self) {
        let ctx = self.view.pango_context();
        let Some(mut fd) = ctx.font_description() else {
            return;
        };
        let key = format!("{fd}@{}", self.view.scale_factor());
        if *self.measured.code_tab_key.borrow() == key {
            return;
        }
        *self.measured.code_tab_key.borrow_mut() = key;
        fd.set_family(&tags::monospace_family());
        let size = (fd.size() as f64 * Tags::CODE_SCALE).round() as i32;
        if fd.is_size_absolute() {
            fd.set_absolute_size(size as f64);
        } else {
            fd.set_size(size);
        }
        let layout = self.view.create_pango_layout(Some("    "));
        layout.set_font_description(Some(&fd));
        self.tags.set_code_tab(layout.size().0);
    }

    /// Width of a space in the body font, in px (the pill gap builds on it).
    /// Measured, so a different font or text size gives the right room.
    fn space_width(&self) -> f32 {
        let font = self
            .view
            .pango_context()
            .font_description()
            .map(|d| d.to_string())
            .unwrap_or_default();
        let key = format!("{font}@{}", self.view.scale_factor());
        if let Some((k, w)) = &*self.measured.space_width.borrow()
            && *k == key
        {
            return *w;
        }
        let layout = self.view.create_pango_layout(Some(" "));
        let w = layout.pixel_size().0 as f32;
        let w = if w >= 1.0 { w } else { view::SPACE_WIDTH };
        *self.measured.space_width.borrow_mut() = Some((key, w));
        w
    }

    /// Decorations for the view, minus those whose syntax is showing: a
    /// revealed bullet shows its `-`, a revealed rule its `---`, and a
    /// revealed code block its fence instead of the language label.
    pub(super) fn refresh_decos(&self) {
        use std::collections::{HashMap, HashSet};
        let st = self.state.borrow();
        // Where shown bullets, rules and code blocks start, and which line
        // starts each callout: one pass each, so this stays linear in the
        // model (it was decos x elements).
        let mut shown: HashSet<(ElementKind, i32, i32)> = HashSet::new();
        for (i, e) in st.model.elements.iter().enumerate() {
            if Self::shown(&st, i)
                && (matches!(e.kind, ElementKind::ListItem | ElementKind::Rule)
                    || e.kind.is_code_block())
            {
                let col = if e.kind == ElementKind::ListItem {
                    e.range.start.col
                } else {
                    0
                };
                // Both kinds of code block are keyed as `CodeBlock`.
                let kind = if e.kind.is_code_block() {
                    ElementKind::CodeBlock
                } else {
                    e.kind
                };
                shown.insert((kind, e.range.start.line, col));
            }
        }
        let decos: Vec<Deco> = st
            .model
            .decos
            .iter()
            .filter(|d| match d {
                Deco::Bullet { at, .. } => {
                    !shown.contains(&(ElementKind::ListItem, at.line, at.col))
                }
                Deco::Rule { line } => !shown.contains(&(ElementKind::Rule, *line, 0)),
                Deco::CodeLang { fence, .. } => {
                    !shown.contains(&(ElementKind::CodeBlock, *fence, 0))
                }
                _ => true,
            })
            .cloned()
            .collect();
        let callout_kinds: HashMap<i32, burrow_core::markdown::CalloutKind> = st
            .model
            .decos
            .iter()
            .filter_map(|d| match d {
                Deco::Block {
                    kind: BlockKind::Callout(k),
                    first,
                    ..
                } => Some((*first, *k)),
                _ => None,
            })
            .collect();
        // A hidden callout's icon goes where its title text starts.
        let icons = st
            .model
            .elements
            .iter()
            .enumerate()
            .filter(|(i, e)| e.kind == ElementKind::Callout && !Self::shown(&st, *i))
            .filter_map(|(_, e)| {
                let kind = callout_kinds.get(&e.range.start.line)?;
                Some((e.markers.first()?.end, *kind))
            })
            .collect();
        // Space carried onto a block's first visible line is outside its box.
        let skips = st
            .model
            .decos
            .iter()
            .filter_map(|d| match d {
                Deco::Block { first, .. } => Some((*first, self.block_skip(&st, *first))),
                _ => None,
            })
            .filter(|(_, px)| *px > 0)
            .collect();
        drop(st);
        self.view.set_decos(decos, skips);
        self.view.set_callout_icons(icons);
        self.refresh_unresolved();
    }
}

#[cfg(feature = "dev")]
impl Inner {
    /// Lines `first..=last` whose tags disagree with the model (bench).
    pub(super) fn style_mismatches(&self, first: i32, last: i32) -> usize {
        let st = self.state.borrow();
        let span = Range::new(Pos::new(first, 0), Pos::new(last + 1, 0));
        let at = |p: Pos| self.iter(p);
        let mut bad = 0;
        for l in first..=last.min(self.buffer.line_count() - 1) {
            let it = at(Pos::new(l, 0));
            // An empty last line has no character to carry a tag.
            if !it.is_end() && !it.has_tag(&self.tags.body) {
                bad += 1;
            }
        }
        let clip = |r: &Range| -> Option<Range> {
            let a = r.start.max(span.start);
            let b = r.end.min(span.end);
            (a < b).then(|| Range::new(a, b))
        };
        for (style, r) in &st.model.styles {
            if let Some(r) = clip(r)
                && let Some(tag) = self.tags.for_style(*style)
                && !at(r.start).has_tag(tag)
            {
                bad += 1;
            }
        }
        for li in st.index.links(&st.model, first, last + 1) {
            let l = &st.model.links[li];
            if let Some(r) = clip(&l.range)
                && self.is_unresolved(l) != at(r.start).has_tag(&self.tags.unresolved)
            {
                bad += 1;
            }
        }
        for (i, el) in st.model.elements.iter().enumerate() {
            if Self::shown(&st, i) {
                continue;
            }
            for (k, m) in el.markers.iter().enumerate() {
                let Some(m) = clip(m) else { continue };
                if !at(m.start).has_tag(self.hiding_tag(&st, i, k)) {
                    bad += 1;
                }
            }
        }
        for (tag, from, _) in self.pill_plan(&st, first, last.min(self.buffer.line_count() - 1)) {
            if !from.has_tag(&tag) {
                bad += 1;
            }
        }
        bad
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_gtk_line_breaks() {
        assert_eq!(break_count("a\nb\r\nc\rd\u{2029}e"), 4);
        assert_eq!(break_count("plain"), 0);
        assert_eq!(break_count("\r\n\r\n"), 2);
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
