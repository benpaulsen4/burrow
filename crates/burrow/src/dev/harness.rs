//! The helpers the fidelity modules share: pumping the main loop, loading a
//! note with the cursor or selection placed, typing, undoing, counting
//! buffer changes, walking a widget tree, and the timeout-driven step runner
//! the a11y and layout probes use (spec §17).

use crate::editor::LiveEditor;
use burrow_core::markdown::Pos;
use relm4::gtk::glib;
use relm4::gtk::{self, prelude::*};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

/// Where a `Report` prints its lines.
#[derive(Clone, Copy)]
pub enum Stream {
    Stdout,
    Stderr,
}

/// The one PASS/FAIL reporter for the dev modes. Lines are `PASS name`,
/// `FAIL name: why` and `SKIP name: why`, which the Makefile greps.
pub struct Report {
    passed: usize,
    failed: usize,
    /// The note is the full element reference (`r1.md`): it holds every
    /// element a check looks for, so a check that finds none has failed
    /// to run, not been skipped.
    strict: bool,
    prefix: &'static str,
    to: Stream,
}

impl Report {
    pub fn new(strict: bool) -> Self {
        Self {
            passed: 0,
            failed: 0,
            strict,
            prefix: "",
            to: Stream::Stdout,
        }
    }

    /// Put `prefix` before every line, and print to `to` (the layout probe's
    /// `LAYOUT: ` lines go to stderr).
    pub fn with_prefix(mut self, prefix: &'static str, to: Stream) -> Self {
        self.prefix = prefix;
        self.to = to;
        self
    }

    fn line(&self, line: String) {
        match self.to {
            Stream::Stdout => println!("{}{line}", self.prefix),
            Stream::Stderr => eprintln!("{}{line}", self.prefix),
        }
    }

    /// A line that says something about the run and is not a check, so it
    /// starts with `NOTE`, which the Makefile's greps don't count.
    pub fn note(&self, text: &str) {
        self.line(format!("NOTE {text}"));
    }

    /// A check that has nothing to look at in this note. Fails on the
    /// reference note, which has everything (TEST-02).
    pub fn skip(&mut self, name: &str, why: &str) {
        if self.strict {
            self.failed += 1;
            self.line(format!(
                "FAIL {name}: nothing to check ({why}), but this note has every element"
            ));
        } else {
            self.line(format!("SKIP {name}: {why}"));
        }
    }

    pub fn check(&mut self, name: &str, ok: bool, why: impl FnOnce() -> String) {
        if ok {
            self.passed += 1;
            self.line(format!("PASS {name}"));
        } else {
            self.failed += 1;
            self.line(format!("FAIL {name}: {}", why()));
        }
    }

    pub fn passed(&self) -> usize {
        self.passed
    }

    pub fn failed(&self) -> usize {
        self.failed
    }

    pub fn ok(&self) -> bool {
        self.failed == 0
    }
}

/// Run the main loop for `ms` milliseconds, so idle work and image decoding
/// finish.
pub fn pump(ms: u64) {
    let ctx = glib::MainContext::default();
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        while ctx.pending() {
            ctx.iteration(false);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Pump the main loop until `done` or `ms` pass.
pub fn wait_for(ms: u64, done: impl Fn() -> bool) -> bool {
    for _ in 0..ms / 20 {
        if done() {
            return true;
        }
        pump(20);
    }
    done()
}

/// Longest `settle` waits for the editor's work to drain.
const SETTLE_CAP: Duration = Duration::from_secs(10);
/// Longest `settle` waits for one frame-clock paint before going on.
const PAINT_WAIT_MS: u64 = 250;

/// Pump until the view has painted twice, so GTK has measured what a
/// layout-dependent check reads (§6.1 G9). With no frame clock, pump 30 ms.
fn paint_twice(ed: &LiveEditor) {
    let view = ed.view();
    let Some(clock) = view.frame_clock() else {
        pump(30);
        return;
    };
    let painted = Rc::new(Cell::new(0u32));
    let id = clock.connect_after_paint({
        let painted = painted.clone();
        move |_| painted.set(painted.get() + 1)
    });
    for want in 1..=2 {
        view.queue_draw();
        wait_for(PAINT_WAIT_MS, || painted.get() >= want);
    }
    clock.disconnect(id);
}

/// Pump until the editor has no work pending and the main context has
/// nothing ready, no paint wait. The bench times what follows this, so it
/// must not add layout work of its own. Returns whether it drained within
/// 10 s.
pub fn idle_quietly(ed: &LiveEditor) -> bool {
    let ctx = glib::MainContext::default();
    let end = std::time::Instant::now() + SETTLE_CAP;
    loop {
        pump(10);
        if !ed.work_pending() && !ctx.pending() {
            return true;
        }
        if std::time::Instant::now() > end {
            return false;
        }
    }
}

/// `settle` without a report: two paints, then `idle_quietly`.
pub fn settle_quietly(ed: &LiveEditor) -> bool {
    paint_twice(ed);
    idle_quietly(ed)
}

/// Let GTK lay out and run the editor's idle work. Fails the run, never
/// passes silently, if the editor is still busy after 10 s.
pub fn settle(ed: &LiveEditor, r: &mut Report) {
    if !settle_quietly(ed) {
        r.check("settle", false, || "still busy after 10 s".into());
    }
}

/// Load `note` with the cursor at `at`, laid out.
pub(crate) fn fresh(ed: &LiveEditor, note: &str, at: Pos) {
    ed.load(note);
    ed.place_cursor(at);
    ed.reparse_now();
    pump(60);
}

/// `fresh`, with the restyle pass drained before the pump, so highlighting
/// is in place (the code block checks).
pub(crate) fn fresh_styled(ed: &LiveEditor, note: &str, at: Pos) {
    ed.load(note);
    ed.place_cursor(at);
    ed.reparse_now();
    ed.drain_restyle();
    pump(60);
}

/// Load `note` with the selection from `a` to `b` (a cursor when equal).
/// No pump: the selection checks run on the loaded note's first frame.
pub(crate) fn fresh_selected(ed: &LiveEditor, note: &str, a: Pos, b: Pos) {
    ed.load(note);
    let v = ed.view();
    ed.buffer().select_range(&v.iter_at(b), &v.iter_at(a));
    ed.reparse_now();
}

/// The selection as (start, end) positions, or the cursor twice.
pub(crate) fn selection(ed: &LiveEditor) -> (Pos, Pos) {
    let b = ed.buffer();
    let (s, e) = b.selection_bounds().unwrap_or_else(|| {
        (
            b.iter_at_mark(&b.get_insert()),
            b.iter_at_mark(&b.get_insert()),
        )
    });
    (
        Pos::new(s.line(), s.line_index()),
        Pos::new(e.line(), e.line_index()),
    )
}

/// The selection as (line, start column, end column): for checks of
/// single-line selections, where the end's line is the start's.
pub(crate) fn selection_cols(ed: &LiveEditor) -> (i32, i32, i32) {
    let (s, e) = selection(ed);
    (s.line, s.col, e.col)
}

/// One undo, then the text.
pub(crate) fn undo(ed: &LiveEditor) -> String {
    ed.buffer().undo();
    ed.reparse_now();
    pump(30);
    ed.text()
}

/// Type `text` at the cursor, as one user action. The re-parse is left
/// pending, as it is between two keystrokes.
pub(crate) fn type_text(ed: &LiveEditor, text: &str) {
    let b = ed.buffer();
    b.begin_user_action();
    b.insert_at_cursor(text);
    b.end_user_action();
}

/// `type_text`, then the re-parse a key press's idle would run.
pub(crate) fn type_text_parsed(ed: &LiveEditor, text: &str) {
    type_text(ed, text);
    ed.reparse_now();
}

/// Count the buffer's `changed` signals until the guard goes.
pub(crate) struct Changes {
    n: Rc<Cell<u32>>,
    buffer: sourceview5::Buffer,
    id: Option<glib::SignalHandlerId>,
}

impl Changes {
    pub(crate) fn watch(ed: &LiveEditor) -> Self {
        let n = Rc::new(Cell::new(0));
        let c = n.clone();
        let id = ed.buffer().connect_changed(move |_| c.set(c.get() + 1));
        Self {
            n,
            buffer: ed.buffer().clone(),
            id: Some(id),
        }
    }

    pub(crate) fn count(&self) -> u32 {
        self.n.get()
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.buffer.disconnect(id);
        }
    }
}

/// `w` and everything under it, popovers included.
pub(crate) fn all(w: &gtk::Widget) -> Vec<gtk::Widget> {
    let mut out = vec![w.clone()];
    let mut child = w.first_child();
    while let Some(c) = child {
        out.extend(all(&c));
        child = c.next_sibling();
    }
    out
}

/// The first widget of type `T` at or under `w`.
pub(crate) fn find<T: IsA<gtk::Widget>>(w: &gtk::Widget) -> Option<T> {
    all(w).into_iter().find_map(|w| w.downcast::<T>().ok())
}

type Step = Box<dyn FnOnce()>;

/// Steps run one after another on the main loop, each after its own delay.
/// A running step may `push_front` another (to poll until something is
/// ready). Clones share the queue.
#[derive(Clone, Default)]
pub(crate) struct StepQueue {
    steps: Rc<RefCell<VecDeque<(u64, Step)>>>,
}

impl StepQueue {
    /// Add a step, to run `delay_ms` after the one before it.
    pub(crate) fn push(&self, delay_ms: u64, step: Step) {
        self.steps.borrow_mut().push_back((delay_ms, step));
    }

    /// Add a step to run next, `delay_ms` after the running one.
    pub(crate) fn push_front(&self, delay_ms: u64, step: Step) {
        self.steps.borrow_mut().push_front((delay_ms, step));
    }

    /// Run the steps in order, then `on_done`.
    pub(crate) fn run(&self, on_done: impl FnOnce() + 'static) {
        self.advance(Box::new(on_done));
    }

    fn advance(&self, on_done: Step) {
        let next = self.steps.borrow_mut().pop_front();
        let Some((delay, step)) = next else {
            on_done();
            return;
        };
        let queue = self.clone();
        glib::timeout_add_local_once(Duration::from_millis(delay), move || {
            step();
            queue.advance(on_done);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_counts_failures_and_strict_skips() {
        let mut r = Report::new(true);
        r.check("a", true, String::new);
        r.check("b", false, || "why".into());
        r.skip("c", "nothing here");
        assert_eq!(r.failed(), 2);
        assert!(!r.ok());
        let mut lax = Report::new(false);
        lax.skip("c", "nothing here");
        assert!(lax.ok());
    }
}
