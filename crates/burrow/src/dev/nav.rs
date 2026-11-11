//! `burrow --nav FILE`: move the cursor with GTK's own `move-cursor` signal
//! (what the arrow keys emit) from interesting places in the note, and print
//! where it went. Used to check §6.1 G6 handling (reveal on adjacency,
//! redirected entry into tables and front matter).

use crate::editor::LiveEditor;
use burrow_core::markdown::{ElementKind, Pos, Widget};
use relm4::gtk::{self, prelude::*};

/// Walk `steps` moves of `count` (in `step` units) from `start`, returning
/// the positions visited.
pub fn walk(
    ed: &LiveEditor,
    start: Pos,
    step: gtk::MovementStep,
    count: i32,
    steps: usize,
) -> Vec<Pos> {
    ed.place_cursor(start);
    (0..steps)
        .map(|_| {
            ed.view().emit_move_cursor(step, count, false);
            ed.cursor_pos()
        })
        .collect()
}

fn show(label: &str, start: Pos, path: &[Pos]) {
    let p: Vec<String> = path
        .iter()
        .map(|p| format!("{}:{}", p.line, p.col))
        .collect();
    println!(
        "nav {label}: start {}:{} -> {}",
        start.line,
        start.col,
        p.join(" ")
    );
}

pub fn run(ed: &LiveEditor) {
    let (first_body, inline, wiki, table, code, table_end) = ed.with_model(|m| {
        let find = |k: ElementKind| m.elements.iter().find(|e| e.kind == k).map(|e| e.range);
        let table = m.widgets.iter().find_map(|w| match w {
            Widget::Table { first_line, .. } => Some(*first_line),
            _ => None,
        });
        let table_end = m.widgets.iter().find_map(|w| match w {
            Widget::Table { last_line, .. } => Some(*last_line),
            _ => None,
        });
        (
            m.front_matter.map(|r| r.end),
            find(ElementKind::Inline),
            find(ElementKind::WikiLink),
            table,
            m.elements
                .iter()
                .find(|e| e.kind.is_code_block())
                .map(|e| e.range),
            table_end,
        )
    });
    let lines = gtk::MovementStep::DisplayLines;
    let chars = gtk::MovementStep::VisualPositions;
    if let Some(p) = first_body {
        let start = Pos::new(p.line, 0);
        show(
            "up into front matter",
            start,
            &walk(ed, start, lines, -1, 3),
        );
    }
    if let Some(r) = inline {
        let start = Pos::new(r.start.line, (r.start.col - 1).max(0));
        show("right through inline", start, &walk(ed, start, chars, 1, 8));
    }
    if let Some(r) = wiki {
        let start = Pos::new(r.end.line, r.end.col + 1);
        show(
            "left out of wikilink",
            start,
            &walk(ed, start, chars, -1, 10),
        );
    }
    if let Some(l) = table {
        let start = Pos::new((l - 2).max(0), 0);
        show("down into table", start, &walk(ed, start, lines, 1, 6));
    }
    if let Some(l) = table_end {
        let start = Pos::new(l + 2, 0);
        show("up into table", start, &walk(ed, start, lines, -1, 6));
    }
    if let Some(r) = code {
        let start = Pos::new((r.start.line - 2).max(0), 0);
        show("down into code block", start, &walk(ed, start, lines, 1, 5));
    }
}
