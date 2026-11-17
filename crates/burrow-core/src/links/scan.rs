//! The vault's single source of truth for what counts as a link (spec §8).
//!
//! [`scan`] reads a note's text and reports every link as byte spans:
//! wikilinks and embeds (block references and note embeds included),
//! Markdown links and images, and reference definitions (`[label]: dest`).
//! [`excluded`] says where links don't count: code, HTML comments and blocks,
//! and front matter, except inside quoted YAML strings (Ben, 2026-11-15:
//! `related: "[[Note]]"` is a link).
//!
//! Choices the spec leaves open:
//! - **Own scan.** The parsed model leaves out block references, embeds and
//!   images as links, so the text is scanned directly. The model only
//!   supplies where code is.
//! - **Excluded means the start is excluded.** A link is dropped when its
//!   opening (`[` or `!`) or its tail (`](…)`) starts inside an excluded
//!   range, not merely when it overlaps one: `` [`code`](a.md) `` is a link,
//!   `` `[` x](a.md) `` isn't. Brackets inside excluded ranges are skipped
//!   when matching a link's text.
//! - **Markdown link text** may wrap across lines but not across a blank
//!   line, and is at most 4096 bytes. The destination and title stay on one
//!   line. Escaped brackets and `\!` are not links.
//! - **HTML:** comments, and the block forms CommonMark ends with a closing
//!   tag (`script`, `pre`, `style`, `textarea`) or a blank line (the
//!   block-level tag names). Other raw HTML is ordinary text.
//! - **Front matter:** quoted strings (`"…"`, `'…'`, on one line, after a
//!   space, `[`, `{`, `,` or at the start of a line) are scanned; everything
//!   else, including comments and unquoted values, is not.

use crate::markdown::{ElementKind, Model, Src, Style};
use std::ops::Range;

/// What kind of link a [`LinkSpan`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    /// `[[…]]` or `![[…]]`.
    Wiki { embed: bool },
    /// `[text](dest)` or `![alt](dest)`. `angle` means `<dest>`.
    Markdown { image: bool, angle: bool },
    /// `[label]: dest "title"`. `angle` means `<dest>`.
    RefDef { angle: bool },
}

/// One link, as byte offsets into the scanned text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSpan {
    pub kind: SpanKind,
    /// The whole link: a wikilink with its `!`; a Markdown link from its
    /// `[` (or `![`) through its `)`; a definition from its `[` through the
    /// end of its destination.
    pub range: Range<usize>,
    /// What a rewrite replaces within: for a wikilink, the whole link; for
    /// Markdown links and definitions, from the `]` closing the text or
    /// label through the end (so a link inside another's text never
    /// overlaps it).
    pub tail: Range<usize>,
    /// Wiki: the target, trimmed, without `#heading` or `|alias`. Markdown
    /// and definitions: the destination's path, inside any `<…>`, without
    /// its `#fragment` or `?query`. May be empty (`[[#H]]`, `(#h)`).
    pub target: Range<usize>,
    /// Wiki: the text after `#` (up to any `|`; starts with `^` for a block
    /// reference). Markdown and definitions: the `#fragment` or `?query`,
    /// from its `#` or `?`.
    pub suffix: Option<Range<usize>>,
    /// Wiki: the text after `|` (the alias, or an embed's size hint).
    pub alias: Option<Range<usize>>,
    /// The 0-based line of `range.start`; lines break at `\n`, `\r\n`, `\r`
    /// and U+2029, as in the editor.
    pub line: usize,
}

/// Every link in `text`, in order of `range.start`, except those the sorted
/// `exclude` ranges (from [`excluded`]) rule out.
pub fn scan(text: &str, exclude: &[Range<usize>]) -> Vec<LinkSpan> {
    let ex = Excl::new(exclude.to_vec());
    let b = text.as_bytes();
    let mut out: Vec<LinkSpan> = Vec::new();
    let mut i = 0;
    while let Some(off) = text.get(i..).and_then(|t| t.find('[')) {
        i += off;
        if let Some(r) = ex.find(i) {
            i = r.end.max(i + 1);
            continue;
        }
        if escaped(b, i) {
            i += 1;
            continue;
        }
        if b.get(i + 1) == Some(&b'[')
            && let Some(close) = wiki_end(b, i + 2)
        {
            let embed = i > 0 && b[i - 1] == b'!' && !escaped(b, i - 1);
            out.push(wiki_span(
                text,
                if embed { i - 1 } else { i },
                i + 2,
                close,
                embed,
            ));
            i = close + 2;
            continue;
        }
        if let Some(l) = md_link(text, i, &ex) {
            out.push(l);
        }
        i += 1;
    }
    ref_defs(text, &mut out);
    out.retain(|s| ex.find(s.range.start).is_none() && ex.find(s.tail.start).is_none());
    out.sort_by_key(|s| (s.range.start, s.tail.start));
    let (mut at, mut line) = (0, 0);
    for s in &mut out {
        line += line_breaks(&text[at..s.range.start]);
        at = s.range.start;
        s.line = line;
    }
    out
}

/// Line breaks in `s`, which ends at a link's start, so never between a
/// `\r` and its `\n`.
fn line_breaks(s: &str) -> usize {
    let b = s.as_bytes();
    let mut n = 0;
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'\n' => n += 1,
            b'\r' if b.get(i + 1) != Some(&b'\n') => n += 1,
            0xE2 if s[i..].starts_with('\u{2029}') => n += 1,
            _ => {}
        }
    }
    n
}

/// Sorted, merged byte ranges where links don't count: code (inline, fenced,
/// indented, and inline code in table cells), HTML comments and blocks, and
/// front matter outside its quoted strings. `model` is `parse(text)`.
pub fn excluded(text: &str, model: &Model) -> Vec<Range<usize>> {
    let src = Src::new(text);
    let abs = |r: crate::markdown::Range| src.offset(r.start)..src.offset(r.end);
    let mut out: Vec<Range<usize>> = Vec::new();
    out.extend(
        model
            .styles
            .iter()
            .filter(|(s, _)| matches!(s, Style::InlineCode | Style::CodeBlock))
            .map(|(_, r)| abs(*r)),
    );
    out.extend(
        model
            .elements
            .iter()
            .filter(|e| e.kind.is_code_block())
            .map(|e| abs(e.range)),
    );
    // The parser gives table cells no inline code spans.
    for e in model
        .elements
        .iter()
        .filter(|e| e.kind == ElementKind::Table)
    {
        let r = abs(e.range);
        let mut at = r.start;
        for line in text[r.clone()].split_inclusive(['\n', '\r']) {
            backtick_spans(line, at, &mut out);
            at += line.len();
        }
    }
    if let Some(fm) = front_matter_range(text, model) {
        out.extend(front_matter_excluded(text, fm));
    }
    let ex = Excl::new(out.clone());
    html_ranges(text, &ex, &mut out);
    merge(out)
}

/// The front matter's byte range, if the note has any.
pub(crate) fn front_matter_range(text: &str, model: &Model) -> Option<Range<usize>> {
    let src = Src::new(text);
    model
        .front_matter
        .map(|r| src.offset(r.start)..src.offset(r.end))
}

/// Sorted ranges, overlapping or touching ones joined.
fn merge(mut v: Vec<Range<usize>>) -> Vec<Range<usize>> {
    v.retain(|r| r.start < r.end);
    v.sort_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(v.len());
    for r in v {
        match out.last_mut() {
            Some(l) if r.start <= l.end => l.end = l.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

/// Merged excluded ranges with a lookup.
struct Excl(Vec<Range<usize>>);

impl Excl {
    fn new(v: Vec<Range<usize>>) -> Self {
        Self(merge(v))
    }

    /// The range holding `pos`.
    fn find(&self, pos: usize) -> Option<&Range<usize>> {
        let i = self.0.partition_point(|r| r.start <= pos);
        self.0[..i].last().filter(|r| pos < r.end)
    }
}

/// An odd run of backslashes before `at`.
fn escaped(b: &[u8], at: usize) -> bool {
    b[..at].iter().rev().take_while(|&&c| c == b'\\').count() % 2 == 1
}

/// The index of the `]]` closing a wikilink whose inside starts at `from`:
/// on the same line, with no bracket inside.
fn wiki_end(b: &[u8], from: usize) -> Option<usize> {
    let rest = &b[from..];
    let end = rest
        .iter()
        .position(|&c| matches!(c, b']' | b'[' | b'\n' | b'\r'))?;
    (rest[end] == b']' && rest.get(end + 1) == Some(&b']')).then_some(from + end)
}

fn wiki_span(text: &str, start: usize, inner: usize, close: usize, embed: bool) -> LinkSpan {
    let body = &text[inner..close];
    let sep = body.find(['#', '|']).unwrap_or(body.len());
    let mut t_end = sep;
    // A table cell's escaped pipe, `[[A\|alias]]`, isn't part of the target.
    if body[..t_end].ends_with('\\') {
        t_end -= 1;
    }
    let raw = &body[..t_end];
    let lead = raw.len() - raw.trim_start().len();
    let a = inner + lead;
    let (mut suffix, mut alias) = (None, None);
    match body.as_bytes().get(sep) {
        Some(b'#') => {
            let h_end = body[sep..].find('|').map_or(body.len(), |p| sep + p);
            suffix = Some(inner + sep + 1..inner + h_end);
            if h_end < body.len() {
                alias = Some(inner + h_end + 1..close);
            }
        }
        Some(_) => alias = Some(inner + sep + 1..close),
        None => {}
    }
    LinkSpan {
        kind: SpanKind::Wiki { embed },
        range: start..close + 2,
        tail: start..close + 2,
        target: a..a + raw.trim().len(),
        suffix,
        alias,
        line: 0,
    }
}

/// Splits a destination at its `#` or `?`.
fn split_dest(text: &str, dest: Range<usize>) -> (Range<usize>, Option<Range<usize>>) {
    let cut = text[dest.clone()].find(['#', '?']).map(|c| dest.start + c);
    match cut {
        Some(c) => (dest.start..c, Some(c..dest.end)),
        None => (dest, None),
    }
}

/// Parses the link whose `[` is at `open`: the text up to its matching `]`
/// (wrapping lines, but not over a blank one), then `(destination "title")`.
fn md_link(text: &str, open: usize, ex: &Excl) -> Option<LinkSpan> {
    let b = text.as_bytes();
    let image = open > 0 && b[open - 1] == b'!' && !escaped(b, open - 1);
    let mut depth = 0usize;
    let mut i = open;
    let close = loop {
        if i - open > 4096 {
            return None;
        }
        let c = *b.get(i)?;
        if i > open
            && matches!(c, b'[' | b']' | b'\\' | b'\n' | b'\r')
            && let Some(r) = ex.find(i)
        {
            i = r.end;
            continue;
        }
        match c {
            b'\\' => i += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    break i;
                }
            }
            b'\n' | b'\r' => {
                let mut k = i + 1;
                if c == b'\r' && b.get(k) == Some(&b'\n') {
                    k += 1;
                }
                while matches!(b.get(k), Some(b' ' | b'\t')) {
                    k += 1;
                }
                if matches!(b.get(k), None | Some(b'\n' | b'\r')) {
                    return None;
                }
                i = k;
                continue;
            }
            _ => {}
        }
        i += 1;
    };
    if b.get(close + 1) != Some(&b'(') {
        return None;
    }
    let mut j = close + 2;
    while matches!(b.get(j), Some(b' ' | b'\t')) {
        j += 1;
    }
    let (dest, angle) = if b.get(j) == Some(&b'<') {
        let s = j + 1;
        let mut k = s;
        loop {
            match *b.get(k)? {
                b'>' => break,
                b'\\' => k += 1,
                b'<' | b'\n' | b'\r' => return None,
                _ => {}
            }
            k += 1;
        }
        j = k + 1;
        (s..k, true)
    } else {
        let s = j;
        let mut parens = 0usize;
        loop {
            match b.get(j) {
                Some(b'\\') => j += 1,
                Some(b'(') => parens += 1,
                Some(b')') if parens == 0 => break,
                Some(b')') => parens -= 1,
                Some(b' ' | b'\t' | b'\n' | b'\r') | None => break,
                _ => {}
            }
            j += 1;
        }
        (s..j, false)
    };
    while matches!(b.get(j), Some(b' ' | b'\t')) {
        j += 1;
    }
    if let Some(&q @ (b'"' | b'\'' | b'(')) = b.get(j) {
        let end_q = if q == b'(' { b')' } else { q };
        j += 1;
        loop {
            match *b.get(j)? {
                c if c == end_q => break,
                b'\\' => j += 1,
                b'\n' | b'\r' => return None,
                _ => {}
            }
            j += 1;
        }
        j += 1;
        while matches!(b.get(j), Some(b' ' | b'\t')) {
            j += 1;
        }
    }
    if b.get(j) != Some(&b')') {
        return None;
    }
    let (target, suffix) = split_dest(text, dest);
    Some(LinkSpan {
        kind: SpanKind::Markdown { image, angle },
        range: if image { open - 1 } else { open }..j + 1,
        tail: close..j + 1,
        target,
        suffix,
        alias: None,
        line: 0,
    })
}

/// Reference definitions: `[label]: dest "title"` on a line of its own, up
/// to three spaces in. Footnote definitions (`[^1]:`) aren't links.
fn ref_defs(text: &str, out: &mut Vec<LinkSpan>) {
    let b = text.as_bytes();
    let mut start = 0;
    while start <= b.len() {
        let end = text[start..]
            .find(['\n', '\r'])
            .map_or(b.len(), |p| start + p);
        if let Some(span) = ref_def(text, start, end) {
            out.push(span);
        }
        start = if b.get(end) == Some(&b'\r') && b.get(end + 1) == Some(&b'\n') {
            end + 2
        } else {
            end + 1
        };
    }
}

fn ref_def(text: &str, start: usize, end: usize) -> Option<LinkSpan> {
    let line = &text[start..end];
    let b = line.as_bytes();
    let indent = b.iter().take_while(|&&c| c == b' ').count();
    if indent > 3 || b.get(indent) != Some(&b'[') || b.get(indent + 1) == Some(&b'^') {
        return None;
    }
    let mut k = indent + 1;
    loop {
        match *b.get(k)? {
            b']' => break,
            b'[' => return None,
            b'\\' => k += 1,
            _ => {}
        }
        k += 1;
    }
    if line[indent + 1..k].trim().is_empty() || b.get(k + 1) != Some(&b':') {
        return None;
    }
    let label_close = k;
    k += 2;
    while matches!(b.get(k), Some(b' ' | b'\t')) {
        k += 1;
    }
    let (dest, angle, dest_end) = if b.get(k) == Some(&b'<') {
        let s = k + 1;
        let e = s + line[s..].find(['>', '<'])?;
        if b[e] != b'>' {
            return None;
        }
        (s..e, true, e + 1)
    } else {
        let e = line[k..].find([' ', '\t']).map_or(line.len(), |p| k + p);
        if e == k {
            return None;
        }
        (k..e, false, e)
    };
    let rest = line[dest_end..].trim();
    let title_ok = rest.is_empty()
        || (line[dest_end..].starts_with([' ', '\t'])
            && match rest.as_bytes()[0] {
                b'"' => rest.len() > 1 && rest.ends_with('"'),
                b'\'' => rest.len() > 1 && rest.ends_with('\''),
                b'(' => rest.ends_with(')'),
                _ => false,
            });
    if !title_ok {
        return None;
    }
    let (target, suffix) = split_dest(line, dest);
    let shift = |r: Range<usize>| start + r.start..start + r.end;
    Some(LinkSpan {
        kind: SpanKind::RefDef { angle },
        range: start + indent..start + dest_end,
        tail: start + label_close..start + dest_end,
        target: shift(target),
        suffix: suffix.map(shift),
        alias: None,
        line: 0,
    })
}

/// Pairs up backtick runs of equal length on one line, as inline code does.
fn backtick_spans(line: &str, base: usize, out: &mut Vec<Range<usize>>) {
    let b = line.as_bytes();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'`' {
            let s = i;
            while i < b.len() && b[i] == b'`' {
                i += 1;
            }
            runs.push((s, i - s));
        } else {
            i += 1;
        }
    }
    let mut k = 0;
    while k < runs.len() {
        match runs[k + 1..].iter().position(|r| r.1 == runs[k].1) {
            Some(d) => {
                let (s, _) = runs[k];
                let (e, n) = runs[k + 1 + d];
                out.push(base + s..base + e + n);
                k += d + 2;
            }
            None => k += 1,
        }
    }
}

/// The front matter minus the insides of its quoted strings.
fn front_matter_excluded(text: &str, fm: Range<usize>) -> Vec<Range<usize>> {
    let b = &text.as_bytes()[fm.clone()];
    let mut out = Vec::new();
    let mut seg = fm.start;
    let mut i = 0;
    while i < b.len() {
        let after_space = i == 0 || matches!(b[i - 1], b' ' | b'\t' | b'\n' | b'\r');
        match b[i] {
            b'#' if after_space => {
                while i < b.len() && !matches!(b[i], b'\n' | b'\r') {
                    i += 1;
                }
            }
            q @ (b'"' | b'\'') if after_space || matches!(b[i - 1], b'[' | b'{' | b',') => {
                let mut j = i + 1;
                let close = loop {
                    match b.get(j) {
                        Some(b'\\') if q == b'"' => j += 1,
                        Some(b'\'') if q == b'\'' && b.get(j + 1) == Some(&b'\'') => j += 1,
                        Some(&c) if c == q => break Some(j),
                        Some(b'\n' | b'\r') | None => break None,
                        _ => {}
                    }
                    j += 1;
                };
                match close {
                    Some(j) => {
                        out.push(seg..fm.start + i + 1);
                        seg = fm.start + j;
                        i = j + 1;
                    }
                    None => i += 1,
                }
            }
            _ => i += 1,
        }
    }
    out.push(seg..fm.end);
    out
}

const BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
];

/// HTML comments, and HTML blocks that start on a line outside `ex`.
fn html_ranges(text: &str, ex: &Excl, out: &mut Vec<Range<usize>>) {
    let mut at = 0;
    while let Some(p) = text[at..].find("<!--") {
        let s = at + p;
        let e = text[s + 4..]
            .find("-->")
            .map_or(text.len(), |q| s + 4 + q + 3);
        if ex.find(s).is_none() {
            out.push(s..e);
        }
        at = e;
    }
    let mut start = 0;
    let mut skip_to = 0;
    while start < text.len() {
        let line_end = text[start..]
            .find(['\n', '\r'])
            .map_or(text.len(), |p| start + p);
        let next = line_end
            + match &text.as_bytes()[line_end..] {
                [b'\r', b'\n', ..] => 2,
                [_, ..] => 1,
                [] => 0,
            };
        if start >= skip_to
            && ex.find(start).is_none()
            && let Some(end) = html_block_end(text, start, line_end)
        {
            out.push(start..end);
            skip_to = end;
        }
        start = next;
    }
}

/// If the line starts an HTML block (CommonMark types 1 and 6), where it ends.
fn html_block_end(text: &str, start: usize, line_end: usize) -> Option<usize> {
    let line = &text[start..line_end];
    let rest = line.trim_start_matches(' ');
    if line.len() - rest.len() > 3 {
        return None;
    }
    let tag = rest.strip_prefix('<')?;
    let closing = tag.starts_with('/');
    let name_part = tag.strip_prefix('/').unwrap_or(tag);
    let name_len = name_part
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(name_part.len());
    let name = name_part[..name_len].to_ascii_lowercase();
    let after = name_part[name_len..].chars().next();
    let boundary =
        matches!(after, None | Some(' ' | '\t' | '>')) || name_part[name_len..].starts_with("/>");
    if name.is_empty() || !boundary {
        return None;
    }
    if !closing && matches!(name.as_str(), "script" | "pre" | "style" | "textarea") {
        let close = format!("</{name}>");
        let lower = text[start..].to_ascii_lowercase();
        let end = lower
            .find(&close)
            .map_or(text.len(), |p| start + p + close.len());
        return Some(
            text[end..]
                .find(['\n', '\r'])
                .map_or(text.len(), |p| end + p),
        );
    }
    if BLOCK_TAGS.contains(&name.as_str()) {
        let mut at = line_end;
        loop {
            let nl = match &text.as_bytes()[at..] {
                [b'\r', b'\n', ..] => 2,
                [_, ..] => 1,
                [] => return Some(text.len()),
            };
            let s = at + nl;
            let e = text[s..].find(['\n', '\r']).map_or(text.len(), |p| s + p);
            if text[s..e].trim().is_empty() {
                return Some(s);
            }
            if e >= text.len() {
                return Some(text.len());
            }
            at = e;
        }
    }
    None
}
