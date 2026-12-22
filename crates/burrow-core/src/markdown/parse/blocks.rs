//! Block structure: headings, quotes and callouts, code blocks, rules.

use super::lists::{empty_items, item_content_col, lone_marker};
use super::{Cx, tail};
use crate::callout::CALLOUT_HEADER;
use crate::markdown::model::*;
use crate::markdown::pos::{Pos, Range};
use comrak::nodes::{NodeCodeBlock, NodeHeading, NodeValue};
use regex::Regex;
use std::sync::LazyLock;

static QUOTE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[ \t]*>[ \t]?").unwrap());
static CLOSING_HASHES_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[ \t]+#+[ \t]*$").unwrap());

/// An ATX heading: `#`s, then the text, then optional closing `#`s.
pub(super) fn heading(cx: &mut Cx, h: &NodeHeading) {
    let (src, r) = (cx.src, cx.r);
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
    cx.style(Style::Heading(h.level), whole);
    cx.heading_after(h.level, l);
    let _ = cx.element(ElementKind::Heading, whole, markers);
}

/// Setext: text lines, then an `===` or `---` underline. Hide the underline
/// *and the line break before it*, so the two lines render as one (§6.1 G7:
/// the underline's own newline stays).
pub(super) fn setext_heading(cx: &mut Cx, h: &NodeHeading) {
    let (src, r) = (cx.src, cx.r);
    let (first, last) = (r.start.line, r.end.line);
    if last <= first {
        return;
    }
    // A lone `-` under a list item's text is an
    // empty nested item, not an underline.
    if h.level == 2
        && let Some(col) = item_content_col(cx.node, src)
        && lone_marker(src, last, col).is_some()
    {
        empty_items(cx, first + 1, last, col);
        return;
    }
    let text_end = Pos::new(last - 1, src.len(last - 1));
    let start = Pos::new(first, tail(src, first, r.start.col).0 as i32);
    cx.style(Style::Heading(h.level), Range::new(start, text_end));
    cx.heading_after(h.level, last);
    let whole = Range::new(start, Pos::new(last, src.len(last)));
    let underline = Range::new(text_end, whole.end);
    let _ = cx.element(ElementKind::Heading, whole, vec![underline]);
}

/// A block quote, or a callout when its first line is a callout header.
pub(super) fn quote(cx: &mut Cx) {
    let (src, r) = (cx.src, cx.r);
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
            cx.style(
                Style::CalloutTitle(kind),
                Range::new(at(end), Pos::new(l, src.len(l))),
            );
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
    cx.style(style, whole);
    cx.style(Style::BlockFirst, src.text_range(first));
    cx.block_after(last);
    cx.m.decos.push(Deco::Block {
        kind: block,
        first,
        last,
    });
    let _ = cx.element(kind, whole, markers);
}

/// A fenced or indented code block.
pub(super) fn code_block(cx: &mut Cx, cb: &NodeCodeBlock) {
    let (src, r) = (cx.src, cx.r);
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
        && cx
            .node
            .parent()
            .is_some_and(|p| matches!(p.data.borrow().value, NodeValue::Document))
    {
        last = end;
    }
    let whole = Range::new(Pos::new(first, 0), Pos::new(last, src.len(last)));
    cx.no_tags.push(whole);
    if !cb.fenced {
        cx.style(Style::CodeBlock, whole);
        cx.m.decos.push(Deco::Block {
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
            cx.style(Style::CodeFence, *f);
        }
    }
    let inner_first = first + 1;
    let inner_last = if closed { last - 1 } else { last };
    let empty = inner_last < inner_first;
    if empty {
        // ED-08: no code lines, so the opening fence stays as one
        // code line (the editor draws it transparent): an empty box,
        // not a thin bar.
        cx.style(Style::CodeBlock, src.text_range(first));
    } else {
        // Through the last code line's line break, when it has one:
        // an empty last code line's only character is that break,
        // and Enter at the end of the last line makes one.
        let end = if closed {
            Pos::new(last, 0)
        } else {
            Pos::new(inner_last, src.len(inner_last))
        };
        cx.style(Style::CodeBlock, Range::new(Pos::new(inner_first, 0), end));
    }
    // The box's top padding is above the opening fence, hidden or
    // not, so a revealed fence sits as far from the top as the
    // closing one does from the bottom (ED-08).
    cx.style(Style::BlockFirst, src.text_range(first));
    cx.block_after(last);
    cx.m.decos.push(Deco::Block {
        kind: BlockKind::Code,
        first,
        last,
    });
    let lang = cb.info.split_whitespace().next().unwrap_or("");
    if !lang.is_empty() {
        cx.m.decos.push(Deco::CodeLang {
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
    let _ = cx.element(kind, whole, markers);
}

/// A thematic break: drawn as a rule over its line.
pub(super) fn rule(cx: &mut Cx) {
    let l = cx.r.start.line;
    let line = cx.src.text_range(l);
    cx.m.decos.push(Deco::Rule { line: l });
    let _ = cx.element(ElementKind::Rule, line, vec![line]);
}
