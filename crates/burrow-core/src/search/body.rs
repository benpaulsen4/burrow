//! One note's text as search keeps it, and finding hits in it.
//!
//! - **One copy:** a note whose folding is only ASCII lowercasing (no
//!   accented or other changed letters; `\n` or `\r\n` its line breaks) is
//!   matched in its own text, ASCII-case-insensitively: while searching, it
//!   is lowercased into a scratch buffer the search reuses from note to note
//!   (byte for byte, so offsets are the text's), and each term is found
//!   there with `memchr`'s `memmem`; only its front matter lines and lines
//!   holding formatting marks are folded, line by line. On the fixture this
//!   is 3 to 6 times faster than a case-insensitive aho-corasick automaton
//!   and needs no new dependency. Any other note also keeps a folded copy
//!   of its visible text, its lines joined by `\n`. Both ways give the same
//!   results (the tests check one against the other and against a
//!   reference).
//! - **Front matter** (a valid block) is searched only in its values' leaf
//!   scalars (`frontmatter::Prop::scalar_spans`): every other character of
//!   the block (keys, a nested map's keys, fences, comments, list dashes, a
//!   block scalar's header) folds to a NUL, which no query contains. A
//!   read-only value is searched the same way.
//!   Formatting marks don't apply there.

use super::Query;
use super::fold::{fold_text, fold_visible, folds_as_ascii_case, marks_of, special_lines};
use crate::frontmatter::{self, Parsed};
use crate::markdown;
use std::borrow::Cow;
use std::ops::Range;

/// A valid front matter block's values.
#[derive(Debug, Default)]
pub(super) struct Front {
    /// Where the block ends in the text: everything before it that isn't in
    /// a piece is masked.
    pub(super) end: usize,
    keys: Vec<String>,
    /// The values' bytes, ascending, each with its key's index.
    pieces: Vec<(Range<usize>, usize)>,
}

impl Front {
    pub(super) fn of(text: &str) -> Option<Front> {
        let Parsed::Block(block) = frontmatter::parse(text) else {
            return None;
        };
        let mut f = Front {
            end: block.span.end,
            ..Front::default()
        };
        for (k, prop) in block.props.into_iter().enumerate() {
            f.pieces
                .extend(prop.scalar_spans.into_iter().map(|s| (s, k)));
            f.keys.push(prop.key);
        }
        Some(f)
    }

    /// The piece holding byte `at`.
    fn piece(&self, at: usize) -> Option<&(Range<usize>, usize)> {
        let i = self.pieces.partition_point(|(r, _)| r.start <= at);
        self.pieces[..i].last().filter(|(r, _)| at < r.end)
    }

    pub(super) fn masked(&self, at: usize) -> bool {
        at < self.end && self.piece(at).is_none()
    }

    pub(super) fn property(&self, at: usize) -> Option<String> {
        self.piece(at).map(|(_, k)| self.keys[*k].clone())
    }
}

/// A note's text as search keeps it: owned in the corpus, borrowed for one
/// call of `match_groups` (find in note doesn't copy the text again).
#[derive(Debug, Default)]
pub(super) struct Body<'a> {
    /// The note's text, the one copy; empty when it isn't known.
    pub(super) text: Cow<'a, str>,
    /// Bytes of `text` that matching skips (formatting marks), ascending,
    /// apart, each inside one line.
    marks: Vec<Range<u32>>,
    /// The visible text folded, its lines joined by `\n`, when folding
    /// changes more than ASCII case; `None` when the note is matched in
    /// `text` itself.
    pub(super) folded: Option<String>,
    front: Option<Front>,
}

impl<'a> Body<'a> {
    /// `fold` keeps a folded copy whatever the text (the tests' second way).
    pub(super) fn new(text: Cow<'a, str>, fold: bool) -> Body<'a> {
        let marks = marks_of(&markdown::parse(&text), &text);
        Body::with_marks(text, marks, fold)
    }

    /// `marks` are `marks_of` the text.
    pub(super) fn with_marks(text: Cow<'a, str>, marks: Vec<Range<u32>>, fold: bool) -> Body<'a> {
        let front = Front::of(&text);
        let mut body = Body {
            folded: None,
            marks,
            front,
            text,
        };
        if fold || !folds_as_ascii_case(&body.text) {
            body.folded = Some(fold_text(&body.text, body.front.as_ref(), &body.marks));
        }
        body
    }

    /// The marks in `line` (bytes `base..base + len` of the text), from the
    /// line's start.
    fn marks_in(&self, base: usize, len: usize) -> Vec<Range<usize>> {
        let from = self.marks.partition_point(|m| m.end as usize <= base);
        self.marks[from..]
            .iter()
            .take_while(|m| (m.start as usize) < base + len)
            .map(|m| m.start as usize - base..m.end as usize - base)
            .collect()
    }

    /// Pushes term `k`'s hits: bytes of the folded copy, or of the text
    /// itself (from a match's first visible byte to its last) without one,
    /// where `lower` is the text lowercased and `special` lists the lines
    /// to fold as it goes.
    fn hits(
        &self,
        query: &Query,
        k: usize,
        lower: &str,
        special: &[Range<u32>],
        out: &mut Vec<Range<usize>>,
    ) {
        let finder = &query.finders[k];
        let n = finder.needle().len();
        if let Some(folded) = &self.folded {
            out.extend(finder.find_iter(folded.as_bytes()).map(|at| at..at + n));
            return;
        }
        let plain = |from: usize, to: usize, out: &mut Vec<Range<usize>>| {
            let found = finder.find_iter(&lower.as_bytes()[from..to]);
            out.extend(found.map(|h| from + h..from + h + n));
        };
        let (mut at, mut buf) = (0, String::new());
        // Hits never cross a line, so plain stretches are matched as they
        // are, and each special line on its own.
        for s in special {
            let (a, b) = (s.start as usize, s.end as usize);
            plain(at, a, out);
            buf.clear();
            let marks = self.marks_in(a, b - a);
            match self.front.as_ref() {
                Some(front) if a < front.end => {
                    fold_visible(&self.text[a..b], a, Some(front), &marks, &mut buf, None);
                }
                // Already folded in `lower`: copy what lies between marks.
                _ => {
                    let mut from = 0;
                    for m in &marks {
                        buf.push_str(&lower[a + from..a + m.start]);
                        from = m.end;
                    }
                    buf.push_str(&lower[a + from..b]);
                }
            }
            // Here folding is byte for byte, so a visible byte's place in
            // the line is its place in `buf` plus the marks before it.
            let mut unproject = Unproject::new(&marks);
            out.extend(finder.find_iter(buf.as_bytes()).map(|h| {
                let start = unproject.at(h);
                a + start..a + unproject.at(h + n - 1) + 1
            }));
            at = b;
        }
        plain(at, lower.len(), out);
    }

    /// Every term's hits, merged: `None` when a term is missing from both
    /// the body and the title (`in_title(k)`). `scratch` is reused from
    /// note to note.
    pub(super) fn find(
        &self,
        query: &Query,
        scratch: &mut String,
        in_title: impl Fn(usize) -> bool,
    ) -> Option<Vec<Range<usize>>> {
        let mut hits = Vec::new();
        scratch.clear();
        let special = match self.folded {
            Some(_) => Vec::new(),
            None => {
                scratch.push_str(&self.text);
                scratch.make_ascii_lowercase();
                special_lines(&self.text, self.front.as_ref(), &self.marks)
            }
        };
        for k in 0..query.terms.len() {
            let before = hits.len();
            self.hits(query, k, scratch, &special, &mut hits);
            if hits.len() == before && !in_title(k) {
                return None;
            }
        }
        // One term's hits are already sorted and apart.
        Some(if query.terms.len() > 1 {
            merge(hits)
        } else {
            hits
        })
    }

    /// The first `limit` matching lines, each with its matches' visible
    /// pieces, and how many lines match.
    pub(super) fn lines(&self, hits: &[Range<usize>], limit: usize) -> (Vec<Shown<'_>>, usize) {
        let space = self.folded.as_deref().unwrap_or(&self.text);
        let grouped = group_lines(space, hits, limit);
        let mut lines = Lines::new(&self.text);
        let shown = grouped
            .groups
            .into_iter()
            .map(|g| {
                let (text, base) = lines.nth_line(g.line);
                let marks = self.marks_in(base, text.len());
                let raw = if self.folded.is_some() {
                    map_line(text, base, self.front.as_ref(), &marks, &g.ranges)
                } else {
                    g.ranges
                };
                Shown {
                    line: g.line,
                    text,
                    base,
                    matches: raw.into_iter().map(|r| pieces(r, &marks)).collect(),
                }
            })
            .collect();
        (shown, grouped.lines)
    }

    pub(super) fn property(&self, base: usize, pieces: &[Range<usize>]) -> Option<String> {
        let first = pieces.first()?;
        self.front.as_ref()?.property(base + first.start)
    }

    pub(super) fn heap_size(&self) -> usize {
        let front = self.front.as_ref().map_or(0, |f| {
            f.keys.iter().map(String::capacity).sum::<usize>()
                + f.pieces.capacity() * std::mem::size_of::<(Range<usize>, usize)>()
        });
        let text = match &self.text {
            Cow::Owned(t) => t.capacity(),
            Cow::Borrowed(_) => 0,
        };
        text + self.folded.as_ref().map_or(0, String::capacity)
            + self.marks.capacity() * std::mem::size_of::<Range<u32>>()
            + front
    }
}

/// A matching line: its text, where it starts, and each match's visible
/// pieces (bytes in the line).
pub(super) struct Shown<'a> {
    pub(super) line: usize,
    pub(super) text: &'a str,
    pub(super) base: usize,
    pub(super) matches: Vec<Vec<Range<usize>>>,
}

/// A line's hits, in folded bytes from the folded line's start.
struct Group {
    line: usize,
    ranges: Vec<Range<usize>>,
}

struct Grouped {
    /// The first lines with hits.
    groups: Vec<Group>,
    /// How many lines have hits.
    lines: usize,
}

/// Sorts `hits` (ascending, not overlapping, never across a `\n`) into
/// lines, keeping the first `limit` lines' ranges.
fn group_lines(folded: &str, hits: &[Range<usize>], limit: usize) -> Grouped {
    let bytes = folded.as_bytes();
    let mut out = Grouped {
        groups: Vec::new(),
        lines: 0,
    };
    let (mut line, mut line_start, mut scanned) = (0, 0, 0);
    let mut last_line = None;
    for h in hits {
        for i in memchr::memchr_iter(b'\n', &bytes[scanned..h.start]) {
            line += 1;
            line_start = scanned + i + 1;
        }
        scanned = h.start;
        if last_line != Some(line) {
            last_line = Some(line);
            out.lines += 1;
            if out.groups.len() < limit {
                out.groups.push(Group {
                    line,
                    ranges: Vec::new(),
                });
            }
        }
        if out.lines <= limit
            && let Some(g) = out.groups.last_mut()
        {
            g.ranges.push(h.start - line_start..h.end - line_start);
        }
    }
    out
}

/// Sorted, with overlapping ranges joined.
pub(super) fn merge(mut hits: Vec<Range<usize>>) -> Vec<Range<usize>> {
    hits.sort_unstable_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(hits.len());
    for h in hits {
        match out.last_mut() {
            Some(last) if h.start < last.end => last.end = last.end.max(h.end),
            _ => out.push(h),
        }
    }
    out
}

/// Visible bytes of a line matched in place, back to bytes of the line:
/// each byte's place plus the length of the marks before it. Asked in
/// ascending order, so the whole line costs one pass over its marks.
struct Unproject<'m> {
    marks: &'m [Range<usize>],
    next: usize,
    skipped: usize,
}

impl<'m> Unproject<'m> {
    fn new(marks: &'m [Range<usize>]) -> Self {
        Unproject {
            marks,
            next: 0,
            skipped: 0,
        }
    }

    fn at(&mut self, visible: usize) -> usize {
        while let Some(m) = self.marks.get(self.next)
            && m.start <= visible + self.skipped
        {
            self.skipped += m.len();
            self.next += 1;
        }
        visible + self.skipped
    }
}

/// A visible character as folding mapped it: where its fold starts in the
/// folded line, and its bytes in the line, with any combining marks after
/// it (which fold to nothing).
#[derive(Clone, Copy, Debug)]
pub(super) struct Seg {
    pub(super) folded: usize,
    pub(super) start: usize,
    pub(super) end: usize,
}

/// A range of a folded line as bytes of the line: from the start of the
/// character its first byte folds from to the end of the one its last byte
/// does (marks inside it included; `pieces` cuts them out).
fn map_range(map: &[Seg], r: Range<usize>) -> Range<usize> {
    let at = |f: usize| map[map.partition_point(|s| s.folded <= f) - 1];
    at(r.start).start..at(r.end - 1).end
}

/// Ranges in a folded line, as ranges in the original `line` (which starts
/// at byte `base` of its note's text, and holds `marks`), each on character
/// boundaries and widened to the whole characters it touches, with any
/// combining marks that follow.
pub(super) fn map_line(
    line: &str,
    base: usize,
    front: Option<&Front>,
    marks: &[Range<usize>],
    ranges: &[Range<usize>],
) -> Vec<Range<usize>> {
    // ASCII folds byte for byte (a masked character too).
    if line.is_ascii() && marks.is_empty() {
        return ranges.to_vec();
    }
    let mut map = Vec::new();
    fold_visible(line, base, front, marks, &mut String::new(), Some(&mut map));
    // Widening can make two matches meet inside one character.
    merge(ranges.iter().map(|r| map_range(&map, r.clone())).collect())
}

/// `r` without the `marks` inside it: its visible pieces. Only the marks
/// that meet `r` are looked at (they are ascending and apart), so a line's
/// matches cost what they cover, not matches × marks.
fn pieces(r: Range<usize>, marks: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = r.start;
    let from = marks.partition_point(|m| m.end <= r.start);
    for m in marks[from..].iter().take_while(|m| m.start < r.end) {
        if m.start > at {
            out.push(at..m.start);
        }
        at = at.max(m.end);
    }
    if at < r.end {
        out.push(at..r.end);
    }
    out
}

/// The editor's lines (the `markdown::line_breaks` rule), read forward.
struct Lines<'a> {
    text: &'a str,
    ranges: Box<dyn Iterator<Item = Range<usize>> + 'a>,
    /// The line `ranges` last gave, and its number.
    current: Option<(usize, Range<usize>)>,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        Lines {
            text,
            ranges: Box::new(markdown::line_breaks(text)),
            current: None,
        }
    }

    /// Line `n` (at or after the one last asked for) and the byte it starts
    /// at; empty at the end of the text when there is no such line.
    fn nth_line(&mut self, n: usize) -> (&'a str, usize) {
        debug_assert!(
            self.current.as_ref().is_none_or(|(l, _)| *l <= n),
            "lines are asked for in ascending order"
        );
        loop {
            match &self.current {
                Some((l, r)) if *l == n => return (&self.text[r.clone()], r.start),
                Some((l, _)) if *l > n => break,
                _ => {}
            }
            let next = self.current.as_ref().map_or(0, |(l, _)| l + 1);
            match self.ranges.next() {
                Some(r) => self.current = Some((next, r)),
                None => break,
            }
        }
        ("", self.text.len())
    }
}
