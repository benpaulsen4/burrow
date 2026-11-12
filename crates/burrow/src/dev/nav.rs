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

/// Print a walk, and say whether `ok` held for it (TEST-02: the walks are
/// checks, not only a printout).
fn show(label: &str, start: Pos, path: &[Pos], ok: bool, failed: &mut bool) {
    println!("{} nav {label}", if ok { "PASS" } else { "FAIL" });
    *failed |= !ok;
    show_path(label, start, path);
}

/// Strictly moving forward (`dir` 1) or back (-1) at every step.
fn moves(start: Pos, path: &[Pos], dir: i32) -> bool {
    let mut prev = start;
    path.iter().all(|&p| {
        let ok = if dir > 0 { p > prev } else { p < prev };
        prev = p;
        ok
    })
}

fn show_path(label: &str, start: Pos, path: &[Pos]) {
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

/// Returns whether every walk behaved.
pub fn run(ed: &LiveEditor) -> bool {
    let mut failed = false;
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
        let path = walk(ed, start, lines, -1, 3);
        // The cursor can't enter the hidden front matter, going up.
        let ok = path.iter().all(|q| *q >= p);
        show("up into front matter", start, &path, ok, &mut failed);
    }
    if let Some(r) = inline {
        let start = Pos::new(r.start.line, (r.start.col - 1).max(0));
        let path = walk(ed, start, chars, 1, 8);
        let ok = moves(start, &path, 1);
        show("right through inline", start, &path, ok, &mut failed);
    }
    if let Some(r) = wiki {
        let start = Pos::new(r.end.line, r.end.col + 1);
        let path = walk(ed, start, chars, -1, 10);
        let ok = moves(start, &path, -1);
        show("left out of wikilink", start, &path, ok, &mut failed);
    }
    if let Some(l) = table {
        let start = Pos::new((l - 2).max(0), 0);
        let path = walk(ed, start, lines, 1, 6);
        // Entering a collapsed table lands on its first row (G6).
        let ok = moves(start, &path, 1) && path.iter().any(|q| q.line == l);
        show("down into table", start, &path, ok, &mut failed);
    }
    if let Some(l) = table_end {
        let start = Pos::new(l + 2, 0);
        let path = walk(ed, start, lines, -1, 6);
        let ok = moves(start, &path, -1) && path.iter().any(|q| q.line == l);
        show("up into table", start, &path, ok, &mut failed);
    }
    if let Some(r) = code {
        let start = Pos::new((r.start.line - 2).max(0), 0);
        let path = walk(ed, start, lines, 1, 5);
        let ok = moves(start, &path, 1);
        show("down into code block", start, &path, ok, &mut failed);
    }
    !failed
}
