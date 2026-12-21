//! Positions in a note's text.
//!
//! A [`Pos`] is (line, byte-in-line), both 0-based, using **GTK's** idea of
//! lines: a line ends at `\n`, `\r\n`, a lone `\r`, or U+2029 PARAGRAPH
//! SEPARATOR. That maps directly onto `gtk::TextBuffer::iter_at_line_index`.
//! comrak counts lines differently (it ignores U+2029) and never sees a
//! leading byte-order mark, so its positions are converted through absolute
//! byte offsets (spec ED-02).

use comrak::nodes::{LineColumn, Sourcepos};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub line: i32,
    pub col: i32,
}

impl Pos {
    pub const fn new(line: i32, col: i32) -> Self {
        Self { line, col }
    }
}

/// Half-open range: `start` included, `end` excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Range {
    pub start: Pos,
    pub end: Pos,
}

impl Range {
    pub const fn new(start: Pos, end: Pos) -> Self {
        Self { start, end }
    }

    /// True when `p` is inside the range or on either edge of it.
    pub fn contains_inclusive(&self, p: Pos) -> bool {
        self.start <= p && p <= self.end
    }

    /// True when a collapsed cursor should activate this element: the cursor,
    /// or the character position either side of it on its line, is inside the
    /// range or on its edge (spec ED-03; GTK skips invisible text, so the
    /// element must reveal *before* the cursor would jump over its markers,
    /// §6.1 G6). Neighbours are whole grapheme clusters, never bytes, and
    /// never on another line.
    pub fn touches(&self, c: Caret) -> bool {
        self.contains_inclusive(c.before)
            || self.contains_inclusive(c.at)
            || self.contains_inclusive(c.after)
    }

    /// True when the selection between `a` and `b` (either order) shares at
    /// least one character with this range. Edges that only meet don't count,
    /// so a triple-click selection that ends at (n + 1, 0) doesn't reveal the
    /// next line (§6.1 G6). An empty selection overlaps nothing.
    pub fn overlaps(&self, a: Pos, b: Pos) -> bool {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        a < b && a < self.end && self.start < b
    }

    pub fn is_empty(&self) -> bool {
        self.start >= self.end
    }
}

/// A collapsed cursor, with the grapheme cluster boundaries either side of it
/// on its own line (equal to `at` at the start or end of the line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caret {
    pub at: Pos,
    pub before: Pos,
    pub after: Pos,
}

impl Caret {
    /// The caret at `at`, given the text of its line (without the line
    /// break). A column past the end or inside a character is clamped back
    /// to the nearest character boundary. `before` and `after` are the
    /// neighbouring grapheme cluster boundaries.
    pub fn new(at: Pos, line: &str) -> Self {
        let mut col = (at.col.max(0) as usize).min(line.len());
        while !line.is_char_boundary(col) {
            col -= 1;
        }
        // Neighbours are the adjacent grapheme cluster boundaries, so a
        // combining mark or ZWJ sequence is never split (ED-03).
        let mut before = 0;
        let mut after = line.len();
        let ends = line.grapheme_indices(true).map(|(i, g)| i + g.len());
        for b in std::iter::once(0).chain(ends) {
            if b < col {
                before = b;
            } else if b > col {
                after = b;
                break;
            }
        }
        let p = |c: usize| Pos::new(at.line, c as i32);
        Self {
            at: p(col),
            before: p(before),
            after: p(after),
        }
    }
}

pub(crate) const BOM: &str = "\u{feff}";
const PARAGRAPH_SEPARATOR: &str = "\u{2029}";

/// Each line's byte range, without its break, by GTK's rule: `\n`, `\r\n`, a
/// lone `\r` and U+2029 each end a line. Text with no break is one line, the
/// empty text is one empty line, and a trailing break leaves an empty last
/// line.
pub fn line_breaks(text: &str) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    line_breaks_with(text, true)
}

/// [`line_breaks`], where U+2029 ends a line only if `paragraph_separator_breaks`
/// (GTK's lines, true, count it; comrak's, false, do not).
pub(crate) fn line_breaks_with(
    text: &str,
    paragraph_separator_breaks: bool,
) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
    let bytes = text.as_bytes();
    let mut at = Some(0);
    std::iter::from_fn(move || {
        let start = at?;
        let mut i = start;
        while i < bytes.len() {
            let delim = match bytes[i] {
                b'\n' => 1,
                b'\r' if bytes.get(i + 1) == Some(&b'\n') => 2,
                b'\r' => 1,
                0xE2 if paragraph_separator_breaks
                    && text[i..].starts_with(PARAGRAPH_SEPARATOR) =>
                {
                    3
                }
                _ => 0,
            };
            if delim > 0 {
                at = Some(i + delim);
                return Some(start..i);
            }
            i += 1;
        }
        at = None;
        Some(start..bytes.len())
    })
}

/// Byte offsets where each line starts, and where each line's text ends
/// (before its delimiter).
fn line_table(text: &str, paragraph_separator_breaks: bool) -> (Vec<usize>, Vec<usize>) {
    line_breaks_with(text, paragraph_separator_breaks)
        .map(|r| (r.start, r.end))
        .unzip()
}

/// The note's text, with conversions from comrak's positions to GTK's.
pub(crate) struct Src<'a> {
    text: &'a str,
    starts: Vec<usize>,
    ends: Vec<usize>,
    /// Line starts as comrak counts them, in the BOM-less text it parsed.
    cm_starts: Vec<usize>,
    bom: usize,
}

impl<'a> Src<'a> {
    pub fn new(text: &'a str) -> Self {
        let bom = if text.starts_with(BOM) { BOM.len() } else { 0 };
        let (starts, ends) = line_table(text, true);
        let (cm_starts, _) = line_table(&text[bom..], false);
        Self {
            text,
            starts,
            ends,
            cm_starts,
            bom,
        }
    }

    /// `markers` as bytes of the text, cut at line ends, keeping the pieces
    /// on lines `wanted` takes, ascending, with touching and overlapping
    /// ones joined. Search's marks and the snippets' hidden markers are
    /// both made this way.
    pub(crate) fn spans<'m>(
        &self,
        markers: impl IntoIterator<Item = &'m Range>,
        wanted: impl Fn(i32) -> bool,
    ) -> Vec<std::ops::Range<u32>> {
        let mut out = Vec::new();
        for m in markers {
            let lines = m.start.line..=m.end.line.min(self.line_count() - 1);
            for l in lines.filter(|l| wanted(*l)) {
                let from = if l == m.start.line {
                    m.start
                } else {
                    Pos::new(l, 0)
                };
                let to = if l == m.end.line {
                    m.end
                } else {
                    Pos::new(l, self.len(l))
                };
                out.push(self.offset(from) as u32..self.offset(to) as u32);
            }
        }
        crate::ranges::merge_ranges(out, true)
    }

    /// What comrak should parse: the text without a leading BOM.
    pub fn comrak_input(&self) -> &'a str {
        &self.text[self.bom..]
    }

    pub fn line_count(&self) -> i32 {
        self.starts.len() as i32
    }

    /// A line's text without its delimiter ("" past the end).
    pub fn line(&self, l: i32) -> &'a str {
        if l < 0 {
            return "";
        }
        match (self.starts.get(l as usize), self.ends.get(l as usize)) {
            (Some(&a), Some(&b)) => &self.text[a..b],
            _ => "",
        }
    }

    pub fn len(&self, l: i32) -> i32 {
        self.line(l).len() as i32
    }

    /// The byte offset of a position in the whole text (BOM included),
    /// clamped to its line.
    pub(crate) fn offset(&self, p: Pos) -> usize {
        let l = (p.line.max(0) as usize).min(self.starts.len() - 1);
        self.starts[l] + (p.col.max(0) as usize).min(self.ends[l] - self.starts[l])
    }

    pub(crate) fn pos_of(&self, abs: usize) -> Pos {
        let l = self.starts.partition_point(|&s| s <= abs).saturating_sub(1);
        let col = abs
            .saturating_sub(self.starts[l])
            .min(self.ends[l] - self.starts[l]);
        Pos::new(l as i32, col as i32)
    }

    fn abs_of_cm(&self, lc: LineColumn) -> Option<usize> {
        let line_start = *self.cm_starts.get(lc.line.checked_sub(1)?)?;
        Some(self.bom + line_start + lc.column.checked_sub(1)?)
    }

    /// Start of a comrak position (1-based, inclusive, bytes).
    pub fn start(&self, lc: LineColumn) -> Pos {
        match self.abs_of_cm(lc) {
            Some(abs) => self.pos_of(abs.min(self.text.len())),
            None => Pos::new(lc.line as i32 - 1, 0),
        }
    }

    /// End of a comrak position (1-based, in bytes). comrak points at (a byte
    /// of) the last character; the exclusive end is the character boundary
    /// after that byte, so a multi-byte final character is included whole.
    pub fn end(&self, lc: LineColumn) -> Pos {
        let Some(abs) = self.abs_of_cm(lc) else {
            return Pos::new(lc.line as i32 - 1, 0);
        };
        let abs = abs.min(self.text.len());
        // comrak points at the last *byte* of the final character (or at its
        // first byte): either way, step to the next character boundary.
        let mut end = (abs + 1).min(self.text.len());
        while !self.text.is_char_boundary(end) {
            end += 1;
        }
        self.pos_of(end)
    }

    pub fn range(&self, sp: Sourcepos) -> Range {
        Range::new(self.start(sp.start), self.end(sp.end))
    }

    /// The whole line *including its own delimiter*, so the editor can
    /// collapse it to zero height (spec §6.1 G7). The last line has none.
    pub fn whole_line(&self, l: i32) -> Range {
        if l + 1 < self.line_count() {
            Range::new(Pos::new(l, 0), Pos::new(l + 1, 0))
        } else {
            self.text_range(l)
        }
    }

    /// The line's text, without its delimiter.
    pub fn text_range(&self, l: i32) -> Range {
        Range::new(Pos::new(l, 0), Pos::new(l, self.len(l)))
    }

    /// Text of a single-line range ("" for multi-line ranges).
    pub fn slice(&self, r: Range) -> &'a str {
        if r.start.line != r.end.line {
            return "";
        }
        let t = self.line(r.start.line);
        let a = (r.start.col.max(0) as usize).min(t.len());
        let b = (r.end.col.max(0) as usize).min(t.len());
        t.get(a..b.max(a)).unwrap_or("")
    }

    fn pos_ok(&self, p: Pos) -> bool {
        p.line >= 0
            && p.line < self.line_count()
            && p.col >= 0
            && p.col <= self.len(p.line)
            && self.line(p.line).is_char_boundary(p.col as usize)
    }

    /// comrak occasionally reports nonsense positions (for example for a
    /// wikilink broken across lines). Anything that fails this is skipped.
    pub fn valid(&self, r: Range) -> bool {
        r.start <= r.end && self.pos_ok(r.start) && self.pos_ok(r.end)
    }
}

/// The display column after `s` (a line's start): a tab moves to the next
/// multiple of four, as CommonMark counts indentation.
pub(crate) fn columns(s: &str) -> usize {
    s.chars().fold(0, |col, c| match c {
        '\t' => col + 4 - col % 4,
        _ => col + 1,
    })
}

#[cfg(test)]
#[path = "pos_tests.rs"]
mod tests;
