//! THROWAWAY spike code. Turns markdown into styling instructions for the editor.
//!
//! Positions are (line, byte-in-line), both 0-based, which maps directly onto
//! `gtk::TextBuffer::iter_at_line_index`. Nothing here touches GTK.

use comrak::nodes::{LineColumn, NodeValue, Sourcepos};
use comrak::{Arena, Options, parse_document};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub line: i32,
    pub col: i32,
}

impl Pos {
    pub fn new(line: i32, col: i32) -> Self {
        Self { line, col }
    }
}

/// Half-open range: `start` included, `end` excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub start: Pos,
    pub end: Pos,
}

impl Range {
    pub fn new(start: Pos, end: Pos) -> Self {
        Self { start, end }
    }
    /// Cursor "touches" the element if it sits anywhere from just before the
    /// first character to just after the last one.
    pub fn touches(&self, p: Pos) -> bool {
        // One position of slack on each side: reveal while the cursor is
        // *next to* the element, before GTK would skip its invisible markers.
        let before = Pos::new(self.start.line, self.start.col - 1);
        let after = Pos::new(self.end.line, self.end.col + 1);
        before <= p && p <= after
    }
    pub fn overlaps(&self, a: Pos, b: Pos) -> bool {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        a <= self.end && self.start <= b
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Heading(u8),
    Strong,
    Emph,
    Strike,
    Highlight,
    Code,
    Link,
    WikiLink,
    Tag,
    Callout,
    CalloutTitle,
    CodeBlock,
    BlockFirst,
    BlockLast,
    TaskDone,
    FrontMatter,
}

/// Something whose syntax markers hide when the cursor is elsewhere.
#[derive(Clone, Debug)]
pub struct Element {
    pub range: Range,
    pub markers: Vec<Range>,
}

#[derive(Clone, Debug)]
pub enum Widget {
    Task {
        element: usize,
        /// First visible character after the hidden `- [ ] ` marker.
        text_start: Pos,
        /// The character between the brackets.
        symbol: Pos,
        checked: bool,
        line: i32,
    },
    Image {
        element: usize,
        line: i32,
        url: String,
    },
    Table {
        element: usize,
        first_line: i32,
        last_line: i32,
        rows: Vec<Vec<String>>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Callout,
    Code,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillKind {
    Tag,
    Code,
}

#[derive(Clone, Debug)]
pub enum Deco {
    Block {
        kind: BlockKind,
        first: i32,
        last: i32,
    },
    Pill {
        kind: PillKind,
        range: Range,
    },
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub styles: Vec<(Style, Range)>,
    pub elements: Vec<Element>,
    pub widgets: Vec<Widget>,
    pub decos: Vec<Deco>,
}

struct Src<'a> {
    lines: Vec<&'a str>,
}

impl<'a> Src<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            lines: text.split('\n').collect(),
        }
    }
    fn line(&self, l: i32) -> &'a str {
        self.lines.get(l as usize).copied().unwrap_or("")
    }
    fn len(&self, l: i32) -> i32 {
        self.line(l).len() as i32
    }
    fn start(&self, lc: LineColumn) -> Pos {
        Pos::new(lc.line as i32 - 1, lc.column.saturating_sub(1) as i32)
    }
    /// comrak's end position points at the last character (inclusive, in
    /// bytes); turn it into an exclusive end, stepping over multi-byte chars.
    fn end(&self, lc: LineColumn) -> Pos {
        let line = lc.line as i32 - 1;
        if lc.column == 0 {
            return Pos::new(line, 0);
        }
        let col0 = lc.column - 1;
        let text = self.line(line);
        let width = text[col0.min(text.len())..]
            .chars()
            .next()
            .map(char::len_utf8)
            .unwrap_or(0);
        Pos::new(line, (col0 + width).min(text.len()) as i32)
    }
    fn range(&self, sp: Sourcepos) -> Range {
        Range::new(self.start(sp.start), self.end(sp.end))
    }
    /// A whole line including its own newline, so GTK can collapse it to zero height.
    fn whole_line(&self, l: i32) -> Range {
        if (l as usize) + 1 < self.lines.len() {
            Range::new(Pos::new(l, 0), Pos::new(l + 1, 0))
        } else {
            Range::new(Pos::new(l, 0), Pos::new(l, self.len(l)))
        }
    }
    fn slice(&self, r: Range) -> &'a str {
        if r.start.line != r.end.line {
            return "";
        }
        let t = self.line(r.start.line);
        &t[r.start.col as usize..(r.end.col as usize).min(t.len())]
    }
}

static TASK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*(?:[-*+]|\d+[.)])\s+\[)([ xX])\]\s?").unwrap());
static CALLOUT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*>\s?)(\[![A-Za-z-]+\][+-]?\s*)").unwrap());
static QUOTE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*>\s?").unwrap());
static TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s(])(#[\p{L}\p{N}_][\p{L}\p{N}_/-]*)").unwrap());

pub fn parse(text: &str) -> Model {
    let src = Src::new(text);
    let mut m = Model::default();
    let mut no_tags: Vec<Range> = Vec::new();

    let mut opts = Options::default();
    opts.extension.strikethrough = true;
    opts.extension.table = true;
    opts.extension.autolink = true;
    opts.extension.tasklist = true;
    opts.extension.highlight = true;
    opts.extension.wikilinks_title_after_pipe = true;
    opts.extension.front_matter_delimiter = Some("---".into());

    // Front matter: hidden as whole lines (a properties widget would replace it).
    if src.line(0) == "---" {
        if let Some(close) = (1..src.lines.len() as i32).find(|&l| src.line(l) == "---") {
            let r = Range::new(Pos::new(0, 0), src.whole_line(close).end);
            m.styles.push((Style::FrontMatter, r));
            m.elements.push(Element { range: r, markers: vec![r] });
            no_tags.push(r);
        }
    }

    let arena = Arena::new();
    let root = parse_document(&arena, text, &opts);

    for node in root.descendants() {
        let ast = node.data.borrow();
        let r = src.range(ast.sourcepos);
        match &ast.value {
            NodeValue::Heading(h) if !h.setext => {
                let line = src.line(r.start.line);
                let hashes = line.trim_start().bytes().take_while(|&b| b == b'#').count();
                let lead = line.len() - line.trim_start().len();
                let spaces = line[lead + hashes..].bytes().take_while(|&b| b == b' ').count();
                let marker = Range::new(
                    Pos::new(r.start.line, 0),
                    Pos::new(r.start.line, (lead + hashes + spaces) as i32),
                );
                let whole = Range::new(Pos::new(r.start.line, 0), Pos::new(r.start.line, src.len(r.start.line)));
                m.styles.push((Style::Heading(h.level), whole));
                m.elements.push(Element { range: whole, markers: vec![marker] });
            }
            NodeValue::Strong | NodeValue::Emph | NodeValue::Strikethrough | NodeValue::Highlight => {
                let (style, n) = match &ast.value {
                    NodeValue::Strong => (Style::Strong, 2),
                    NodeValue::Emph => (Style::Emph, 1),
                    NodeValue::Highlight => (Style::Highlight, 2),
                    _ => {
                        let n = src.line(r.start.line)[r.start.col as usize..]
                            .bytes()
                            .take_while(|&b| b == b'~')
                            .count() as i32;
                        (Style::Strike, n)
                    }
                };
                m.styles.push((style, r));
                m.elements.push(delimited(r, n));
            }
            NodeValue::Code(c) => {
                let n = c.num_backticks as i32;
                m.styles.push((Style::Code, r));
                m.decos.push(Deco::Pill { kind: PillKind::Code, range: r });
                m.elements.push(delimited(r, n));
                no_tags.push(r);
            }
            NodeValue::Link(_) => {
                m.styles.push((Style::Link, r));
                let raw = src.line(r.start.line);
                if raw.as_bytes().get(r.start.col as usize) == Some(&b'[') {
                    let text_end = node
                        .last_child()
                        .map(|c| src.end(c.data.borrow().sourcepos.end))
                        .unwrap_or(Pos::new(r.start.line, r.start.col + 1));
                    m.elements.push(Element {
                        range: r,
                        markers: vec![
                            Range::new(r.start, Pos::new(r.start.line, r.start.col + 1)),
                            Range::new(text_end, r.end),
                        ],
                    });
                }
                no_tags.push(r);
            }
            NodeValue::WikiLink(_) => {
                m.styles.push((Style::WikiLink, r));
                let raw = src.slice(r);
                let open_end = match raw.find('|') {
                    Some(i) => r.start.col + i as i32 + 1,
                    None => r.start.col + 2,
                };
                m.elements.push(Element {
                    range: r,
                    markers: vec![
                        Range::new(r.start, Pos::new(r.start.line, open_end)),
                        Range::new(Pos::new(r.end.line, r.end.col - 2), r.end),
                    ],
                });
                no_tags.push(r);
            }
            NodeValue::Image(link) => {
                let alone = node.parent().is_some_and(|p| {
                    matches!(p.data.borrow().value, NodeValue::Paragraph)
                        && p.first_child().is_some_and(|c| std::ptr::eq(c, node))
                        && p.last_child().is_some_and(|c| std::ptr::eq(c, node))
                });
                if alone {
                    let element = m.elements.len();
                    m.elements.push(Element { range: r, markers: vec![r] });
                    m.widgets.push(Widget::Image { element, line: r.start.line, url: link.url.clone() });
                }
                no_tags.push(r);
            }
            NodeValue::BlockQuote => {
                let (first, last) = (r.start.line, r.end.line);
                let mut markers = Vec::new();
                let mut is_callout = false;
                for l in first..=last {
                    let line = src.line(l);
                    if l == first {
                        if let Some(c) = CALLOUT_RE.captures(line) {
                            is_callout = true;
                            let end = c.get(0).unwrap().end() as i32;
                            markers.push(Range::new(Pos::new(l, 0), Pos::new(l, end)));
                            m.styles.push((Style::CalloutTitle, Range::new(Pos::new(l, end), Pos::new(l, src.len(l)))));
                            continue;
                        }
                    }
                    if let Some(q) = QUOTE_RE.find(line) {
                        markers.push(Range::new(Pos::new(l, 0), Pos::new(l, q.end() as i32)));
                    }
                }
                let whole = Range::new(Pos::new(first, 0), Pos::new(last, src.len(last)));
                m.styles.push((Style::Callout, whole));
                m.styles.push((Style::BlockFirst, Range::new(Pos::new(first, 0), Pos::new(first, src.len(first)))));
                m.styles.push((Style::BlockLast, Range::new(Pos::new(last, 0), Pos::new(last, src.len(last)))));
                let _ = is_callout; // plain quotes get the same box in the spike
                m.decos.push(Deco::Block { kind: BlockKind::Callout, first, last });
                m.elements.push(Element { range: whole, markers });
            }
            NodeValue::CodeBlock(cb) if cb.fenced => {
                let (first, last) = (r.start.line, r.end.line);
                let fence = src.line(last).trim_start();
                let closed = last > first && (fence.starts_with("```") || fence.starts_with("~~~"));
                let mut markers = vec![src.whole_line(first)];
                if closed && last > first {
                    markers.push(src.whole_line(last));
                }
                let inner_first = first + 1;
                let inner_last = if closed { last - 1 } else { last };
                if inner_last >= inner_first {
                    m.styles.push((Style::CodeBlock, Range::new(Pos::new(inner_first, 0), Pos::new(inner_last, src.len(inner_last)))));
                    m.styles.push((Style::BlockFirst, Range::new(Pos::new(inner_first, 0), Pos::new(inner_first, src.len(inner_first)))));
                    m.styles.push((Style::BlockLast, Range::new(Pos::new(inner_last, 0), Pos::new(inner_last, src.len(inner_last)))));
                }
                let whole = Range::new(Pos::new(first, 0), Pos::new(last, src.len(last)));
                m.decos.push(Deco::Block { kind: BlockKind::Code, first, last });
                m.elements.push(Element { range: whole, markers });
                no_tags.push(whole);
            }
            NodeValue::TaskItem(_) => {
                let l = r.start.line;
                let line = src.line(l);
                if let Some(c) = TASK_RE.captures(line) {
                    let marker = Range::new(Pos::new(l, 0), Pos::new(l, c.get(0).unwrap().end() as i32));
                    let sym = c.get(2).unwrap();
                    let checked = sym.as_str() != " ";
                    let element = m.elements.len();
                    m.elements.push(Element { range: marker, markers: vec![marker] });
                    if checked {
                        m.styles.push((Style::TaskDone, Range::new(marker.end, Pos::new(l, src.len(l)))));
                    }
                    m.widgets.push(Widget::Task {
                        element,
                        text_start: marker.end,
                        symbol: Pos::new(l, sym.start() as i32),
                        checked,
                        line: l,
                    });
                }
            }
            NodeValue::Table(_) => {
                let (first, last) = (r.start.line, r.end.line);
                let rows: Vec<Vec<String>> = (first..=last)
                    .map(|l| src.line(l))
                    .filter(|t| !t.trim().chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')))
                    .map(|t| {
                        t.trim().trim_start_matches('|').trim_end_matches('|').split('|').map(|c| c.trim().to_string()).collect()
                    })
                    .collect();
                let whole = Range::new(Pos::new(first, 0), Pos::new(last, src.len(last)));
                // Every table line vanishes except the last newline, which carries the widget's space.
                let mut markers: Vec<Range> = (first..last).map(|l| src.whole_line(l)).collect();
                markers.push(Range::new(Pos::new(last, 0), Pos::new(last, src.len(last))));
                let element = m.elements.len();
                m.elements.push(Element { range: whole, markers });
                m.widgets.push(Widget::Table { element, first_line: first, last_line: last, rows });
                no_tags.push(whole);
            }
            _ => {}
        }
    }

    for (l, line) in src.lines.iter().enumerate() {
        for c in TAG_RE.captures_iter(line) {
            let g = c.get(1).unwrap();
            let r = Range::new(Pos::new(l as i32, g.start() as i32), Pos::new(l as i32, g.end() as i32));
            if no_tags.iter().any(|n| n.overlaps(r.start, r.end)) {
                continue;
            }
            m.styles.push((Style::Tag, r));
            m.decos.push(Deco::Pill { kind: PillKind::Tag, range: r });
        }
    }
    m
}

fn delimited(r: Range, n: i32) -> Element {
    Element {
        range: r,
        markers: vec![
            Range::new(r.start, Pos::new(r.start.line, r.start.col + n)),
            Range::new(Pos::new(r.end.line, r.end.col - n), r.end),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(src: &str, r: Range) -> String {
        let lines: Vec<&str> = src.split('\n').collect();
        if r.start.line == r.end.line {
            lines[r.start.line as usize][r.start.col as usize..r.end.col as usize].to_string()
        } else {
            format!("<{r:?}>")
        }
    }

    #[test]
    fn strong_markers_are_the_asterisks() {
        let s = "Install **Fedora Server** now";
        let m = parse(s);
        let e = &m.elements[0];
        assert_eq!(text_of(s, e.range), "**Fedora Server**");
        assert_eq!(text_of(s, e.markers[0]), "**");
        assert_eq!(text_of(s, e.markers[1]), "**");
    }

    #[test]
    fn wikilink_with_alias_hides_target() {
        let s = "See [[Network notes|the network notes]] ok";
        let m = parse(s);
        let e = &m.elements[0];
        assert_eq!(text_of(s, e.markers[0]), "[[Network notes|");
        assert_eq!(text_of(s, e.markers[1]), "]]");
    }

    #[test]
    fn link_markers_wrap_the_text() {
        let s = "the [Podman docs](https://docs.podman.io) here";
        let m = parse(s);
        let e = &m.elements[0];
        assert_eq!(text_of(s, e.markers[0]), "[");
        assert_eq!(text_of(s, e.markers[1]), "](https://docs.podman.io)");
    }

    #[test]
    fn positions_survive_front_matter_and_multibyte() {
        let s = "---\na: b\n---\n# Café **naïve** x";
        let m = parse(s);
        let strong = m.elements.iter().find(|e| e.markers.len() == 2 && e.range.start.line == 3).unwrap();
        assert_eq!(text_of(s, strong.range), "**naïve**");
    }

    #[test]
    fn task_and_tag() {
        let s = "- [ ] Configure restic backups #todo\n";
        let m = parse(s);
        assert!(matches!(m.widgets[0], Widget::Task { checked: false, .. }));
        let tag = m.styles.iter().find(|(st, _)| *st == Style::Tag).unwrap().1;
        assert_eq!(text_of(s, tag), "#todo");
    }
}

#[cfg(test)]
mod sample_check {
    use super::*;
    #[test]
    fn no_range_past_line_end() {
        let s = std::fs::read_to_string("samples/home-server.md").unwrap();
        let lines: Vec<&str> = s.split('\n').collect();
        let m = parse(&s);
        let mut all: Vec<(String, Range)> = m.styles.iter().map(|(st, r)| (format!("{st:?}"), *r)).collect();
        for e in &m.elements { for mk in &e.markers { all.push(("marker".into(), *mk)); } all.push(("elem".into(), e.range)); }
        for (n, r) in all {
            for p in [r.start, r.end] {
                let len = lines.get(p.line as usize).map(|l| l.len() as i32).unwrap_or(-1);
                if p.col > len { println!("BAD {n} {r:?} line len {len}"); }
            }
        }
    }
}
