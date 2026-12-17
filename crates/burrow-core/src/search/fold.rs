//! Folding text for matching, and finding the formatting marks matching skips.
//!
//! Search folding (decompose, drop combining marks, lowercase) is not
//! `title::fold` (NFC, lowercase): the two rules differ on purpose, since a
//! search for `e` should find `é` and a title's identity should not.
//!
//! - **Folding** is per character: canonical decomposition, combining marks
//!   dropped, lowercase (as `vault::natural_cmp` folds). It never looks at a
//!   character's neighbours, so folded text maps back to the original one
//!   line at a time.
//! - **Formatting marks** (§20, "Search and find match across formatting
//!   marks"): the markers the editor hides for bold, italic, strikethrough,
//!   highlight, inline code and headings (`markdown::parse`'s `Heading` and
//!   `Inline` elements, including a setext underline) are left out of the
//!   visible text, so "some bold" finds `Some **bold**` and typing `**`
//!   finds nothing. A match's reported ranges are its visible pieces: one
//!   match across a mark is several ranges, and never covers a mark (a
//!   combining mark after a closing marker still joins the match). Links,
//!   fenced code and table cells keep their text as written. Lines never
//!   shift: a mark never takes a line break with it.

use super::body::{Front, Seg};
use crate::markdown::{self, ElementKind, Model, Pos, Src};
use std::ops::Range;
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

/// What each byte of a front matter character that isn't a value's folds to.
pub(super) const MASK: char = '\0';

/// The note's visible text folded, each line break a `\n`.
pub(super) fn fold_text(text: &str, front: Option<&Front>, marks: &[Range<u32>]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut m = 0;
    for (n, r) in markdown::line_breaks(text).enumerate() {
        let (at, end) = (r.start, r.end);
        let line = &text[at..end];
        let from = m;
        while m < marks.len() && (marks[m].start as usize) < end {
            m += 1;
        }
        if n > 0 {
            out.push('\n');
        }
        if from < m || front.is_some_and(|f| at < f.end) {
            let marks: Vec<Range<usize>> = (marks[from..m].iter())
                .map(|r| r.start as usize - at..r.end as usize - at)
                .collect();
            fold_visible(line, at, front, &marks, &mut out, None);
        } else {
            fold_line(line, &mut out);
        }
    }
    out
}

/// One line's visible text folded onto `out`: `marks` (from the line's
/// start) left out, front matter outside values masked. With `map`, records
/// each visible character's fold (from where the line starts in `out`).
pub(super) fn fold_visible(
    line: &str,
    base: usize,
    front: Option<&Front>,
    marks: &[Range<usize>],
    out: &mut String,
    mut map: Option<&mut Vec<Seg>>,
) {
    let origin = out.len();
    let mut m = 0;
    for (i, c) in line.char_indices() {
        while m < marks.len() && marks[m].end <= i {
            m += 1;
        }
        if m < marks.len() && marks[m].start <= i {
            continue;
        }
        let before = out.len();
        if front.is_some_and(|f| f.masked(base + i)) {
            // One mask byte per byte of the character: in-place matching
            // relies on front matter folding byte for byte.
            for _ in 0..c.len_utf8() {
                out.push(MASK);
            }
        } else {
            fold_char(c, out);
        }
        if let Some(map) = map.as_deref_mut() {
            let end = i + c.len_utf8();
            if out.len() > before {
                map.push(Seg {
                    folded: before - origin,
                    start: i,
                    end,
                });
            } else if let Some(last) = map.last_mut() {
                // A combining mark joins the character before it, even
                // across a hidden closing marker (`**b**\u{301}`); `pieces`
                // cuts the marker back out.
                last.end = end;
            }
        }
    }
}

/// The formatting marks matching skips (§20): the markers of `Heading` and
/// `Inline` elements as the editor hides them, cut at line ends, as bytes
/// of `text`, ascending and apart. `model` is `markdown::parse(text)`.
pub(super) fn marks_of(model: &Model, text: &str) -> Vec<Range<u32>> {
    marks_in(model, &Src::new(text))
}

/// [`marks_of`] with the text's lines already split.
pub(super) fn marks_in(model: &Model, src: &Src) -> Vec<Range<u32>> {
    let mut out: Vec<Range<u32>> = Vec::new();
    let elements = (model.elements.iter())
        .filter(|e| matches!(e.kind, ElementKind::Heading | ElementKind::Inline));
    for marker in elements.flat_map(|e| &e.markers) {
        for l in marker.start.line..=marker.end.line {
            let from = if l == marker.start.line {
                marker.start
            } else {
                Pos::new(l, 0)
            };
            let to = if l == marker.end.line {
                marker.end
            } else {
                Pos::new(l, src.len(l))
            };
            let (a, b) = (src.offset(from), src.offset(to));
            if a < b {
                out.push(a as u32..b as u32);
            }
        }
    }
    out.sort_unstable_by_key(|r| (r.start, r.end));
    let mut merged: Vec<Range<u32>> = Vec::with_capacity(out.len());
    for r in out {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    merged
}

/// Whether folding `text` is only ASCII lowercasing, with `\n` or `\r\n` its
/// only line break: then it can be matched in place. (Lines are counted by
/// their `\n`, and no term holds a `\r`; a lone `\r` or U+2029 needs the
/// folded copy, whose breaks are all `\n`.)
pub(super) fn folds_as_ascii_case(text: &str) -> bool {
    let b = text.as_bytes();
    let lone_cr = memchr::memchr_iter(b'\r', b).any(|i| b.get(i + 1) != Some(&b'\n'));
    if lone_cr {
        return false;
    }
    if text.is_ascii() {
        return true;
    }
    let mut buf = String::new();
    text.chars().all(|c| {
        if c.is_ascii() {
            return true;
        }
        buf.clear();
        fold_char(c, &mut buf);
        c != '\u{2029}' && buf.len() == c.len_utf8() && buf.starts_with(c)
    })
}

/// The lines (`\n`-ended) matching folds as it goes: front matter lines and
/// lines holding marks, as their text's bytes, ascending.
pub(super) fn special_lines(
    text: &str,
    front: Option<&Front>,
    marks: &[Range<u32>],
) -> Vec<Range<u32>> {
    let b = text.as_bytes();
    let line_of = |at: usize| {
        let start = memchr::memrchr(b'\n', &b[..at]).map_or(0, |i| i + 1);
        let end = memchr::memchr(b'\n', &b[at..]).map_or(b.len(), |i| at + i);
        start as u32..end as u32
    };
    let mut out: Vec<Range<u32>> = Vec::new();
    let mut at = 0;
    while front.is_some_and(|f| at < f.end) && at <= b.len() {
        let line = line_of(at);
        at = line.end as usize + 1;
        out.push(line);
    }
    for m in marks {
        // A mark on the line already listed: one scan per line, not per
        // mark (a long line can hold thousands).
        if out.last().is_some_and(|l| m.start <= l.end) {
            continue;
        }
        out.push(line_of(m.start as usize));
    }
    out
}

/// One line folded, ASCII runs in bulk.
fn fold_line(line: &str, out: &mut String) {
    let mut rest = line;
    while !rest.is_empty() {
        let ascii = rest
            .bytes()
            .position(|b| !b.is_ascii())
            .unwrap_or(rest.len());
        let from = out.len();
        out.push_str(&rest[..ascii]);
        out[from..].make_ascii_lowercase();
        rest = &rest[ascii..];
        if let Some(c) = rest.chars().next() {
            fold_char(c, out);
            rest = &rest[c.len_utf8()..];
        }
    }
}

pub(super) fn fold_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        fold_char(c, &mut out);
    }
    out
}

/// One character folded: decomposed, combining marks dropped, lowercase. It
/// may fold to nothing (a mark) or to several characters (a Hangul
/// syllable's jamo).
pub(super) fn fold_char(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
        return;
    }
    decompose_canonical(c, |d| {
        if !is_combining_mark(d) {
            out.extend(d.to_lowercase().filter(|l| !is_combining_mark(*l)));
        }
    });
}
