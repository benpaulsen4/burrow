//! NAV-07: Back and Forward through a window's history, and where a window
//! goes when its note goes (closed, trashed): the history, then the vault's
//! recent list, then the empty state.
//!
//! The history itself is the window's (`Nav::history`): opening a note,
//! a rename and a removal change it too, and a rename can happen while a
//! step saves the note it leaves.

use super::WinMsg;
use burrow_core::history::{History, Step};
use std::path::{Path, PathBuf};

/// What the history is asked to do.
#[derive(Debug)]
pub enum HistoryMsg {
    /// Alt+Left (`win.back`).
    Back,
    /// Alt+Right (`win.forward`).
    Forward,
    /// The vault deleted an empty note: it leaves this window's history.
    Removed(PathBuf),
}

/// What the history needs from its window.
pub(super) trait Nav {
    fn history(&mut self) -> &mut History;
    fn shown_rel(&self) -> Option<PathBuf>;
    /// An Unsaved Changes question is open.
    fn confirming(&self) -> bool;
    /// The note exists, and isn't hidden (a pending trash).
    fn visible(&self, rel: &Path) -> bool;
    /// Another window has the note (WIN-01).
    fn open_elsewhere(&self, rel: &Path) -> bool;
    /// Show `rel` in a fresh pane; false if it didn't show.
    fn show(&mut self, rel: &Path) -> bool;
    /// FILE-02: the shown note is saved first; false if it can't be left
    /// (`redo` is sent once Unsaved Changes is settled).
    fn leave_ok(&mut self, redo: WinMsg) -> bool;
    /// WIN-04: the window is below 600 sp, with separate pages.
    fn narrow(&self) -> bool;
    /// A narrow window shows its note page (not its sidebar page).
    fn note_page_shows(&self) -> bool;
    /// The page the split view shows once the widgets have caught up: the
    /// note (`true`) or the sidebar.
    fn want_content(&mut self, content: bool);
    /// The shown note is given up: no autosave, no save toast, and its
    /// pane never saves again.
    fn discard_shown(&mut self);
    /// The most recent note no window has open.
    fn recent_unopened(&self) -> Option<PathBuf>;
    /// WIN-05: no note, so the empty state.
    fn show_empty(&mut self);
}

pub(super) fn update(msg: HistoryMsg, ctx: &mut impl Nav) {
    match msg {
        HistoryMsg::Back => step(true, ctx),
        HistoryMsg::Forward => step(false, ctx),
        HistoryMsg::Removed(gone) => ctx.history().remove(&gone),
    }
}

/// NAV-07: Back (`back`) or Forward to the nearest note that can show.
/// Notes that are gone are dropped from the history; notes another window
/// has are skipped and stay in it, without bringing that window forward
/// (§20). The note that shows is popped only once it does.
fn step(back: bool, ctx: &mut impl Nav) {
    // Not behind an open Unsaved Changes dialog, and not for nothing: with
    // no note to go to, the note isn't saved or asked about.
    if ctx.confirming() {
        return;
    }
    let history = std::mem::take(ctx.history());
    let reachable = history.target(back, |rel| ctx.visible(rel) && !ctx.open_elsewhere(rel));
    *ctx.history() = history;
    if !reachable {
        // WIN-04: Alt+Left at the top of history, on a narrow window's note
        // page, goes back to the sidebar page (§20).
        if back && ctx.narrow() && ctx.note_page_shows() {
            ctx.want_content(false);
        }
        return;
    }
    let redo = WinMsg::History(if back {
        HistoryMsg::Back
    } else {
        HistoryMsg::Forward
    });
    if !ctx.leave_ok(redo) {
        return;
    }
    let cur = ctx.shown_rel();
    let mut history = std::mem::take(ctx.history());
    let try_show = |rel: &Path| try_show_step(rel, ctx);
    if back {
        history.back(cur.as_deref(), try_show);
    } else {
        history.forward(cur.as_deref(), try_show);
    }
    *ctx.history() = history;
    ctx.want_content(true);
}

/// NOTE-07: `gone` (a note or a folder) was trashed: a window showing a
/// note in it moves on to the most recently viewed other note (this
/// window's history, then the vault's recent list), or the empty state.
/// Edits in the deleted note are given up silently: the user chose to
/// delete it.
pub(super) fn leave(gone: &Path, ctx: &mut impl Nav) {
    let Some(cur) = ctx.shown_rel() else { return };
    if !cur.starts_with(gone) {
        return;
    }
    // A discarded pane never saves, and isn't "blank" either, so showing
    // the next note can't delete the file out from under the trash.
    ctx.discard_shown();
    let mut history = std::mem::take(ctx.history());
    let shown = history.back(None, |rel| try_show_step(rel, ctx));
    *ctx.history() = history;
    if !shown {
        show_next_or_empty(ctx);
    }
}

/// The note went (closed, trashed): the most recent one that isn't open
/// elsewhere, or the empty state.
pub(super) fn show_next_or_empty(ctx: &mut impl Nav) {
    if let Some(next) = ctx.recent_unopened()
        && ctx.show(&next)
    {
        return;
    }
    ctx.show_empty();
    // WIN-04: with no note left, a narrow window shows its sidebar page,
    // where another is chosen (§20).
    if ctx.narrow() {
        ctx.want_content(false);
    }
}

/// One entry of the history, for `History::back` and `forward`: gone from
/// the vault, or another window has it (it is skipped, not asked for), or
/// shown here.
fn try_show_step(rel: &Path, ctx: &mut impl Nav) -> Step {
    let (visible, elsewhere) = (ctx.visible(rel), ctx.open_elsewhere(rel));
    step_for(visible, elsewhere, || ctx.show(rel))
}

/// What showing a history entry comes to: a note that is gone isn't tried,
/// nor is one another window has; `show` runs for the rest.
fn step_for(visible: bool, open_elsewhere: bool, show: impl FnOnce() -> bool) -> Step {
    if !visible {
        Step::Gone
    } else if open_elsewhere || !show() {
        Step::Skip
    } else {
        Step::Shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::collections::BTreeSet;

    // NAV-07: what stepping through the history does with each entry.
    #[test]
    fn a_history_entry_is_gone_skipped_or_shown() {
        let tried = Cell::new(false);
        let step = |visible, elsewhere, shows| {
            tried.set(false);
            let step = step_for(visible, elsewhere, || {
                tried.set(true);
                shows
            });
            (step, tried.get())
        };
        // Gone from the vault: dropped, and never opened.
        assert_eq!(step(false, false, true), (Step::Gone, false));
        assert_eq!(step(false, true, true), (Step::Gone, false));
        // Another window has it: kept, and never opened.
        assert_eq!(step(true, true, true), (Step::Skip, false));
        // It can't be read: kept, after trying.
        assert_eq!(step(true, false, false), (Step::Skip, true));
        assert_eq!(step(true, false, true), (Step::Shown, true));
    }

    /// A window, as far as its history sees it.
    #[derive(Default)]
    struct Fake {
        history: History,
        shown: Option<PathBuf>,
        confirming: bool,
        gone: BTreeSet<PathBuf>,
        elsewhere: BTreeSet<PathBuf>,
        unreadable: BTreeSet<PathBuf>,
        /// Unsaved changes that can't be written: leaving asks.
        stuck: bool,
        narrow: bool,
        note_page: bool,
        recent: Option<PathBuf>,
        /// What happened, in order.
        log: Vec<String>,
    }

    impl Fake {
        fn at(shown: &str, visited: &[&str]) -> Fake {
            let mut f = Fake::default();
            for v in visited {
                f.history.visit(Some(Path::new(v)));
            }
            f.shown = Some(shown.into());
            f
        }
    }

    impl Nav for Fake {
        fn history(&mut self) -> &mut History {
            &mut self.history
        }
        fn shown_rel(&self) -> Option<PathBuf> {
            self.shown.clone()
        }
        fn confirming(&self) -> bool {
            self.confirming
        }
        fn visible(&self, rel: &Path) -> bool {
            !self.gone.contains(rel)
        }
        fn open_elsewhere(&self, rel: &Path) -> bool {
            self.elsewhere.contains(rel)
        }
        fn show(&mut self, rel: &Path) -> bool {
            self.log.push(format!("show {}", rel.display()));
            if self.unreadable.contains(rel) {
                return false;
            }
            self.shown = Some(rel.into());
            true
        }
        fn leave_ok(&mut self, redo: WinMsg) -> bool {
            let redo = match redo {
                WinMsg::History(HistoryMsg::Back) => "back",
                WinMsg::History(HistoryMsg::Forward) => "forward",
                _ => "other",
            };
            self.log.push(format!("leave (redo {redo})"));
            !self.stuck
        }
        fn narrow(&self) -> bool {
            self.narrow
        }
        fn note_page_shows(&self) -> bool {
            self.note_page
        }
        fn want_content(&mut self, content: bool) {
            self.log
                .push(format!("page {}", if content { "note" } else { "sidebar" }));
        }
        fn discard_shown(&mut self) {
            self.log.push("discard".into());
        }
        fn recent_unopened(&self) -> Option<PathBuf> {
            self.recent.clone()
        }
        fn show_empty(&mut self) {
            self.log.push("empty".into());
            self.shown = None;
        }
    }

    #[test]
    fn back_saves_the_note_it_leaves_then_shows_the_one_before() {
        let mut w = Fake::at("c.md", &["a.md", "b.md"]);
        update(HistoryMsg::Back, &mut w);
        assert_eq!(w.log, ["leave (redo back)", "show b.md", "page note"]);
        assert_eq!(w.shown.as_deref(), Some(Path::new("b.md")));
        // And Forward comes back.
        w.log.clear();
        update(HistoryMsg::Forward, &mut w);
        assert_eq!(w.log, ["leave (redo forward)", "show c.md", "page note"]);
    }

    #[test]
    fn a_step_skips_what_is_gone_or_open_elsewhere() {
        let mut w = Fake::at("d.md", &["a.md", "b.md", "c.md"]);
        w.gone.insert("c.md".into());
        w.elsewhere.insert("b.md".into());
        update(HistoryMsg::Back, &mut w);
        // Neither is tried: only a.md is shown.
        assert_eq!(w.log, ["leave (redo back)", "show a.md", "page note"]);
        // b.md stays in the history, behind a.md; c.md is dropped.
        w.elsewhere.clear();
        w.log.clear();
        update(HistoryMsg::Forward, &mut w);
        assert_eq!(w.log, ["leave (redo forward)", "show b.md", "page note"]);
    }

    #[test]
    fn with_nowhere_to_go_the_note_is_not_saved_or_asked_about() {
        let mut w = Fake::at("b.md", &[]);
        update(HistoryMsg::Back, &mut w);
        assert!(w.log.is_empty());
        // Only gone or taken notes behind it: the same.
        let mut w = Fake::at("c.md", &["a.md", "b.md"]);
        w.gone.insert("a.md".into());
        w.elsewhere.insert("b.md".into());
        update(HistoryMsg::Back, &mut w);
        assert!(w.log.is_empty());
    }

    // WIN-04 (§20): Alt+Left at the top of history, on a narrow window's note
    // page, goes to the sidebar page; Alt+Right never does.
    #[test]
    fn back_at_the_top_of_a_narrow_window_goes_to_the_sidebar_page() {
        let mut w = Fake::at("b.md", &[]);
        (w.narrow, w.note_page) = (true, true);
        update(HistoryMsg::Back, &mut w);
        assert_eq!(w.log, ["page sidebar"]);
        w.log.clear();
        update(HistoryMsg::Forward, &mut w);
        assert!(w.log.is_empty());
        // On the sidebar page already: nothing.
        w.note_page = false;
        update(HistoryMsg::Back, &mut w);
        assert!(w.log.is_empty());
    }

    #[test]
    fn a_step_waits_for_unsaved_changes() {
        // An Unsaved Changes question is open: nothing at all.
        let mut w = Fake::at("b.md", &["a.md"]);
        w.confirming = true;
        update(HistoryMsg::Back, &mut w);
        assert!(w.log.is_empty());
        // The note can't be saved: the question is asked (and Back sent
        // again once it is settled); nothing shows meanwhile.
        let mut w = Fake::at("b.md", &["a.md"]);
        w.stuck = true;
        update(HistoryMsg::Back, &mut w);
        assert_eq!(w.log, ["leave (redo back)"]);
        assert_eq!(w.shown.as_deref(), Some(Path::new("b.md")));
    }

    #[test]
    fn a_removed_note_leaves_the_history() {
        let mut w = Fake::at("b.md", &["a.md"]);
        update(HistoryMsg::Removed("a.md".into()), &mut w);
        update(HistoryMsg::Back, &mut w);
        assert!(w.log.is_empty());
    }

    // NOTE-07: a trashed note's window goes back through its history, then
    // the recent list, then the empty state.
    #[test]
    fn a_window_whose_note_is_trashed_moves_on() {
        // A note in the trashed folder: the one before it shows, unsaved.
        let mut w = Fake::at("Work/b.md", &["a.md"]);
        leave(Path::new("Work"), &mut w);
        assert_eq!(w.log, ["discard", "show a.md"]);
        // A note elsewhere: nothing.
        let mut w = Fake::at("b.md", &["a.md"]);
        leave(Path::new("Work"), &mut w);
        assert!(w.log.is_empty());
        // No history: the vault's most recent note no window has.
        let mut w = Fake::at("b.md", &[]);
        w.recent = Some("r.md".into());
        leave(Path::new("b.md"), &mut w);
        assert_eq!(w.log, ["discard", "show r.md"]);
        // Nothing to show: the empty state, and a narrow window's sidebar
        // page.
        let mut w = Fake::at("b.md", &["a.md"]);
        w.unreadable.insert("a.md".into());
        w.narrow = true;
        leave(Path::new("b.md"), &mut w);
        assert_eq!(w.log, ["discard", "show a.md", "empty", "page sidebar"]);
    }
}
