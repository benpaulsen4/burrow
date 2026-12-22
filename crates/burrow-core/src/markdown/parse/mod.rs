//! Markdown text → [`Model`]. Pure: no GTK, no I/O.
//!
//! [`visit`] hands each AST node to the function for its kind: block
//! structure in `blocks`, list items in `lists`, inline spans in `inline`,
//! links and images in `links`, tables in `tables`.

mod blocks;
mod inline;
mod links;
mod lists;
mod tables;

use super::model::*;
use super::pos::{Pos, Range, Src};
use comrak::nodes::{AstNode, NodeValue};
use comrak::{Arena, Options, parse_document};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

static TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s(])(#[\p{L}\p{N}_][\p{L}\p{N}_/-]*)").unwrap());

fn options() -> Options<'static> {
    let mut o = Options::default();
    o.extension.strikethrough = true;
    o.extension.table = true;
    o.extension.autolink = true;
    o.extension.tasklist = true;
    o.extension.highlight = true;
    o.extension.wikilinks_title_after_pipe = true;
    o.extension.front_matter_delimiter = Some("---".into());
    o
}

/// Parse a whole note.
pub fn parse(text: &str) -> Model {
    let src = Src::new(text);
    let mut m = Model::default();
    // Ranges where `#word` is not a tag.
    let mut no_tags: Vec<Range> = Vec::new();

    front_matter(&src, &mut m, &mut no_tags);

    let arena = Arena::new();
    let root = parse_document(&arena, src.comrak_input(), &options());
    // The element each AST node produced, keyed by node address, so every
    // element can point at its nearest enclosing element (ED-03).
    let mut owners: HashMap<*const AstNode, usize> = HashMap::new();
    for node in root.descendants() {
        let parent = node
            .ancestors()
            .skip(1)
            .find_map(|a| owners.get(&std::ptr::from_ref(a)).copied());
        let before = m.elements.len();
        visit(node, &src, &mut m, &mut no_tags, parent);
        if m.elements.len() > before {
            owners.insert(std::ptr::from_ref(node), before);
        }
    }
    tags(&src, &mut m, &no_tags);
    m.embeds
        .sort_unstable_by_key(|r| (r.start.line, r.start.col));
    m
}

/// The line index of the closing fence, when line 0 opens front matter. This
/// is the one rule for front matter; the title module uses it too.
pub(crate) fn front_matter_close(src: &Src) -> Option<i32> {
    close_fence(&mut (0..src.line_count()).map(|l| src.line(l)))
}

/// Reads `lines` (each without its delimiter) up to the closing fence.
fn close_fence<S: AsRef<str>>(lines: &mut impl Iterator<Item = S>) -> Option<i32> {
    let first = lines.next()?;
    let first = first.as_ref();
    if first.strip_prefix(super::pos::BOM).unwrap_or(first) != "---" {
        return None;
    }
    // Like comrak, an immediately adjacent `---` is a thematic break, not an
    // empty front matter block.
    lines
        .enumerate()
        .find(|(i, l)| *i >= 1 && l.as_ref() == "---")
        .map(|(i, _)| i as i32 + 1)
}

/// The front matter's range, as `parse` finds it, from a note's leading
/// lines as GTK splits them (each without its delimiter). Reads only as far
/// as one line past the closing fence, so it's cheap on a long note: the
/// editor's guard uses it while a re-parse is pending (ED-05).
pub fn front_matter_in_lines<S: AsRef<str>>(lines: impl IntoIterator<Item = S>) -> Option<Range> {
    let mut lines = lines.into_iter();
    let close = close_fence(&mut lines)?;
    // Like `Src::whole_line`: up to the next line, or the end of the last.
    let end = match lines.next() {
        Some(_) => Pos::new(close + 1, 0),
        None => Pos::new(close, "---".len() as i32),
    };
    Some(Range::new(Pos::new(0, 0), end))
}

fn front_matter(src: &Src, m: &mut Model, no_tags: &mut Vec<Range>) {
    let Some(close) = front_matter_close(src) else {
        return;
    };
    let r = Range::new(Pos::new(0, 0), src.whole_line(close).end);
    m.styles.push((Style::FrontMatter, r));
    m.elements.push(Element {
        kind: ElementKind::FrontMatter,
        range: r,
        markers: vec![r],
        never_reveal: true,
        parent: None,
    });
    m.front_matter = Some(r);
    no_tags.push(r);
}

/// What the function for a node's kind works with: the node, where it is,
/// and the model being built.
struct Cx<'a, 'm> {
    node: &'a AstNode<'a>,
    /// The node's source range (valid in the text).
    r: Range,
    src: &'m Src<'m>,
    m: &'m mut Model,
    /// Ranges where `#word` is not a tag.
    no_tags: &'m mut Vec<Range>,
    /// The nearest enclosing element (ED-03).
    parent: Option<usize>,
    /// ED-12: the node is inside a table cell. A table's cells show as raw
    /// text, so inline Markdown inside one makes no elements, styles or
    /// decos (revealed, the table is plain monospace). Links and tags in
    /// cells still feed the index.
    cell: bool,
}

impl Cx<'_, '_> {
    /// Add an element, unless its range or a marker doesn't fit the text
    /// (comrak and GTK can disagree about lines; such elements stay plain
    /// text).
    fn element(&mut self, kind: ElementKind, range: Range, markers: Vec<Range>) -> Option<usize> {
        if !self.src.valid(range) || !markers.iter().all(|r| self.src.valid(*r)) {
            return None;
        }
        self.m.elements.push(Element {
            kind,
            range,
            markers,
            never_reveal: false,
            parent: self.parent,
        });
        Some(self.m.elements.len() - 1)
    }

    fn style(&mut self, style: Style, r: Range) {
        self.m.styles.push((style, r));
    }

    /// Marks the line after a boxed block, which carries the block's bottom
    /// space (§6.1 G11).
    fn block_after(&mut self, last: i32) {
        if last + 1 < self.src.line_count() {
            self.style(Style::BlockAfter, self.src.text_range(last + 1));
        }
    }

    /// §6.1 G11: a heading's bottom space goes above the line after it.
    fn heading_after(&mut self, level: u8, last: i32) {
        if last + 1 < self.src.line_count() {
            self.style(Style::HeadingAfter(level), self.src.text_range(last + 1));
        }
    }
}

/// Hands `node` to the function for its kind.
fn visit<'a>(
    node: &'a AstNode<'a>,
    src: &Src,
    m: &mut Model,
    no_tags: &mut Vec<Range>,
    parent: Option<usize>,
) {
    let ast = node.data.borrow();
    let r = src.range(ast.sourcepos);
    if !src.valid(r) {
        return;
    }
    let cell = node
        .ancestors()
        .skip(1)
        .any(|a| matches!(a.data.borrow().value, NodeValue::TableCell));
    let cx = &mut Cx {
        node,
        r,
        src,
        m,
        no_tags,
        parent,
        cell,
    };
    match &ast.value {
        NodeValue::Heading(h) if !h.setext => blocks::heading(cx, h),
        NodeValue::Heading(h) => blocks::setext_heading(cx, h),
        NodeValue::Strong => inline::delimited_span(cx, Style::Strong, 2),
        NodeValue::Emph => inline::delimited_span(cx, Style::Emph, 1),
        NodeValue::Highlight => inline::delimited_span(cx, Style::Highlight, 2),
        NodeValue::Strikethrough => inline::strikethrough(cx),
        // LINK-04: no tags inside HTML, as there are no links there.
        NodeValue::HtmlBlock(_) | NodeValue::HtmlInline(_) => cx.no_tags.push(r),
        NodeValue::Code(c) => inline::code_span(cx, c),
        NodeValue::Link(link) => links::link(cx, link),
        NodeValue::WikiLink(w) => links::wikilink(cx, w),
        NodeValue::Image(link) => links::image(cx, link),
        NodeValue::BlockQuote => blocks::quote(cx),
        NodeValue::CodeBlock(cb) => blocks::code_block(cx, cb),
        NodeValue::Item(list) => lists::item(cx, list),
        NodeValue::TaskItem(_) => lists::task_item(cx),
        NodeValue::Paragraph => lists::paragraph(cx),
        NodeValue::ThematicBreak => blocks::rule(cx),
        NodeValue::Table(_) => tables::table(cx),
        _ => {}
    }
}

/// `r`'s first `n` bytes and last `n` bytes: a span's delimiters.
fn delimited(r: Range, n: i32) -> Vec<Range> {
    vec![
        Range::new(r.start, Pos::new(r.start.line, r.start.col + n)),
        Range::new(Pos::new(r.end.line, r.end.col - n), r.end),
    ]
}

/// Line `l` from byte `col` on, with `col` clamped to the line and moved
/// back to a character boundary (a container's column only holds exactly on
/// the line its node starts on).
fn tail<'a>(src: &Src<'a>, l: i32, col: i32) -> (usize, &'a str) {
    let line = src.line(l);
    let mut from = (col.max(0) as usize).min(line.len());
    while !line.is_char_boundary(from) {
        from -= 1;
    }
    (from, &line[from..])
}

fn tags(src: &Src, m: &mut Model, no_tags: &[Range]) {
    let tables: Vec<(i32, i32)> = m
        .widgets
        .iter()
        .filter_map(|w| match w {
            Widget::Table {
                first_line,
                last_line,
                ..
            } => Some((*first_line, *last_line)),
            _ => None,
        })
        .collect();
    let mut in_table = vec![false; src.line_count() as usize];
    for (a, b) in tables {
        for l in a..=b {
            if let Some(v) = in_table.get_mut(l as usize) {
                *v = true;
            }
        }
    }
    for l in 0..src.line_count() as usize {
        // Tags in table cells feed the index, but the grid shows raw cell
        // text, so they get no style or pill (LINK-04).
        let in_table = in_table[l];
        let line = src.line(l as i32);
        for c in TAG_RE.captures_iter(line) {
            let g = c.get(1).unwrap();
            let name = &g.as_str()[1..];
            if name.chars().all(|ch| ch.is_ascii_digit()) {
                continue; // Obsidian: purely numeric tags aren't tags
            }
            let r = Range::new(
                Pos::new(l as i32, g.start() as i32),
                Pos::new(l as i32, g.end() as i32),
            );
            if no_tags.iter().any(|n| r.start < n.end && n.start < r.end) {
                continue;
            }
            if !in_table {
                m.styles.push((Style::Tag, r));
                m.decos.push(Deco::Pill {
                    kind: PillKind::Tag,
                    range: r,
                });
            }
            m.tags.push(TagRef {
                range: r,
                name: name.to_string(),
            });
        }
    }
}
