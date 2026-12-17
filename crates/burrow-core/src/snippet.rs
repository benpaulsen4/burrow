//! The snippet search, backlinks and the tag filter show for a line (NAV-05,
//! NAV-06, LINK-03; §20, R4 "Search, backlinks and the tag filter show
//! snippets one way").
//!
//! - **Visible text:** the line as the editor shows it with no element
//!   active. Every marker of every element on the line is left out
//!   (`Element::markers`): heading `#`s, list and task markers, quote `>`s,
//!   emphasis, code, highlight and strikethrough markers, a wikilink's
//!   brackets (and its target when it has an alias), a Markdown link's
//!   brackets and URL, a code fence. What has no hidden syntax stays:
//!   ordered-list numbers, code, a note embed, a block reference.
//! - **Widget lines** (an image on its own line, a rule, a table, a
//!   callout's header, front matter) are drawn as something other than
//!   their text, so they show as search always showed them: without a
//!   leading block marker, `**`, `__`, `~~`, `==` and backtick pairs, and a
//!   link shown as its text ([`written_markers`]).
//! - **Highlights** (`marks`, bytes): a search match keeps the markers
//!   inside it, so no highlight loses text ([`of_line`]). A backlink's link
//!   is shown as the editor shows it, and its highlight is what is left of
//!   it ([`of_link`]).
//! - **`omit`** is left out too: the tag filter's tags.
//! - **Whitespace:** runs become one space, and the ends are trimmed.
//! - **The cut:** text over [`CHARS`] characters is cut around the first
//!   highlight: the highlight first, then a third of the room left before
//!   it and the rest after it, with "…" at each cut. A highlight the cut
//!   splits is clipped; one wholly outside is dropped. With no highlight,
//!   the text is cut from its start.

use crate::edit::{Prefix, prefix};
use crate::markdown::{ElementKind, Model, Pos, Src};
use crate::ranges::merge_ranges;
use std::borrow::Cow;
use std::ops::Range;

/// A snippet is cut to about this many characters: three lines or so of
/// the sidebar (C2's are one or two).
pub const CHARS: usize = 120;

/// A line as a result shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snippet {
    pub text: String,
    /// The highlights in `text`, bytes, ascending and not overlapping: the
    /// search matches, the backlink's link, or none for the tag filter.
    pub marks: Vec<Range<usize>>,
}

/// Line `line` of `text` (parsed as `model`) with the search matches
/// `marks`, leaving out `omit`; both are byte ranges in the line as
/// written.
pub fn of_line(
    text: &str,
    model: &Model,
    line: i32,
    marks: &[Range<usize>],
    omit: &[Range<usize>],
) -> Snippet {
    let src = Src::new(text);
    let base = src.offset(Pos::new(line, 0));
    Hidden::of(model, &src).line(src.line(line), base, marks, omit, &[])
}

/// Line `line` of `text` for a backlink: `link` (bytes in the line as
/// written, to the line's end if it goes on) is shown as the editor shows
/// it, and highlighted.
pub fn of_link(text: &str, model: &Model, line: i32, link: Range<usize>) -> Snippet {
    let src = Src::new(text);
    let base = src.offset(Pos::new(line, 0));
    Hidden::of(model, &src).link(src.line(line), base, link)
}

/// What the editor hides in one note: built once per note, then asked for
/// each line a result shows.
#[derive(Debug, Default)]
pub(crate) struct Hidden {
    /// The markers, bytes of the text, ascending, apart, each inside one
    /// line.
    markers: Vec<Range<u32>>,
    /// The widget lines, bytes of the text from each line's start to its
    /// end, ascending.
    widgets: Vec<Range<u32>>,
}

impl Hidden {
    /// Everything the editor hides in the note.
    pub(crate) fn of(model: &Model, src: &Src) -> Hidden {
        Hidden::build(model, src, |_| true, true)
    }

    /// What the editor hides on `lines` (ascending), for the few lines a
    /// note's links or tags are on.
    pub(crate) fn on_lines(model: &Model, src: &Src, lines: &[i32]) -> Hidden {
        Hidden::build(model, src, |l| lines.binary_search(&l).is_ok(), true)
    }

    /// What the editor hides besides heading and inline markers, which
    /// search keeps as its marks: it passes them to [`Hidden::line`].
    pub(crate) fn beside_marks(model: &Model, src: &Src) -> Hidden {
        Hidden::build(model, src, |_| true, false)
    }

    fn build(model: &Model, src: &Src, wanted: impl Fn(i32) -> bool, inline: bool) -> Hidden {
        let span = |l: i32| {
            let a = src.offset(Pos::new(l, 0));
            a as u32..(a + src.line(l).len()) as u32
        };
        let mut widgets: Vec<Range<u32>> = Vec::new();
        let mut markers: Vec<Range<u32>> = Vec::new();
        let front = model.front_matter.iter();
        let blocks = (model.elements.iter())
            .filter(|e| {
                use ElementKind::*;
                matches!(e.kind, Table | Image | Rule | FrontMatter)
            })
            .map(|e| e.range);
        for r in front.copied().chain(blocks) {
            // A block that ends at the next line's start doesn't hold it.
            let last = if r.end.col == 0 && r.end.line > r.start.line {
                r.end.line - 1
            } else {
                r.end.line
            };
            let lines = r.start.line..=last.min(src.line_count() - 1);
            widgets.extend(lines.filter(|l| wanted(*l)).map(span));
        }
        for e in &model.elements {
            match e.kind {
                ElementKind::Callout if wanted(e.range.start.line) => {
                    widgets.push(span(e.range.start.line));
                }
                ElementKind::Table
                | ElementKind::Image
                | ElementKind::Rule
                | ElementKind::FrontMatter => continue,
                ElementKind::Heading | ElementKind::Inline if !inline => continue,
                _ => {}
            }
            for m in &e.markers {
                let lines = m.start.line..=m.end.line.min(src.line_count() - 1);
                for l in lines.filter(|l| wanted(*l)) {
                    let from = if l == m.start.line {
                        m.start
                    } else {
                        Pos::new(l, 0)
                    };
                    let to = if l == m.end.line {
                        m.end
                    } else {
                        Pos::new(l, src.len(l))
                    };
                    let (a, b) = (src.offset(from), src.offset(to));
                    if a < b {
                        markers.push(a as u32..b as u32);
                    }
                }
            }
        }
        // Sorted, touching and overlapping ones joined, kept tight: search
        // keeps one per note.
        let merge = |mut v: Vec<Range<u32>>| {
            v.sort_unstable_by_key(|r| r.start);
            v.dedup_by(|next, last| {
                let join = next.start <= last.end;
                if join {
                    last.end = last.end.max(next.end);
                }
                join
            });
            v.shrink_to_fit();
            v
        };
        Hidden {
            markers: merge(markers),
            widgets: merge(widgets),
        }
    }

    /// The line `text` that starts at byte `base` of the note, as search
    /// shows it with its matches `marks` (see [`of_line`]), leaving out
    /// `omit` and, unless it is a widget line, `inline` (the heading and
    /// inline markers a [`Hidden::beside_marks`] leaves out), all bytes of
    /// the line.
    pub(crate) fn line(
        &self,
        text: &str,
        base: usize,
        marks: &[Range<usize>],
        omit: &[Range<usize>],
        inline: &[Range<usize>],
    ) -> Snippet {
        let widget = self.is_widget(base);
        let hidden = |window: Range<usize>| {
            let mut out = self.hidden(text, base, window.clone(), widget);
            let more = omit.iter().chain(if widget { &[][..] } else { inline });
            out.extend(more.filter(|r| overlaps(r, &window)).cloned());
            out
        };
        build(text, hidden, marks, true)
    }

    /// The line `text` that starts at byte `base` of the note, for a
    /// backlink at `link` (see [`of_link`]).
    pub(crate) fn link(&self, text: &str, base: usize, link: Range<usize>) -> Snippet {
        let link = link.start.min(text.len())..link.end.min(text.len());
        let widget = self.is_widget(base);
        build(text, |w| self.hidden(text, base, w, widget), &[link], false)
    }

    /// What is hidden in the line `text` at byte `base`, bytes from its
    /// start, in `window` or reaching into it.
    fn hidden(
        &self,
        text: &str,
        base: usize,
        window: Range<usize>,
        widget: bool,
    ) -> Vec<Range<usize>> {
        if widget {
            let mut all = written_markers(text);
            all.retain(|r| overlaps(r, &window));
            return all;
        }
        let (from, to) = (base + window.start, base + window.end);
        let first = self.markers.partition_point(|m| (m.end as usize) <= from);
        self.markers[first..]
            .iter()
            .take_while(|m| (m.start as usize) < to)
            .map(|m| m.start as usize - base..m.end as usize - base)
            .collect()
    }

    /// Whether the line at byte `base` is a widget line.
    fn is_widget(&self, base: usize) -> bool {
        let at = self.widgets.partition_point(|w| (w.start as usize) <= base);
        at > 0 && base <= self.widgets[at - 1].end as usize
    }

    pub(crate) fn heap_size(&self) -> usize {
        (self.markers.capacity() + self.widgets.capacity()) * size_of::<Range<u32>>()
    }
}

/// Whether `a` and `b` share a byte.
fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

/// The snippet of `line` without what `hidden` gives for a window of it,
/// with `marks` moved into it (see the module's rules); `keep` keeps the
/// hidden bytes inside a mark. Only a window around the first mark is
/// read, widened until it holds all the cut shows, so a long line costs a
/// few hundred bytes, not the line.
fn build(
    line: &str,
    hidden: impl Fn(Range<usize>) -> Vec<Range<usize>>,
    marks: &[Range<usize>],
    keep: bool,
) -> Snippet {
    // About what the cut shows on either side, in bytes of ASCII.
    build_in(line, hidden, marks, keep, CHARS / 3 + 8, CHARS + 8)
}

/// [`build`], reading `before` bytes before the first mark and `after`
/// past its end first.
fn build_in(
    line: &str,
    hidden: impl Fn(Range<usize>) -> Vec<Range<usize>>,
    marks: &[Range<usize>],
    keep: bool,
    mut before: usize,
    mut after: usize,
) -> Snippet {
    let len = line.len();
    let fits = |r: &&Range<usize>| {
        r.start < r.end
            && r.end <= len
            && line.is_char_boundary(r.start)
            && line.is_char_boundary(r.end)
    };
    let ordered = marks.windows(2).all(|w| w[0].end <= w[1].start);
    let marks: Cow<[Range<usize>]> = if ordered && marks.iter().all(|m| fits(&m)) {
        Cow::Borrowed(marks)
    } else {
        Cow::Owned(merge_ranges(
            marks.iter().filter(fits).cloned().collect(),
            false,
        ))
    };
    let first = marks.first().cloned().unwrap_or(0..0);
    loop {
        let mut lo = first.start.saturating_sub(before);
        while !line.is_char_boundary(lo) {
            lo -= 1;
        }
        let mut hi = first.end.saturating_add(after).min(len);
        while !line.is_char_boundary(hi) {
            hi += 1;
        }
        let shift = |r: &Range<usize>| r.start.max(lo) - lo..r.end.min(hi) - lo;
        let mut hidden = hidden(lo..hi);
        if lo > 0 || hi < len {
            hidden.iter_mut().for_each(|r| *r = shift(r));
        }
        let inside: Cow<[Range<usize>]> = if lo == 0 && hi == len {
            Cow::Borrowed(&marks)
        } else {
            let inside = marks.iter().filter(|m| overlaps(m, &(lo..hi)));
            Cow::Owned(inside.map(shift).collect())
        };
        let (text, shown) = visible(&line[lo..hi], hidden, &inside, keep);
        if let Some(snippet) = cut(text, shown, lo > 0, hi < len) {
            return snippet;
        }
        before = before.saturating_mul(4);
        after = after.saturating_mul(4);
    }
}

/// `line` without `hidden`, its whitespace runs made one space and its ends
/// trimmed, and `marks` (ascending, apart) moved into it.
fn visible(
    line: &str,
    hidden: Vec<Range<usize>>,
    marks: &[Range<usize>],
    keep: bool,
) -> (String, Vec<Range<usize>>) {
    let mut hidden = hidden;
    // Sorted by start, overlapping or not: a range that covers a byte comes
    // before any that starts after it.
    hidden.sort_unstable_by_key(|r| r.start);
    let mut text = String::with_capacity(line.len());
    let mut shown = Vec::with_capacity(marks.len());
    let (mut h, mut m) = (0, 0);
    // The current mark's first and last characters that show, in `text`.
    let mut open: Option<Range<usize>> = None;
    let mut space = false;
    for (i, c) in line.char_indices() {
        while m < marks.len() && marks[m].end <= i {
            shown.extend(open.take());
            m += 1;
        }
        while h < hidden.len() && hidden[h].end <= i {
            h += 1;
        }
        let in_mark = m < marks.len() && marks[m].start <= i;
        let dropped = h < hidden.len() && hidden[h].start <= i;
        if dropped && !(keep && in_mark) {
            continue;
        }
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space && !text.is_empty() {
            text.push(' ');
        }
        space = false;
        let at = text.len();
        text.push(c);
        // A mark runs from the first character of it that shows to the end
        // of the last.
        if in_mark {
            let start = open.as_ref().map_or(at, |o| o.start);
            open = Some(start..text.len());
        }
    }
    shown.extend(open);
    (text, shown)
}

/// `text` cut to [`CHARS`] characters around its first mark. `text` is a
/// window of the line, cut short before (`more_before`) or after it; `None`
/// when the cut needs what lies past such an end.
fn cut(
    text: String,
    marks: Vec<Range<usize>>,
    more_before: bool,
    more_after: bool,
) -> Option<Snippet> {
    let whole = !more_before && !more_after;
    if text.len() <= CHARS && whole {
        return Some(Snippet { text, marks });
    }
    let first = marks.first().cloned().unwrap_or(0..0);
    let s = text[..first.start].chars().count();
    let e = s + text[first.start..first.end].chars().count();
    let total = e + text[first.end..].chars().count();
    if total <= CHARS {
        return whole.then_some(Snippet { text, marks });
    }
    // The mark first, then a third of the room left before it.
    let mark = (e - s).min(CHARS);
    let from = s.saturating_sub((CHARS - mark) / 3);
    let to = (from + CHARS).min(total);
    let from = from.min(to - CHARS);
    if (more_before && from == 0) || (more_after && to == total) {
        return None;
    }
    let byte = |c: usize| text.char_indices().nth(c).map_or(text.len(), |(b, _)| b);
    let lo = byte(from);
    let hi = lo
        + text[lo..]
            .char_indices()
            .nth(to - from)
            .map_or(text.len() - lo, |(b, _)| b);
    let mut out = text;
    out.truncate(hi);
    out.replace_range(..lo, if from > 0 { "…" } else { "" });
    let shift = if from > 0 { '…'.len_utf8() } else { 0 };
    if to < total {
        out.push('…');
    }
    let marks = (marks.into_iter())
        .filter(|m| m.start < hi && m.end > lo)
        .map(|m| m.start.max(lo) - lo + shift..m.end.min(hi) - lo + shift)
        .collect();
    Some(Snippet { text: out, marks })
}

/// The markers a widget line drops, by search's old scan of the text: a
/// leading block marker (a heading's `#`s, a quote's `>`, the editor's list
/// or task marker), `**`, `__`, `~~` and `==` pairs that open before a
/// non-space, backtick pairs, a wikilink's brackets and target when it has
/// an alias, a link's brackets and URL. Single `*` and `_` stay.
fn written_markers(line: &str) -> Vec<Range<usize>> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut at = line.len() - line.trim_start().len();
    loop {
        let n = block_marker(&line[at..]);
        if n == 0 {
            break;
        }
        out.push(at..at + n);
        at += n;
    }
    let find =
        |from: usize, pat: &str| line.get(from..).and_then(|t| t.find(pat)).map(|i| from + i);
    while at < b.len() {
        let rest = &b[at..];
        if rest.starts_with(b"[[") || rest.starts_with(b"![[") {
            let open = if rest[0] == b'!' { 3 } else { 2 };
            if let Some(close) = find(at + open, "]]") {
                let inner = &line[at + open..close];
                // `[[target|alias]]` shows the alias, `[[target]]` the target.
                let shown = inner.rfind('|').map_or(at + open, |i| at + open + i + 1);
                out.push(at..shown);
                out.push(close..close + 2);
                at = close + 2;
                continue;
            }
        }
        // `[text](url)`: the first `]` after the `[` must open the URL.
        if rest[0] == b'['
            && let Some(mid) = find(at + 1, "]")
            && b.get(mid + 1) == Some(&b'(')
            && let Some(close) = find(mid + 2, ")")
        {
            let bang = usize::from(at > 0 && b[at - 1] == b'!');
            out.push(at - bang..at + 1);
            out.push(mid..close + 1);
            at = mid;
            continue;
        }
        let pair = ["**", "__", "~~", "=="]
            .into_iter()
            .find(|d| rest.starts_with(d.as_bytes()));
        if let Some(d) = pair
            && !matches!(b.get(at + 2), None | Some(b' '))
            && let Some(close) = find(at + 2, d)
        {
            out.push(at..at + 2);
            out.push(close..close + 2);
            at += 2;
            continue;
        }
        if rest[0] == b'`'
            && let Some(close) = find(at + 1, "`")
            && close > at + 1
        {
            out.push(at..at + 1);
            out.push(close..close + 1);
            at = close + 1;
            continue;
        }
        at += 1;
    }
    out
}

/// The length of a block marker at the start of `s` (a heading's `#`s, a
/// quote's `>`, a list's bullet or number, a task's box), with the blank
/// after it; 0 if there is none.
fn block_marker(s: &str) -> usize {
    let b = s.as_bytes();
    let spaced = |n: usize| (b.get(n) == Some(&b' ')).then_some(n + 1);
    let hashes = b.iter().take_while(|c| **c == b'#').count();
    if (1..=6).contains(&hashes) {
        return spaced(hashes).unwrap_or(0);
    }
    if b.first() == Some(&b'>') {
        return spaced(1).unwrap_or(1);
    }
    // A list or task marker is the editor's (`edit::prefix`).
    match prefix(s) {
        Prefix {
            quote: 0,
            item: Some(item),
            ..
        } => item.content,
        _ => 0,
    }
}

#[cfg(test)]
// A line with one mark is the usual case.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;
    use crate::markdown;

    /// The snippet of line `line` of `text`, with its marks' text.
    fn snip(text: &str, line: i32, marks: &[Range<usize>]) -> (String, Vec<String>) {
        let s = of_line(text, &markdown::parse(text), line, marks, &[]);
        let shown = s
            .marks
            .iter()
            .map(|r| s.text[r.clone()].to_string())
            .collect();
        (s.text, shown)
    }

    /// The snippet of line `line` of `text` for a backlink at `link`, with
    /// the link's text.
    fn link(text: &str, line: i32, link: Range<usize>) -> (String, Vec<String>) {
        let s = of_link(text, &markdown::parse(text), line, link);
        let shown = s
            .marks
            .iter()
            .map(|r| s.text[r.clone()].to_string())
            .collect();
        (s.text, shown)
    }

    /// The snippet of a one-line note, without marks.
    fn plain(text: &str) -> String {
        snip(text, 0, &[]).0
    }

    #[test]
    fn every_marker_the_editor_hides_is_hidden() {
        for (text, want) in [
            ("## Backups", "Backups"),
            ("## Closed ##", "Closed"),
            ("- item", "item"),
            ("* item", "item"),
            (
                "- [ ] Configure **restic** backups #todo",
                "Configure restic backups #todo",
            ),
            ("* [x] done", "done"),
            ("> quoted `code` here", "quoted code here"),
            (
                "a ==hi== and ~~gone~~ and __strong__ and ***both***",
                "a hi and gone and strong and both",
            ),
            ("see [text][ref] here\n\n[ref]: T.md", "see text here"),
        ] {
            assert_eq!(plain(text), want, "{text:?}");
        }
        // The editor's list rule: a tab after the marker, any blanks, an
        // empty item.
        for (text, want) in [("-\tx", "x"), ("-  x", "x"), ("1.\tx", "1. x"), ("-", "")] {
            assert_eq!(plain(text), want, "{text:?}");
        }
        // A nested item, a quote in a list, a callout's body.
        assert_eq!(snip("- a\n  - nested **b**", 1, &[]).0, "nested b");
        assert_eq!(snip("- a\n  > quoted", 1, &[]).0, "quoted");
        assert_eq!(snip("> [!note] Title\n> body **b**", 1, &[]).0, "body b");
        // A fence and a setext underline show nothing.
        assert_eq!(snip("```rust\nlet x = 1;\n```", 0, &[]).0, "");
        assert_eq!(snip("```rust\nlet x = 1;\n```", 2, &[]).0, "");
        assert_eq!(snip("Setext\n======", 1, &[]).0, "");
        assert_eq!(snip("Setext\n======", 0, &[]).0, "Setext");
    }

    #[test]
    fn what_the_editor_shows_stays() {
        for text in [
            // Ordered-list numbers, code, escapes, a note embed, a block
            // reference, an autolink and an inline image have no hidden
            // syntax (§6, ED-03).
            "12. restic init",
            "see \\*not em\\* here",
            "![[Note]]",
            "see [[A#^blk]] here",
            "see <https://x.y> here",
            "see ![alt](p.png) inline",
            "1234567890. x",
            "[ ] x",
        ] {
            assert_eq!(plain(text), text, "{text:?}");
        }
        // Code shows as written.
        assert_eq!(snip("```\nlet x = **y**;\n```", 1, &[]).0, "let x = **y**;");
        assert_eq!(plain("a `**b**` c"), "a **b** c");
    }

    #[test]
    fn single_star_and_underscore_emphasis_is_hidden_but_not_lookalikes() {
        assert_eq!(plain("an *em* and _em_ word"), "an em and em word");
        assert_eq!(plain("x == y and 2 * 3"), "x == y and 2 * 3");
        assert_eq!(plain("snake_case_name"), "snake_case_name");
    }

    #[test]
    fn a_wikilink_shows_its_target_or_its_alias() {
        let t = "Nightly restic target for [[Home server setup]].";
        assert_eq!(
            link(t, 0, 26..47),
            (
                "Nightly restic target for Home server setup.".into(),
                vec!["Home server setup".into()]
            )
        );
        let t = "see [[Home server setup|the server]] now";
        assert_eq!(
            link(t, 0, 4..36),
            ("see the server now".into(), vec!["the server".into()])
        );
        assert_eq!(plain("[[Note#Head]]"), "Note#Head");
        // A link the editor shows as written is highlighted whole.
        assert_eq!(
            link("see ![[Note]] here", 0, 4..13),
            ("see ![[Note]] here".into(), vec!["![[Note]]".into()])
        );
        // A link on more than one line: to the end of its first.
        assert_eq!(link("[[a\nb]]", 0, 0..20).1, ["[[a"]);
    }

    #[test]
    fn a_markdown_link_shows_its_text() {
        let t = "Read [the plan](Plan.md) soon";
        assert_eq!(
            link(t, 0, 5..24),
            ("Read the plan soon".into(), vec!["the plan".into()])
        );
        assert_eq!(plain("see [x] and [docs](u) now"), "see [x] and docs now");
    }

    #[test]
    fn a_marker_inside_a_mark_is_kept() {
        // The match `[[Home` keeps its brackets; the closing ones hide.
        let t = "for [[Home server]] now";
        assert_eq!(
            snip(t, 0, &[4..10]),
            ("for [[Home server now".into(), vec!["[[Home".into()])
        );
        // A match across a hidden marker: both pieces keep their place.
        let t = "a **bold** b";
        assert_eq!(
            snip(t, 0, &[4..8, 11..12]),
            ("a bold b".into(), vec!["bold".into(), "b".into()])
        );
        assert_eq!(snip(t, 0, &[2..6]).1, ["**bo"]);
    }

    #[test]
    fn multibyte_text_around_markers() {
        assert_eq!(
            snip("é **ünï** ü", 0, &[5..10]),
            ("é ünï ü".into(), vec!["ünï".into()])
        );
    }

    #[test]
    fn omitted_ranges_are_left_out() {
        let t = "buy #a milk #a/b and #c eggs";
        let s = of_line(t, &markdown::parse(t), 0, &[], &[4..6, 12..16]);
        assert_eq!(
            s,
            Snippet {
                text: "buy milk and #c eggs".into(),
                marks: vec![]
            }
        );
        let t = "#a starts the line";
        let s = of_line(t, &markdown::parse(t), 0, &[], &[0..2]);
        assert_eq!(s.text, "starts the line");
        let t = "- [ ] todo #a";
        let s = of_line(t, &markdown::parse(t), 0, &[], &[11..13]);
        assert_eq!(s.text, "todo");
    }

    #[test]
    fn whitespace_runs_become_one_space_and_the_ends_are_trimmed() {
        assert_eq!(plain("   padded \t  text   "), "padded text");
        assert_eq!(
            snip("   hello   world  ", 0, &[11..16]),
            ("hello world".into(), vec!["world".into()])
        );
    }

    #[test]
    fn widget_lines_keep_what_search_showed() {
        // An image or an image embed on its own line: its alt text or
        // alias; a rule and a table as written, without inline markers; a
        // callout's header without its `>`; front matter as written.
        assert_eq!(plain("![alt text](pic.png)"), "alt text");
        assert_eq!(plain("![[Pic.png]]"), "Pic.png");
        assert_eq!(plain("---"), "---");
        let table = "| a | b |\n|---|---|\n| **c** | d |";
        assert_eq!(snip(table, 0, &[]).0, "| a | b |");
        assert_eq!(snip(table, 1, &[]).0, "|---|---|");
        assert_eq!(snip(table, 2, &[]).0, "| c | d |");
        assert_eq!(plain("> [!note] Callout title"), "[!note] Callout title");
        let front = "---\nstatus: **draft**\nup: \"[[T]]\"\ntags:\n  - work\n---\nbody";
        assert_eq!(
            snip(front, 1, &[10..15]),
            ("status: draft".into(), vec!["draft".into()])
        );
        assert_eq!(
            snip(front, 2, &[7..8]),
            ("up: \"T\"".into(), vec!["T".into()])
        );
        assert_eq!(
            link(front, 2, 5..10),
            ("up: \"T\"".into(), vec!["T".into()])
        );
        assert_eq!(
            link("![[Pic.png]]", 0, 0..12),
            ("Pic.png".into(), vec!["Pic.png".into()])
        );
        assert_eq!(
            link("![alt](pic.png)", 0, 0..15),
            ("alt".into(), vec!["alt".into()])
        );
        assert_eq!(snip(front, 4, &[]).0, "work");
    }

    #[test]
    fn a_short_line_is_not_cut() {
        let line = "x".repeat(CHARS);
        assert_eq!(plain(&line), line);
    }

    #[test]
    fn a_long_line_is_cut_around_its_first_mark() {
        // The middle: a third of the room before the mark, "…" each side.
        let line = format!(
            "{} [[Target]] {}",
            "before ".repeat(40),
            "after ".repeat(40)
        );
        let start = line.find("[[").unwrap();
        let (s, m) = link(&line, 0, start..start + 10);
        assert_eq!(m, ["Target"]);
        assert!(s.starts_with('…') && s.ends_with('…'), "{s}");
        assert_eq!(s.chars().count(), CHARS + 2);
        let before = s.find("Target").unwrap();
        assert_eq!(s[..before].chars().count(), 1 + (CHARS - 6) / 3);
        // The start and the end keep the whole room.
        let line = format!("[[Target]] {}", "tail ".repeat(60));
        let (s, m) = link(&line, 0, 0..10);
        assert!(!s.starts_with('…') && s.ends_with('…'), "{s}");
        assert_eq!((m[0].as_str(), s.chars().count()), ("Target", CHARS + 1));
        let line = format!("{}[[Target]]", "head ".repeat(60));
        let start = line.find("[[").unwrap();
        let (s, m) = link(&line, 0, start..start + 10);
        assert!(s.starts_with('…') && !s.ends_with('…'), "{s}");
        assert_eq!((m[0].as_str(), s.chars().count()), ("Target", CHARS + 1));
        // No mark: from the start.
        let line = "word ".repeat(60);
        let s = plain(&line);
        assert!(s.starts_with("word") && s.ends_with('…'), "{s}");
    }

    #[test]
    fn every_mark_inside_the_cut_stays() {
        let line = format!("{}restic and restic{}", "a ".repeat(100), " b".repeat(100));
        let at = line.find("restic").unwrap();
        let (s, m) = snip(&line, 0, &[at..at + 6, at + 11..at + 17]);
        assert!(s.starts_with('…') && s.ends_with('…'), "{s}");
        assert_eq!(m, ["restic", "restic"]);
    }

    #[test]
    fn the_cut_keeps_multibyte_characters_whole() {
        let line = format!("{} [[Ünï]] {}", "é".repeat(150), "ü".repeat(150));
        let start = line.find("[[").unwrap();
        let (s, m) = link(&line, 0, start..start + "[[Ünï]]".len());
        assert_eq!(m, ["Ünï"]);
        assert_eq!(s.chars().count(), CHARS + 2);
    }

    #[test]
    fn a_mark_the_cut_splits_is_clipped_and_one_outside_is_dropped() {
        let line = format!("{}needle{} needle", "a ".repeat(200), " b".repeat(200));
        let first = 400..406;
        let last = line.len() - 6..line.len();
        let (s, m) = snip(&line, 0, &[first, last]);
        assert!(s.starts_with('…') && s.ends_with('…'));
        assert_eq!(m, ["needle"]);
        // A mark longer than the room: its start, cut.
        let line = format!("ab {} cd", "x".repeat(300));
        let (s, m) = snip(&line, 0, &[3..303]);
        assert_eq!(m, ["x".repeat(CHARS)]);
        assert_eq!(s, format!("…{}…", "x".repeat(CHARS)));
    }

    #[test]
    fn a_mark_outside_the_line_is_dropped() {
        assert_eq!(snip("short", 0, &[9..12]), ("short".into(), vec![]));
        assert_eq!(snip("é", 0, &[1..2]), ("é".into(), vec![]));
    }

    proptest::proptest! {
        /// Reading a window around the first mark gives what reading the
        /// whole line gives.
        #[test]
        fn a_window_reads_as_the_whole_line(
            words in proptest::collection::vec("[a-zé ]{0,12}|\\*\\*|\\[\\[|\\]\\]| {3}", 0..120),
            mark in 0usize..2000,
            size in 1usize..40,
            before in 1usize..300,
            after in 1usize..300,
        ) {
            let line = words.concat();
            let model = markdown::parse(&line);
            let src = Src::new(&line);
            let hidden = Hidden::of(&model, &src);
            let mut start = mark.min(line.len());
            while !line.is_char_boundary(start) {
                start -= 1;
            }
            let mut end = (start + size).min(line.len());
            while !line.is_char_boundary(end) {
                end += 1;
            }
            for keep in [true, false] {
                let widget = hidden.is_widget(0);
                let get = |w: Range<usize>| hidden.hidden(&line, 0, w, widget);
                let marks = [start..end];
                let small = build_in(&line, get, &marks, keep, before, after);
                let whole = build_in(&line, get, &marks, keep, line.len(), line.len());
                proptest::prop_assert_eq!(small, whole);
            }
        }
    }
}
