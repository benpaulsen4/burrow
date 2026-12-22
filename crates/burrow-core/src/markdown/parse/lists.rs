//! List items, task boxes, and the lone markers CommonMark folds into an
//! item's text.

use super::Cx;
use crate::edit::prefix;
use crate::markdown::model::*;
use crate::markdown::pos::{Pos, Range, Src, columns};
use comrak::nodes::{AstNode, ListType, NodeList, NodeValue};

/// A list item's marker: a bullet, or an ordered item's number.
pub(super) fn item(cx: &mut Cx, list: &NodeList) {
    let (src, r) = (cx.src, cx.r);
    let l = r.start.line;
    // comrak's item position already starts at the marker, so
    // `marker_offset` (the indentation) must not be added again.
    let marker_start = r.start.col;
    let marker_end = marker_start + marker_width(src, l, marker_start);
    let marker = Range::new(Pos::new(l, marker_start), Pos::new(l, marker_end));
    match list.list_type {
        ListType::Bullet => {
            let bullet = Range::new(marker.start, Pos::new(l, marker.start.col + 1));
            cx.style(Style::ListMarker, bullet);
            cx.m.decos.push(Deco::Bullet {
                at: marker.start,
                depth: list_depth(cx.node),
            });
            let _ = cx.element(ElementKind::ListItem, bullet, vec![bullet]);
        }
        ListType::Ordered => cx.style(Style::ListMarker, marker),
    }
}

/// A task item: its `[ ]` or `[x]` box becomes a check box.
pub(super) fn task_item(cx: &mut Cx) {
    let (src, r) = (cx.src, cx.r);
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
        let Some(el) = cx.element(ElementKind::Task, marker, vec![marker]) else {
            return;
        };
        if checked {
            cx.style(
                Style::TaskDone,
                Range::new(marker.end, Pos::new(l, src.len(l))),
            );
        }
        cx.m.widgets.push(Widget::Task {
            element: el,
            line: l,
            text_start: marker.end,
            symbol: sym,
            checked,
        });
    }
}

/// A paragraph makes nothing itself, but a lone marker line that
/// CommonMark folds into a list item's text (an empty item can't interrupt
/// a paragraph) is an empty nested item.
pub(super) fn paragraph(cx: &mut Cx) {
    if let Some(col) = item_content_col(cx.node, cx.src) {
        empty_items(cx, cx.r.start.line + 1, cx.r.end.line, col);
    }
}

fn list_depth<'a>(node: &'a AstNode<'a>) -> u8 {
    node.ancestors()
        .skip(1)
        .filter(|a| matches!(a.data.borrow().value, NodeValue::List(_)))
        .count()
        .saturating_sub(1) as u8
}

/// For a block directly inside a list item: the item's content column (the
/// column after its marker and the spaces after that, tabs expanded), on
/// the item's line.
pub(super) fn item_content_col<'a>(node: &'a AstNode<'a>, src: &Src) -> Option<i32> {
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
pub(super) fn lone_marker(src: &Src, l: i32, min_col: i32) -> Option<(i32, bool)> {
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
pub(super) fn empty_items(cx: &mut Cx, first: i32, last: i32, col: i32) {
    let src = cx.src;
    for l in first..=last {
        let Some((at, bullet)) = lone_marker(src, l, col) else {
            continue;
        };
        if bullet {
            let mark = Range::new(Pos::new(l, at), Pos::new(l, at + 1));
            cx.style(Style::ListMarker, mark);
            cx.m.decos.push(Deco::Bullet {
                at: mark.start,
                depth: list_depth(cx.node).saturating_add(1),
            });
            let _ = cx.element(ElementKind::ListItem, mark, vec![mark]);
        } else {
            let end = at + marker_width(src, l, at);
            cx.style(
                Style::ListMarker,
                Range::new(Pos::new(l, at), Pos::new(l, end)),
            );
        }
    }
}

/// Width of a list marker plus the blanks after it, starting at `col`.
fn marker_width(src: &Src, line: i32, col: i32) -> i32 {
    let rest = &src.line(line)[(col as usize).min(src.len(line) as usize)..];
    prefix(rest).item.map_or(0, |i| i.after_marker as i32)
}
