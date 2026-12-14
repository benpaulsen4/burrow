//! What the vault service does outside its own state: the trash, a
//! permanent delete and the question before it, timers and the clock,
//! futures on the main loop, the move's worker thread, holding the
//! application, and two seams for the tests (the messages sent, and a pane
//! a test stands in for). `Vault::open` takes them: the app passes
//! `GioEffects`, and the unit tests pass `test_support::FakeEffects`, so
//! the tests run the same code paths as the app (the asynchronous commits
//! included) without the real trash, a display or real time.

use super::super::window::WinMsg;
use super::WinId;
use super::trashing::TrashEnd;
use burrow_core::fs::ContentHash;
use relm4::adw;
use relm4::gtk::{gio, glib, prelude::*};
use std::any::Any;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::{Duration, Instant};

/// A future that runs on this thread's main loop.
pub(crate) type LocalBoxFuture<T> = Pin<Box<dyn Future<Output = T>>>;

pub(crate) trait Effects: Any {
    /// Whether the location of `abs` has a trash (asked before the toast).
    fn can_trash(&self, abs: &Path) -> bool;
    /// Trash `abs` now, blocking: for quit and for name conflicts, which
    /// need the name free now.
    fn trash_blocking(&self, abs: &Path) -> TrashEnd;
    /// Trash `abs` without blocking the main loop.
    fn trash(&self, abs: PathBuf) -> LocalBoxFuture<TrashEnd>;
    /// Delete `abs` for good (a folder with all it holds). Only after the
    /// user said yes.
    fn delete(&self, abs: PathBuf) -> LocalBoxFuture<TrashEnd>;
    /// "Delete “`name`” Permanently?" in `parent`. No window to ask in is
    /// no.
    fn ask_delete_permanently(
        &self,
        parent: Option<adw::ApplicationWindow>,
        name: String,
    ) -> LocalBoxFuture<bool>;
    /// Run `f` on this thread's main loop.
    fn spawn(&self, f: LocalBoxFuture<()>);
    /// Run a move's batch on a worker thread.
    fn spawn_move_worker(&self, job: Box<dyn FnOnce() + Send>) -> io::Result<()>;
    /// Keep the application alive while the guard lives.
    fn hold_app(&self) -> Option<gio::ApplicationHoldGuard>;
    /// A message is on its way to window `win` (`WinId(0)`: a toast for
    /// whichever window is first, if there is one).
    fn sending(&self, win: WinId, msg: &WinMsg);
    /// What the pane open on `note` last read or wrote, when no window
    /// holds that pane (`None`: ask the window).
    fn pane_base(&self, note: &Path) -> Option<ContentHash>;
    /// Run `f` once on the main loop after `delay`.
    fn after(&self, delay: Duration, f: Box<dyn FnOnce()>);
    /// The time now, for the trash's six seconds.
    fn now(&self) -> Instant;
}

/// The app's effects: GIO, GLib's main loop, threads and the real clock.
pub(crate) struct GioEffects;

impl Effects for GioEffects {
    /// A query that fails (or doesn't answer) says yes: the trash call itself
    /// will say if it can't.
    fn can_trash(&self, abs: &Path) -> bool {
        if no_trash_forced() {
            return false;
        }
        gio::File::for_path(abs)
            .query_info(
                "access::can-trash",
                gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS,
                gio::Cancellable::NONE,
            )
            .map(|i| !i.has_attribute("access::can-trash") || i.boolean("access::can-trash"))
            .unwrap_or(true)
    }

    /// `gio::File::trash`, blocking.
    fn trash_blocking(&self, abs: &Path) -> TrashEnd {
        if no_trash_forced() {
            return TrashEnd::NoTrash;
        }
        classify(gio::File::for_path(abs).trash(gio::Cancellable::NONE))
    }

    fn trash(&self, abs: PathBuf) -> LocalBoxFuture<TrashEnd> {
        Box::pin(async move {
            if no_trash_forced() {
                return TrashEnd::NoTrash;
            }
            let _hold = app_hold();
            classify(
                gio::File::for_path(&abs)
                    .trash_future(glib::Priority::DEFAULT)
                    .await,
            )
        })
    }

    fn delete(&self, abs: PathBuf) -> LocalBoxFuture<TrashEnd> {
        Box::pin(async move {
            let _hold = app_hold();
            match gio::spawn_blocking(move || remove_all(&abs)).await {
                Ok(Ok(())) => TrashEnd::Done,
                Ok(Err(e)) => TrashEnd::Failed(e.to_string()),
                Err(_) => TrashEnd::Failed("the delete panicked".into()),
            }
        })
    }

    fn ask_delete_permanently(
        &self,
        parent: Option<adw::ApplicationWindow>,
        name: String,
    ) -> LocalBoxFuture<bool> {
        Box::pin(async move {
            let Some(win) = parent else {
                return false;
            };
            super::super::dialogs::delete_permanently(&win, &name).await
        })
    }

    fn spawn(&self, f: LocalBoxFuture<()>) {
        glib::spawn_future_local(f);
    }

    fn spawn_move_worker(&self, job: Box<dyn FnOnce() + Send>) -> io::Result<()> {
        // Generous stack: the Markdown parser recurses with the nesting.
        std::thread::Builder::new()
            .name("burrow-move".into())
            .stack_size(8 << 20)
            .spawn(job)
            .map(drop)
    }

    fn hold_app(&self) -> Option<gio::ApplicationHoldGuard> {
        Some(app_hold())
    }

    /// The window gets it; nothing else looks.
    fn sending(&self, _: WinId, _: &WinMsg) {}

    /// Every pane is in a window.
    fn pane_base(&self, _: &Path) -> Option<ContentHash> {
        None
    }

    fn after(&self, delay: Duration, f: Box<dyn FnOnce()>) {
        glib::timeout_add_local_once(delay, f);
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Developer check: `BURROW_TRACE_NO_TRASH=1` makes every location look like
/// one without a trash, for the "Delete Permanently?" flow where no such
/// filesystem can be made.
fn no_trash_forced() -> bool {
    crate::hooks::trace(crate::hooks::Trace::NoTrash)
}

fn classify(r: Result<(), glib::Error>) -> TrashEnd {
    match r {
        Ok(()) => TrashEnd::Done,
        // Already gone (or moved by someone): nothing left to trash.
        Err(e) if e.matches(gio::IOErrorEnum::NotFound) => TrashEnd::Done,
        Err(e) if e.matches(gio::IOErrorEnum::NotSupported) => TrashEnd::NoTrash,
        Err(e) => TrashEnd::Failed(e.message().to_string()),
    }
}

/// Keeps the application alive while a trash, a delete or a move runs on a
/// worker.
fn app_hold() -> gio::ApplicationHoldGuard {
    gio::prelude::ApplicationExtManual::hold(&relm4::main_application())
}

/// Delete for good. Only after the user said yes.
pub(crate) fn remove_all(abs: &Path) -> io::Result<()> {
    let r = match std::fs::symlink_metadata(abs) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(abs),
        Ok(_) => std::fs::remove_file(abs),
        Err(e) => Err(e),
    };
    match r {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
