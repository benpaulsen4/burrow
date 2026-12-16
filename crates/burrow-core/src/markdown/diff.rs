//! Which lines need restyling after an edit (spec PERF-01).
//!
//! The editor re-parses the whole note, then compares the new model with the
//! old one line by line. Each line gets a signature: a hash of every style,
//! element, widget and decoration on it, with line numbers made relative to
//! that line. Lines after the edit are compared with the old line they came
//! from, so inserting a line shifts nothing. A line whose signature changed
//! (or that the edit touched) is dirty.

use super::model::{Deco, Model, Widget};
use super::pos::Range;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Lines an edit touched. New lines `first..=last` replace old lines
/// `first..=last - delta`; old lines after that move by `delta`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub first: i32,
    pub last: i32,
    pub delta: i32,
}

impl Edit {
    /// Text with `newlines` line breaks inserted on line `line`.
    pub fn insert(line: i32, newlines: i32) -> Self {
        Self {
            first: line,
            last: line + newlines,
            delta: newlines,
        }
    }

    /// Text deleted from old line `first` to old line `last`.
    pub fn delete(first: i32, last: i32) -> Self {
        debug_assert!(last >= first, "Edit::delete({first}, {last})");
        Self {
            first,
            last: first,
            delta: first - last,
        }
    }

    /// This edit followed by `next` (whose lines are after this edit).
    pub fn then(self, next: Edit) -> Self {
        let next_old_last = next.last - next.delta;
        let mapped_last = if self.last < next.first {
            self.last
        } else if self.last > next_old_last {
            self.last + next.delta
        } else {
            next.last
        };
        Self {
            first: self.first.min(next.first),
            last: mapped_last.max(next.last),
            delta: self.delta + next.delta,
        }
    }
}

/// A run of lines, both ends included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineSpan {
    pub first: i32,
    pub last: i32,
}

fn rel(r: Range, l: i32) -> (i32, i32, i32, i32) {
    (r.start.line - l, r.start.col, r.end.line - l, r.end.col)
}

/// One signature per line, for a note with `line_count` lines.
pub fn line_signatures(m: &Model, line_count: i32) -> Vec<u64> {
    let n = line_count.max(0) as usize;
    let mut hs: Vec<DefaultHasher> = (0..n).map(|_| DefaultHasher::new()).collect();
    let mut each = |first: i32, last: i32, f: &dyn Fn(&mut DefaultHasher, i32)| {
        for l in first.max(0)..=last.min(n as i32 - 1) {
            f(&mut hs[l as usize], l);
        }
    };
    for (style, r) in &m.styles {
        each(r.start.line, r.end.line, &|h, l| {
            (0u8, style, rel(*r, l)).hash(h)
        });
    }
    for e in &m.elements {
        each(e.range.start.line, e.range.end.line, &|h, l| {
            (1u8, e.kind, rel(e.range, l), e.never_reveal).hash(h);
            for mk in &e.markers {
                rel(*mk, l).hash(h);
            }
        });
    }
    for w in &m.widgets {
        // Element indices are left out: they shift whenever an element is
        // added earlier in the note.
        match w {
            Widget::Task {
                line,
                text_start,
                symbol,
                checked,
                ..
            } => each(*line, *line, &|h, l| {
                (
                    2u8,
                    text_start.col,
                    symbol.col,
                    checked,
                    text_start.line - l,
                )
                    .hash(h)
            }),
            Widget::Image {
                line,
                source,
                size,
                alt,
                ..
            } => each(*line, *line, &|h, _| (3u8, source, size, alt).hash(h)),
            Widget::Table {
                first_line,
                last_line,
                rows,
                ..
            } => each(*first_line, *last_line, &|h, l| {
                (4u8, first_line - l, last_line - l, rows).hash(h)
            }),
        }
    }
    for d in &m.decos {
        match d {
            Deco::Block { kind, first, last } => each(*first, *last, &|h, l| {
                (5u8, kind, first - l, last - l).hash(h)
            }),
            Deco::Pill { kind, range } => each(range.start.line, range.end.line, &|h, l| {
                (6u8, kind, rel(*range, l)).hash(h)
            }),
            Deco::Bullet { at, depth } => {
                each(at.line, at.line, &|h, _| (7u8, at.col, depth).hash(h))
            }
            Deco::Rule { line } => each(*line, *line, &|h, _| 8u8.hash(h)),
            Deco::CodeLang { line, lang, .. } => each(*line, *line, &|h, _| (9u8, lang).hash(h)),
        }
    }
    for r in &m.embeds {
        each(r.start.line, r.end.line, &|h, l| (10u8, rel(*r, l)).hash(h));
    }
    hs.into_iter().map(|h| h.finish()).collect()
}

/// The lines to restyle, as merged spans in the new text's lines.
pub fn dirty_spans(old: &[u64], new: &[u64], edit: Edit) -> Vec<LineSpan> {
    let mut spans: Vec<LineSpan> = Vec::new();
    for (i, sig) in new.iter().enumerate() {
        let l = i as i32;
        let dirty = if l >= edit.first && l <= edit.last {
            true
        } else {
            let o = if l < edit.first { l } else { l - edit.delta };
            o < 0 || o as usize >= old.len() || old[o as usize] != *sig
        };
        if !dirty {
            continue;
        }
        match spans.last_mut() {
            Some(s) if s.last + 1 == l => s.last = l,
            _ => spans.push(LineSpan { first: l, last: l }),
        }
    }
    spans
}

impl Edit {
    /// Where old line `l` is in the new text. Lines inside the edited
    /// region map into the new region (which is dirty anyway).
    pub fn map_line(self, l: i32) -> i32 {
        let old_last = self.last - self.delta;
        if l < self.first {
            l
        } else if l > old_last {
            l + self.delta
        } else {
            l.min(self.last)
        }
    }
}

/// Spans recorded before an edit (still waiting for idle restyle, say),
/// moved to the new text's lines.
pub fn shift_spans(spans: &[LineSpan], edit: Edit) -> Vec<LineSpan> {
    spans
        .iter()
        .map(|s| LineSpan {
            first: edit.map_line(s.first),
            last: edit.map_line(s.last).max(edit.map_line(s.first)),
        })
        .collect()
}

/// Sort and merge spans that overlap or touch.
pub fn merge_spans(mut spans: Vec<LineSpan>) -> Vec<LineSpan> {
    spans.sort_by_key(|s| s.first);
    let mut out: Vec<LineSpan> = Vec::with_capacity(spans.len());
    for s in spans {
        match out.last_mut() {
            Some(prev) if s.first <= prev.last + 1 => prev.last = prev.last.max(s.last),
            _ => out.push(s),
        }
    }
    out
}
