//! Inline spans: emphasis, strikethrough, highlight and code.

use super::{Cx, delimited};
use crate::markdown::model::*;
use crate::markdown::pos::{Pos, Range};
use comrak::nodes::NodeCode;

/// A span between `n`-byte delimiters, such as `**strong**`.
pub(super) fn delimited_span(cx: &mut Cx, style: Style, n: i32) {
    if cx.cell {
        return;
    }
    let r = cx.r;
    cx.style(style, r);
    if style == Style::Highlight {
        highlight_pills(cx);
    }
    let _ = cx.element(ElementKind::Inline, r, delimited(r, n));
}

/// `~~strike~~`, or `~strike~`: its delimiters are as long as its run of
/// opening tildes.
pub(super) fn strikethrough(cx: &mut Cx) {
    if cx.cell {
        return;
    }
    let r = cx.r;
    let tildes = cx.src.line(r.start.line)[r.start.col as usize..]
        .bytes()
        .take_while(|&b| b == b'~')
        .count() as i32;
    delimited_span(cx, Style::Strike, tildes);
}

/// One pill per line: the view draws a rounded rect for each display line
/// of a highlight (ED-07).
fn highlight_pills(cx: &mut Cx) {
    let (src, r) = (cx.src, cx.r);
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
            cx.m.decos.push(Deco::Pill {
                kind: PillKind::Highlight,
                range: Range::new(Pos::new(line, start), Pos::new(line, end)),
            });
        }
    }
}

/// A code span: a pill, never a tag.
pub(super) fn code_span(cx: &mut Cx, c: &NodeCode) {
    let r = cx.r;
    if !cx.cell {
        cx.style(Style::InlineCode, r);
        cx.m.decos.push(Deco::Pill {
            kind: PillKind::Code,
            range: r,
        });
        let _ = cx.element(ElementKind::Inline, r, delimited(r, c.num_backticks as i32));
    }
    cx.no_tags.push(r);
}
