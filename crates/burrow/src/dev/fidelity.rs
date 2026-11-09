//! `burrow --fidelity FILE`: the headless fidelity checks (spec TEST-02).
//! Each check prints `PASS name` or `FAIL name: why`; the process exits 1
//! if any failed. Run it under Xvfb: `tools/xvfb/run.sh --fidelity FILE`.

use crate::editor::LiveEditor;
use burrow_core::markdown::{ElementKind, Pos};
use relm4::gtk::{self, prelude::*};

pub struct Report {
    failed: usize,
}

impl Report {
    pub fn new() -> Self {
        Self { failed: 0 }
    }

    pub fn check(&mut self, name: &str, ok: bool, why: impl FnOnce() -> String) {
        if ok {
            println!("PASS {name}");
        } else {
            self.failed += 1;
            println!("FAIL {name}: {}", why());
        }
    }

    pub fn ok(&self) -> bool {
        self.failed == 0
    }
}

/// Run every check against a freshly loaded `original`. Leaves the editor
/// holding `original` again.
pub fn run(ed: &LiveEditor, original: &str) -> Report {
    let mut r = Report::new();
    ed.load(original);
    r.check(
        "open keeps the text byte-identical",
        ed.text() == original,
        || "the buffer differs from the file".into(),
    );
    reveal_sweep(ed, original, &mut r);
    type_then_undo(ed, original, &mut r);
    copy_rendered_line(ed, &mut r);
    ed.load(original);
    r
}

/// FILE-03: revealing and hiding never change the text.
fn reveal_sweep(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    for line in 0..b.line_count() {
        for col in [0, 1, 2, 5, 9, 1000] {
            ed.place_cursor(Pos::new(line, col));
        }
        // Select the whole line, as a triple-click does.
        let s = ed.view().iter_at(Pos::new(line, 0));
        let e = ed.view().iter_at(Pos::new(line + 1, 0));
        b.select_range(&s, &e);
    }
    ed.set_raw(true);
    ed.set_raw(false);
    r.check(
        "reveal and hide sweep keeps the text",
        ed.text() == original,
        || "text changed during the sweep".into(),
    );
}

/// Typing in 30 places, then undoing everything, gives the original.
fn type_then_undo(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    let lines = b.line_count();
    for i in 0..30 {
        let line = (i * 7919) % lines.max(1);
        let mut it = ed.view().iter_at(Pos::new(line, 1));
        b.begin_user_action();
        b.insert(&mut it, if i % 5 == 0 { "\n" } else { "a" });
        b.end_user_action();
        ed.reparse_now();
    }
    let mut undos = 0;
    while b.can_undo() && undos < 1000 {
        b.undo();
        undos += 1;
    }
    ed.reparse_now();
    r.check(
        "typing then undoing restores the text",
        ed.text() == original,
        || format!("after {undos} undos the text differs"),
    );
}

/// Copying a rendered line puts its raw Markdown on the clipboard.
fn copy_rendered_line(ed: &LiveEditor, r: &mut Report) {
    let line = ed.with_model(|m| {
        m.elements
            .iter()
            .find(|e| matches!(e.kind, ElementKind::WikiLink | ElementKind::Inline))
            .map(|e| e.range.start.line)
    });
    let Some(line) = line else {
        println!("SKIP copy: no wikilink or inline style in this note");
        return;
    };
    let b = ed.buffer().clone();
    ed.place_cursor(Pos::new(0, 0));
    let s = ed.view().iter_at(Pos::new(line, 0));
    let e = ed.view().iter_at(Pos::new(line, i32::MAX));
    let raw = b.text(&s, &e, true).to_string();
    b.select_range(&s, &e);
    let clipboard = ed.view().clipboard();
    b.copy_clipboard(&clipboard);
    let ctx = gtk::glib::MainContext::default();
    let got = ctx.block_on(async move {
        clipboard
            .read_text_future()
            .await
            .ok()
            .flatten()
            .map(|g| g.to_string())
    });
    r.check(
        "copying a rendered line gives its raw Markdown",
        got.as_deref() == Some(raw.as_str()),
        || format!("line {line}: got {got:?}, want {raw:?}"),
    );
}
