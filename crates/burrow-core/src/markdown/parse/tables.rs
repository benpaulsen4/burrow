//! Tables: shown as a grid of their cells' raw text (ED-12).

use super::{Cx, tail};
use crate::markdown::model::*;
use crate::markdown::pos::{Pos, Range};
use crate::table;

pub(super) fn table(cx: &mut Cx) {
    let (src, r) = (cx.src, cx.r);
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
            cx.m.embeds.push(Range::new(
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
    let Some(el) = cx.element(ElementKind::Table, whole, markers) else {
        return;
    };
    cx.m.widgets.push(Widget::Table {
        element: el,
        first_line: first,
        last_line: last,
        start_col: tail(src, first, r.start.col).0 as i32,
        rows,
    });
    // No whole-table tag exclusion: code spans and links in cells
    // push their own exclusion ranges.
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
