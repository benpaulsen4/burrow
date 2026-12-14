use super::differs_from_full;
use crate::dev::harness::{Report, pump, settle};
use crate::editor::LiveEditor;
use burrow_core::markdown::Pos;
use relm4::gtk;

/// ED-12: in a revealed table, inline Markdown in cells stays plain
/// monospace: nothing hidden, no inline style.
pub(super) fn table_cells_raw(ed: &LiveEditor, r: &mut Report) {
    ed.load(
        "Above\n\n| **b** [l](http://x.io) | `c` [[W]] #t |\n|---|---|\n| ==h== ~~s~~ *e* | x |\n",
    );
    ed.place_cursor(Pos::new(2, 4));
    ed.reparse_now();
    let bad: Vec<_> = (2..=4)
        .map(|l| (l, ed.hidden_or_styled_chars(l)))
        .filter(|(_, n)| *n > 0)
        .collect();
    r.check(
        "a revealed table's cells have no hidden or inline-styled text",
        bad.is_empty(),
        || format!("lines with hidden/styled characters: {bad:?}"),
    );
}

/// ED-12 and FILE-03: arrowing down into a collapsed table lands on its
/// first row, and walking through it without typing changes nothing.
pub(super) fn tables(ed: &LiveEditor, original: &str, r: &mut Report) {
    let table = ed.with_model(|m| {
        m.widgets.iter().find_map(|w| match w {
            burrow_core::markdown::Widget::Table {
                first_line,
                last_line,
                ..
            } => Some((*first_line, *last_line)),
            _ => None,
        })
    });
    let Some((first, last)) = table else {
        r.skip("tables", "no table in this note");
        return;
    };
    let start = Pos::new((first - 2).max(0), 0);
    let path = super::super::nav::walk(ed, start, gtk::MovementStep::DisplayLines, 1, 8);
    let entered = path.iter().find(|p| p.line >= first);
    r.check(
        "arrowing down into a table lands on its first row",
        entered.is_some_and(|p| p.line == first),
        || format!("path {path:?}, table {first}..={last}"),
    );
    r.check(
        "moving through a table changes nothing",
        ed.text() == original,
        || "the text changed".into(),
    );
}

/// ED-12: tables with the same rows and column width share one measured
/// height, and every one of them reserves it, not only the first to be
/// measured: the incremental state equals a full restyle.
pub(super) fn identical_tables(ed: &LiveEditor, r: &mut Report) {
    let t = "| A | B |\n|---|---|\n| 1 | 2 |\n";
    ed.load(&format!("# T\n\n{t}\ntext\n\n{t}\ntext\n\n{t}\nend\n"));
    pump(800);
    settle(ed, r);
    let differs = differs_from_full(ed);
    r.check(
        "identical tables all reserve their measured height",
        differs.is_none(),
        || format!("first difference from a full restyle at {differs:?}"),
    );
}
