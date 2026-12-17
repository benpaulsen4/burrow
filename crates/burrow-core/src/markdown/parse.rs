//! Markdown text → [`Model`]. Pure: no GTK, no I/O.

use super::model::*;
use super::pos::{Pos, Range, Src, columns};
use crate::callout::CALLOUT_HEADER;
use crate::edit::prefix;
use crate::table;
use comrak::nodes::{AstNode, ListType, NodeValue};
use comrak::{Arena, Options, parse_document};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

static QUOTE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[ \t]*>[ \t]?").unwrap());
static TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[\s(])(#[\p{L}\p{N}_][\p{L}\p{N}_/-]*)").unwrap());
static SIZE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\|(\d+)(?:x(\d+))?$").unwrap());
static CLOSING_HASHES_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[ \t]+#+[ \t]*$").unwrap());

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

/// Marks the line after a boxed block, which carries the block's bottom space (§6.1 G11).
fn block_after(src: &Src, m: &mut Model, last: i32) {
    if last + 1 < src.line_count() {
        m.styles.push((Style::BlockAfter, src.text_range(last + 1)));
    }
}

/// §6.1 G11: a heading's bottom space goes above the line after it.
fn heading_after(src: &Src, m: &mut Model, level: u8, last: i32) {
    if last + 1 < src.line_count() {
        m.styles
            .push((Style::HeadingAfter(level), src.text_range(last + 1)));
    }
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

/// Add an element, unless its range or a marker doesn't fit the text (comrak
/// and GTK can disagree about lines; such elements stay plain text).
fn element(
    src: &Src,
    m: &mut Model,
    parent: Option<usize>,
    kind: ElementKind,
    range: Range,
    markers: Vec<Range>,
) -> Option<usize> {
    if !src.valid(range) || !markers.iter().all(|r| src.valid(*r)) {
        return None;
    }
    m.elements.push(Element {
        kind,
        range,
        markers,
        never_reveal: false,
        parent,
    });
    Some(m.elements.len() - 1)
}

fn delimited(r: Range, n: i32) -> Vec<Range> {
    vec![
        Range::new(r.start, Pos::new(r.start.line, r.start.col + n)),
        Range::new(Pos::new(r.end.line, r.end.col - n), r.end),
    ]
}

fn is_image_name(name: &str) -> bool {
    crate::vault::is_image_path(std::path::Path::new(name))
}

fn size_hint(s: &str) -> Option<SizeHint> {
    let c = SIZE_RE.captures(s)?;
    Some(SizeHint {
        width: c[1].parse().ok()?,
        height: c.get(2).and_then(|h| h.as_str().parse().ok()),
    })
}

/// An image's alt text (ED-23): `s` without Obsidian's `|300` size hint;
/// none when nothing but a size (or nothing) is left.
fn image_alt(s: &str) -> Option<String> {
    let s = SIZE_RE.find(s).map_or(s, |m| &s[..m.start()]);
    let t = s.trim();
    // An embed's alias that is only a size ("300x200") is a size, not text.
    (!t.is_empty() && size_hint(&format!("|{t}")).is_none()).then(|| t.to_string())
}

fn list_depth<'a>(node: &'a AstNode<'a>) -> u8 {
    node.ancestors()
        .skip(1)
        .filter(|a| matches!(a.data.borrow().value, NodeValue::List(_)))
        .count()
        .saturating_sub(1) as u8
}

/// True when the image's source line holds nothing but this image (ED-11),
/// whatever else the paragraph contains on other lines.
fn standalone_image<'a>(node: &'a AstNode<'a>, src: &Src, r: Range) -> bool {
    let Some(p) = node.parent() else {
        return false;
    };
    if !matches!(p.data.borrow().value, NodeValue::Paragraph) || r.start.line != r.end.line {
        return false;
    }
    let l = r.start.line;
    p.children().filter(|s| !std::ptr::eq(*s, node)).all(|s| {
        let d = s.data.borrow();
        match &d.value {
            NodeValue::SoftBreak | NodeValue::LineBreak => true,
            NodeValue::Text(t) if t.trim().is_empty() => true,
            _ => {
                let sr = src.range(d.sourcepos);
                !(sr.start.line <= l && l <= sr.end.line)
            }
        }
    })
}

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
    // ED-12: a table's cells show as raw text, so inline Markdown inside one
    // makes no elements, styles or decos (revealed, the table is plain
    // monospace). Links and tags in cells still feed the index.
    let cell = node
        .ancestors()
        .skip(1)
        .any(|a| matches!(a.data.borrow().value, NodeValue::TableCell));
    match &ast.value {
        NodeValue::Heading(h) if !h.setext => {
            let l = r.start.line;
            let line = src.line(l);
            // Inside a quote or list, the heading starts after the
            // container's prefix (`> # H`), not at column 0.
            let (from, rest) = tail(src, l, r.start.col);
            let lead = from + rest.len() - rest.trim_start().len();
            let hashes = line[lead..].bytes().take_while(|&b| b == b'#').count();
            let spaces = line[lead + hashes..]
                .bytes()
                .take_while(|&b| b == b' ' || b == b'\t')
                .count();
            let whole = Range::new(Pos::new(l, from as i32), Pos::new(l, src.len(l)));
            let mut markers = vec![Range::new(
                Pos::new(l, from as i32),
                Pos::new(l, (lead + hashes + spaces) as i32),
            )];
            if let Some(c) = CLOSING_HASHES_RE.find(line)
                && c.start() > lead + hashes
            {
                markers.push(Range::new(
                    Pos::new(l, c.start() as i32),
                    Pos::new(l, line.len() as i32),
                ));
            }
            m.styles.push((Style::Heading(h.level), whole));
            heading_after(src, m, h.level, l);
            let _ = element(src, m, parent, ElementKind::Heading, whole, markers);
        }
        NodeValue::Heading(h) => {
            // Setext: text lines, then an `===` or `---` underline. Hide the
            // underline *and the line break before it*, so the two lines
            // render as one (§6.1 G7: the underline's own newline stays).
            let (first, last) = (r.start.line, r.end.line);
            if last <= first {
                return;
            }
            // A lone `-` under a list item's text is an
            // empty nested item, not an underline.
            if h.level == 2
                && let Some(col) = item_content_col(node, src)
                && lone_marker(src, last, col).is_some()
            {
                empty_items(node, src, m, parent, first + 1, last, col);
                return;
            }
            let text_end = Pos::new(last - 1, src.len(last - 1));
            let start = Pos::new(first, tail(src, first, r.start.col).0 as i32);
            m.styles
                .push((Style::Heading(h.level), Range::new(start, text_end)));
            heading_after(src, m, h.level, last);
            let whole = Range::new(start, Pos::new(last, src.len(last)));
            let underline = Range::new(text_end, whole.end);
            let _ = element(src, m, parent, ElementKind::Heading, whole, vec![underline]);
        }
        NodeValue::Strong | NodeValue::Emph | NodeValue::Strikethrough | NodeValue::Highlight => {
            if cell {
                return;
            }
            let (style, n) = match &ast.value {
                NodeValue::Strong => (Style::Strong, 2),
                NodeValue::Emph => (Style::Emph, 1),
                NodeValue::Highlight => (Style::Highlight, 2),
                _ => {
                    let tildes = src.line(r.start.line)[r.start.col as usize..]
                        .bytes()
                        .take_while(|&b| b == b'~')
                        .count() as i32;
                    (Style::Strike, tildes)
                }
            };
            m.styles.push((style, r));
            if style == Style::Highlight {
                // One pill per line: the view draws a rounded rect for each
                // display line of it (ED-07).
                for line in r.start.line..=r.end.line {
                    let text = src.line(line);
                    let start = if line == r.start.line {
                        r.start.col
                    } else {
                        // Skip indentation and quote markers.
                        text.bytes()
                            .take_while(|b| matches!(b, b' ' | b'\t' | b'>'))
                            .count() as i32
                    };
                    let end = if line == r.end.line {
                        r.end.col
                    } else {
                        src.len(line)
                    };
                    if start < end {
                        m.decos.push(Deco::Pill {
                            kind: PillKind::Highlight,
                            range: Range::new(Pos::new(line, start), Pos::new(line, end)),
                        });
                    }
                }
            }
            let _ = element(src, m, parent, ElementKind::Inline, r, delimited(r, n));
        }
        // LINK-04: no tags inside HTML, as there are no links there.
        NodeValue::HtmlBlock(_) | NodeValue::HtmlInline(_) => no_tags.push(r),
        NodeValue::Code(_) if cell => no_tags.push(r),
        NodeValue::Code(c) => {
            m.styles.push((Style::InlineCode, r));
            m.decos.push(Deco::Pill {
                kind: PillKind::Code,
                range: r,
            });
            let _ = element(
                src,
                m,
                parent,
                ElementKind::Inline,
                r,
                delimited(r, c.num_backticks as i32),
            );
            no_tags.push(r);
        }
        NodeValue::Link(link) => {
            let first = src
                .line(r.start.line)
                .as_bytes()
                .get(r.start.col as usize)
                .copied();
            if !cell {
                m.styles.push((Style::Link, r));
            }
            if first == Some(b'[') {
                let text_end = node
                    .last_child()
                    .map(|c| src.end(c.data.borrow().sourcepos.end))
                    .unwrap_or(Pos::new(r.start.line, r.start.col + 1));
                let markers = vec![
                    Range::new(r.start, Pos::new(r.start.line, r.start.col + 1)),
                    Range::new(text_end, r.end),
                ];
                if !cell {
                    let _ = element(src, m, parent, ElementKind::Link, r, markers);
                }
                m.links.push(LinkRef {
                    kind: LinkKind::Markdown,
                    range: r,
                    target: link.url.clone(),
                    heading: None,
                    alias: None,
                });
            } else {
                m.links.push(LinkRef {
                    kind: LinkKind::Auto,
                    range: r,
                    target: link.url.clone(),
                    heading: None,
                    alias: None,
                });
            }
            no_tags.push(r);
        }
        NodeValue::WikiLink(w) => {
            let raw = src.slice(r);
            // Obsidian wikilinks never span lines; comrak's positions for
            // those are unreliable, so leave them as plain text.
            if r.start.line != r.end.line
                || !(raw.starts_with("[[") || raw.starts_with("![["))
                || !raw.ends_with("]]")
            {
                return;
            }
            no_tags.push(r);
            // A cell's embeds come from the table's own scan.
            if raw.starts_with("![[") && !cell {
                m.embeds.push(r);
            }
            let (target_part, alias) = match w.url.split_once('|') {
                Some((t, a)) => (t.to_string(), Some(a.to_string())),
                None => {
                    let alias = raw
                        .split_once('|')
                        .map(|(_, a)| a.trim_end_matches("]]").to_string());
                    (w.url.clone(), alias)
                }
            };
            let (target, heading) = match target_part.split_once('#') {
                Some((t, h)) => (t.to_string(), Some(h.to_string())),
                None => (target_part, None),
            };
            if heading.as_deref().is_some_and(|h| h.starts_with('^')) {
                // Block references are v2: left as plain text (spec §2).
                return;
            }
            if w.embed && cell {
                return;
            }
            if w.embed {
                if is_image_name(&target) {
                    let size = alias.as_deref().and_then(|a| size_hint(&format!("|{a}")));
                    let standalone = standalone_image(node, src, r);
                    if standalone
                        && let Some(el) = element(src, m, parent, ElementKind::Image, r, vec![r])
                    {
                        m.widgets.push(Widget::Image {
                            element: el,
                            line: r.start.line,
                            source: ImageSource::Embed(target),
                            size,
                            alt: alias.as_deref().and_then(image_alt),
                        });
                    } else if !standalone {
                        // ED-07: inline images show their source, styled as a link.
                        m.styles.push((Style::Link, r));
                    }
                }
                // Note and PDF embeds are v2: left as plain text.
                return;
            }
            if !cell {
                m.styles.push((Style::WikiLink, r));
            }
            let open_end = match raw.find('|') {
                Some(i) => r.start.col + i as i32 + 1,
                None => r.start.col + 2,
            };
            let markers = vec![
                Range::new(r.start, Pos::new(r.start.line, open_end)),
                Range::new(Pos::new(r.end.line, r.end.col - 2), r.end),
            ];
            if !cell {
                let _ = element(src, m, parent, ElementKind::WikiLink, r, markers);
            }
            m.links.push(LinkRef {
                kind: LinkKind::Wiki,
                range: r,
                target,
                heading,
                alias,
            });
        }
        NodeValue::Image(link) => {
            no_tags.push(r);
            if cell {
                return;
            }
            if standalone_image(node, src, r) {
                let raw = src.slice(r);
                let alt = raw
                    .strip_prefix("![")
                    .and_then(|s| s.split_once("]("))
                    .map(|(a, _)| a)
                    .unwrap_or("");
                let Some(el) = element(src, m, parent, ElementKind::Image, r, vec![r]) else {
                    return;
                };
                let url = link.url.clone();
                let lower = url.to_ascii_lowercase();
                let source = if lower.starts_with("http://") || lower.starts_with("https://") {
                    ImageSource::Remote(url)
                } else {
                    ImageSource::Path(url)
                };
                m.widgets.push(Widget::Image {
                    element: el,
                    line: r.start.line,
                    source,
                    size: size_hint(alt),
                    alt: image_alt(alt),
                });
            } else {
                // ED-07: inline images show their source, styled as a link.
                m.styles.push((Style::Link, r));
            }
        }
        NodeValue::BlockQuote => {
            let (first, last) = (r.start.line, r.end.line);
            let mut markers = Vec::new();
            let mut callout = None;
            for l in first..=last {
                // Each `>` sits at the quote's own column: after an outer
                // `> ` for a nested quote, or after a list item's indent.
                let (from, rest) = tail(src, l, r.start.col);
                let at = |n: usize| Pos::new(l, (from + n) as i32);
                if l == first
                    && let Some(c) = CALLOUT_HEADER.captures(rest)
                {
                    let kind = CalloutKind::from_type(&c[2]);
                    callout = Some(kind);
                    let end = c.get(0).unwrap().end();
                    markers.push(Range::new(at(0), at(end)));
                    m.styles.push((
                        Style::CalloutTitle(kind),
                        Range::new(at(end), Pos::new(l, src.len(l))),
                    ));
                    continue;
                }
                if let Some(q) = QUOTE_RE.find(rest) {
                    markers.push(Range::new(at(0), at(q.end())));
                }
            }
            let whole = Range::new(Pos::new(first, 0), Pos::new(last, src.len(last)));
            let (style, block, kind) = match callout {
                Some(k) => (
                    Style::Callout(k),
                    BlockKind::Callout(k),
                    ElementKind::Callout,
                ),
                None => (Style::Quote, BlockKind::Quote, ElementKind::Quote),
            };
            m.styles.push((style, whole));
            m.styles.push((Style::BlockFirst, src.text_range(first)));
            block_after(src, m, last);
            m.decos.push(Deco::Block {
                kind: block,
                first,
                last,
            });
            let _ = element(src, m, parent, kind, whole, markers);
        }
        NodeValue::CodeBlock(cb) => {
            let (first, mut last) = (r.start.line, r.end.line);
            // An unclosed fence runs to the end of the note, and a note
            // ending in a line break has an empty last line after it. That
            // line is where the next code line is typed, so it's the
            // block's: the cursor there reveals the block, and the box and
            // the code's inset reach it. Not in a container (a quote or
            // list), which that line isn't part of.
            let end = src.line_count() - 1;
            if cb.fenced
                && !cb.closed
                && last + 1 == end
                && src.line(end).is_empty()
                && node
                    .parent()
                    .is_some_and(|p| matches!(p.data.borrow().value, NodeValue::Document))
            {
                last = end;
            }
            let whole = Range::new(Pos::new(first, 0), Pos::new(last, src.len(last)));
            no_tags.push(whole);
            if !cb.fenced {
                m.styles.push((Style::CodeBlock, whole));
                m.decos.push(Deco::Block {
                    kind: BlockKind::Code,
                    first,
                    last,
                });
                return;
            }
            // comrak knows whether a closing fence (of the right character
            // and at least the opening length) ended the block.
            let closed = cb.closed && last > first;
            let mut markers = vec![src.whole_line(first)];
            if closed {
                markers.push(src.whole_line(last));
            }
            // Not on a fence that shares its line with a list marker
            // (`- ```js`): the inset would move the bullet too.
            for f in &markers {
                let line = src.line(f.start.line);
                let col = crate::code_keys::fence_col(line).min(line.len());
                if line[..col]
                    .bytes()
                    .all(|b| matches!(b, b' ' | b'\t' | b'>'))
                {
                    m.styles.push((Style::CodeFence, *f));
                }
            }
            let inner_first = first + 1;
            let inner_last = if closed { last - 1 } else { last };
            let empty = inner_last < inner_first;
            if empty {
                // ED-08: no code lines, so the opening fence stays as one
                // code line (the editor draws it transparent): an empty box,
                // not a thin bar.
                m.styles.push((Style::CodeBlock, src.text_range(first)));
            } else {
                // Through the last code line's line break, when it has one:
                // an empty last code line's only character is that break,
                // and Enter at the end of the last line makes one.
                let end = if closed {
                    Pos::new(last, 0)
                } else {
                    Pos::new(inner_last, src.len(inner_last))
                };
                m.styles
                    .push((Style::CodeBlock, Range::new(Pos::new(inner_first, 0), end)));
            }
            // The box's top padding is above the opening fence, hidden or
            // not, so a revealed fence sits as far from the top as the
            // closing one does from the bottom (ED-08).
            m.styles.push((Style::BlockFirst, src.text_range(first)));
            block_after(src, m, last);
            m.decos.push(Deco::Block {
                kind: BlockKind::Code,
                first,
                last,
            });
            let lang = cb.info.split_whitespace().next().unwrap_or("");
            if !lang.is_empty() {
                m.decos.push(Deco::CodeLang {
                    line: if empty { first } else { inner_first },
                    fence: first,
                    lang: lang.to_string(),
                });
            }
            let kind = if empty {
                ElementKind::EmptyCodeBlock
            } else {
                ElementKind::CodeBlock
            };
            let _ = element(src, m, parent, kind, whole, markers);
        }
        NodeValue::Item(list) => {
            let l = r.start.line;
            // comrak's item position already starts at the marker, so
            // `marker_offset` (the indentation) must not be added again.
            let marker_start = r.start.col;
            let marker_end = marker_start + marker_width(src, l, marker_start);
            let marker = Range::new(Pos::new(l, marker_start), Pos::new(l, marker_end));
            match list.list_type {
                ListType::Bullet => {
                    let bullet = Range::new(marker.start, Pos::new(l, marker.start.col + 1));
                    m.styles.push((Style::ListMarker, bullet));
                    m.decos.push(Deco::Bullet {
                        at: marker.start,
                        depth: list_depth(node),
                    });
                    let _ = element(src, m, parent, ElementKind::ListItem, bullet, vec![bullet]);
                }
                ListType::Ordered => {
                    m.styles.push((Style::ListMarker, marker));
                }
            }
        }
        NodeValue::TaskItem(_) => {
            let l = r.start.line;
            let line = src.line(l);
            let from = r.start.col as usize;
            let rest = &line[from.min(line.len())..];
            if let Some(item) = prefix(rest).item
                && let Some(task) = item.task
                && let Some(end) = item.task_marker_end(rest)
            {
                let marker = Range::new(Pos::new(l, from as i32), Pos::new(l, (from + end) as i32));
                // The symbol sits inside the box: `[`, then ` `, `x` or `X`.
                let sym = Pos::new(l, (from + task + 1) as i32);
                let checked = rest.as_bytes()[task + 1] != b' ';
                let Some(el) = element(src, m, parent, ElementKind::Task, marker, vec![marker])
                else {
                    return;
                };
                if checked {
                    m.styles.push((
                        Style::TaskDone,
                        Range::new(marker.end, Pos::new(l, src.len(l))),
                    ));
                }
                m.widgets.push(Widget::Task {
                    element: el,
                    line: l,
                    text_start: marker.end,
                    symbol: sym,
                    checked,
                });
            }
        }
        NodeValue::Paragraph => {
            // A lone marker line that CommonMark folds into
            // a list item's text (an empty item can't interrupt a paragraph)
            // is an empty nested item.
            if let Some(col) = item_content_col(node, src) {
                empty_items(node, src, m, parent, r.start.line + 1, r.end.line, col);
            }
        }
        NodeValue::ThematicBreak => {
            let l = r.start.line;
            m.decos.push(Deco::Rule { line: l });
            let _ = element(
                src,
                m,
                parent,
                ElementKind::Rule,
                src.text_range(l),
                vec![src.text_range(l)],
            );
        }
        NodeValue::Table(_) => {
            let (first, last) = (r.start.line, r.end.line);
            let rows = (first..=last)
                .filter(|&l| l != first + 1) // the delimiter row
                // Skip a container's prefix, such as a callout's `> `.
                .map(|l| tail(src, l, r.start.col).1)
                .map(grid_row)
                .collect();
            // The grid shows raw cell text, and comrak doesn't find an embed
            // whose size is written `\|` in a cell, so scan the rows' text.
            for l in (first..=last).filter(|&l| l != first + 1) {
                let (col, text) = tail(src, l, r.start.col);
                for (a, b) in embed_spans(text) {
                    let at = col as i32;
                    m.embeds.push(Range::new(
                        Pos::new(l, at + a as i32),
                        Pos::new(l, at + b as i32),
                    ));
                }
            }
            let whole = Range::new(Pos::new(first, 0), Pos::new(last, src.len(last)));
            // Every line vanishes except the last newline, which carries the
            // grid's space (spec §6.1 G7).
            let mut markers: Vec<Range> = (first..last).map(|l| src.whole_line(l)).collect();
            markers.push(src.text_range(last));
            let Some(el) = element(src, m, parent, ElementKind::Table, whole, markers) else {
                return;
            };
            m.widgets.push(Widget::Table {
                element: el,
                first_line: first,
                last_line: last,
                start_col: tail(src, first, r.start.col).0 as i32,
                rows,
            });
            // No whole-table tag exclusion: code spans and links in cells
            // push their own exclusion ranges.
        }
        _ => {}
    }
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

/// For a block directly inside a list item: the item's content column (the
/// column after its marker and the spaces after that, tabs expanded), on
/// the item's line.
fn item_content_col<'a>(node: &'a AstNode<'a>, src: &Src) -> Option<i32> {
    let item = node.parent()?;
    let d = item.data.borrow();
    if !matches!(d.value, NodeValue::Item(_) | NodeValue::TaskItem(_)) {
        return None;
    }
    let r = src.range(d.sourcepos);
    let end = (r.start.col + marker_width(src, r.start.line, r.start.col)) as usize;
    let line = src.line(r.start.line);
    Some(columns(&line[..end.min(line.len())]) as i32)
}

/// Line `l` holds only a list marker (`-`, `*`, `+`, or one to nine digits
/// and `.` or `)`; then nothing but spaces), at display column `min_col` or
/// later (tabs expanded), after nothing but spaces, tabs and quote markers.
/// Returns the marker's byte column and whether it is a bullet.
fn lone_marker(src: &Src, l: i32, min_col: i32) -> Option<(i32, bool)> {
    let line = src.line(l);
    let lead = line
        .bytes()
        .take_while(|b| matches!(b, b' ' | b'\t' | b'>'))
        .count();
    let rest = &line[lead..];
    if (columns(&line[..lead]) as i32) < min_col {
        return None;
    }
    // A marker and nothing after it but blanks.
    let item = prefix(rest).item.filter(|i| i.after_marker == rest.len())?;
    Some((lead as i32, item.is_bullet()))
}

/// Ben's ruling of 2026-11-29 (spec §20): lines `first..=last` that are a
/// lone list marker indented to the enclosing item's content column `col`
/// show as empty nested list items (marker style, bullet, element), where
/// CommonMark reads a setext underline or paragraph text. Display only:
/// the text is unchanged.
fn empty_items<'a>(
    node: &'a AstNode<'a>,
    src: &Src,
    m: &mut Model,
    parent: Option<usize>,
    first: i32,
    last: i32,
    col: i32,
) {
    for l in first..=last {
        let Some((at, bullet)) = lone_marker(src, l, col) else {
            continue;
        };
        if bullet {
            let mark = Range::new(Pos::new(l, at), Pos::new(l, at + 1));
            m.styles.push((Style::ListMarker, mark));
            m.decos.push(Deco::Bullet {
                at: mark.start,
                depth: list_depth(node).saturating_add(1),
            });
            let _ = element(src, m, parent, ElementKind::ListItem, mark, vec![mark]);
        } else {
            let end = at + marker_width(src, l, at);
            m.styles.push((
                Style::ListMarker,
                Range::new(Pos::new(l, at), Pos::new(l, end)),
            ));
        }
    }
}

/// Width of a list marker plus the blanks after it, starting at `col`.
fn marker_width(src: &Src, line: i32, col: i32) -> i32 {
    let rest = &src.line(line)[(col as usize).min(src.len(line) as usize)..];
    prefix(rest).item.map_or(0, |i| i.after_marker as i32)
}

/// The `![[…]]` embeds in `line`, as byte ranges. An unclosed `![[` is not
/// an embed.
fn embed_spans(line: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = line[from..].find("![[") {
        let start = from + i;
        let Some(j) = line[start + 3..].find("]]") else {
            break;
        };
        let end = start + 3 + j + 2;
        out.push((start, end));
        from = end;
    }
    out
}

/// A table row's cells as the grid shows them: the ones editing finds
/// ([`table::cells_from`]), so the grid and the editing helpers agree.
fn grid_row(line: &str) -> Vec<String> {
    // Not `table::row_start`: that also skips quote markers, but the
    // container's prefix is already gone (`tail`), so only the blanks left
    // after it are skipped, and a `>` here would be a cell's text.
    let start = line.len() - line.trim_start_matches([' ', '\t']).len();
    table::cells_from(line, start)
        .into_iter()
        .map(|c| line[c.text].to_string())
        .collect()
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
