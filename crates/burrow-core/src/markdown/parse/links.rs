//! Markdown links, wikilinks, embeds and images.

use super::Cx;
use crate::markdown::model::*;
use crate::markdown::pos::{Pos, Range, Src};
use comrak::nodes::{AstNode, NodeLink, NodeValue, NodeWikiLink};
use regex::Regex;
use std::sync::LazyLock;

static SIZE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\|(\d+)(?:x(\d+))?$").unwrap());

/// A `[text](url)` link, or an autolink.
pub(super) fn link(cx: &mut Cx, link: &NodeLink) {
    let (src, r) = (cx.src, cx.r);
    let first = src
        .line(r.start.line)
        .as_bytes()
        .get(r.start.col as usize)
        .copied();
    if !cx.cell {
        cx.style(Style::Link, r);
    }
    if first == Some(b'[') {
        let text_end = cx
            .node
            .last_child()
            .map(|c| src.end(c.data.borrow().sourcepos.end))
            .unwrap_or(Pos::new(r.start.line, r.start.col + 1));
        let markers = vec![
            Range::new(r.start, Pos::new(r.start.line, r.start.col + 1)),
            Range::new(text_end, r.end),
        ];
        if !cx.cell {
            let _ = cx.element(ElementKind::Link, r, markers);
        }
        cx.m.links.push(LinkRef {
            kind: LinkKind::Markdown,
            range: r,
            target: link.url.clone(),
            heading: None,
            alias: None,
        });
    } else {
        cx.m.links.push(LinkRef {
            kind: LinkKind::Auto,
            range: r,
            target: link.url.clone(),
            heading: None,
            alias: None,
        });
    }
    cx.no_tags.push(r);
}

/// `[[Note]]`, `[[Note#Heading|Alias]]`, or an `![[…]]` embed.
pub(super) fn wikilink(cx: &mut Cx, w: &NodeWikiLink) {
    let (src, r) = (cx.src, cx.r);
    let raw = src.slice(r);
    // Obsidian wikilinks never span lines; comrak's positions for
    // those are unreliable, so leave them as plain text.
    if r.start.line != r.end.line
        || !(raw.starts_with("[[") || raw.starts_with("![["))
        || !raw.ends_with("]]")
    {
        return;
    }
    cx.no_tags.push(r);
    // A cell's embeds come from the table's own scan.
    if raw.starts_with("![[") && !cx.cell {
        cx.m.embeds.push(r);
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
    if w.embed {
        if !cx.cell {
            embed(cx, target, alias);
        }
        return;
    }
    if !cx.cell {
        cx.style(Style::WikiLink, r);
    }
    let open_end = match raw.find('|') {
        Some(i) => r.start.col + i as i32 + 1,
        None => r.start.col + 2,
    };
    let markers = vec![
        Range::new(r.start, Pos::new(r.start.line, open_end)),
        Range::new(Pos::new(r.end.line, r.end.col - 2), r.end),
    ];
    if !cx.cell {
        let _ = cx.element(ElementKind::WikiLink, r, markers);
    }
    cx.m.links.push(LinkRef {
        kind: LinkKind::Wiki,
        range: r,
        target,
        heading,
        alias,
    });
}

/// An `![[…]]` embed outside a table: an image shows as one. Note and PDF
/// embeds are v2: left as plain text.
fn embed(cx: &mut Cx, target: String, alias: Option<String>) {
    let r = cx.r;
    if !is_image_name(&target) {
        return;
    }
    let size = alias.as_deref().and_then(|a| size_hint(&format!("|{a}")));
    let standalone = standalone_image(cx.node, cx.src, r);
    if standalone && let Some(el) = cx.element(ElementKind::Image, r, vec![r]) {
        cx.m.widgets.push(Widget::Image {
            element: el,
            line: r.start.line,
            source: ImageSource::Embed(target),
            size,
            alt: alias.as_deref().and_then(image_alt),
        });
    } else if !standalone {
        // ED-07: inline images show their source, styled as a link.
        cx.style(Style::Link, r);
    }
}

/// A Markdown image, `![alt](url)`.
pub(super) fn image(cx: &mut Cx, link: &NodeLink) {
    let (src, r) = (cx.src, cx.r);
    cx.no_tags.push(r);
    if cx.cell {
        return;
    }
    if !standalone_image(cx.node, src, r) {
        // ED-07: inline images show their source, styled as a link.
        cx.style(Style::Link, r);
        return;
    }
    let raw = src.slice(r);
    let alt = raw
        .strip_prefix("![")
        .and_then(|s| s.split_once("]("))
        .map(|(a, _)| a)
        .unwrap_or("");
    let Some(el) = cx.element(ElementKind::Image, r, vec![r]) else {
        return;
    };
    let url = link.url.clone();
    let lower = url.to_ascii_lowercase();
    let source = if lower.starts_with("http://") || lower.starts_with("https://") {
        ImageSource::Remote(url)
    } else {
        ImageSource::Path(url)
    };
    cx.m.widgets.push(Widget::Image {
        element: el,
        line: r.start.line,
        source,
        size: size_hint(alt),
        alt: image_alt(alt),
    });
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
