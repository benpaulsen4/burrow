//! NOTE-07: Move to Trash, E4's question for a folder with files in it,
//! "Delete Permanently?" where there is no trash, and E3's Undo.

use super::{WinCtx, WinMsg, history, item_name};
use crate::app::dialogs;
use crate::app::paths::ident;
use crate::app::vault::{MoveError, TrashError, UndoError, failure_text};
use crate::i18n::{gettext, gettext_f};
use burrow_core::trash::count_files;
use relm4::adw;
use relm4::gtk::{gio, glib};
use std::path::{Path, PathBuf};

/// An item's (device, inode) when a question about it was asked: the
/// answer applies to that item only.
type Ident = Option<(u64, u64)>;

/// What the trash is asked to do.
#[derive(Debug)]
pub enum TrashMsg {
    /// NOTE-07: Move to Trash (`win.trash`, Delete in the tree): a folder
    /// with files asks first (E4).
    Request(PathBuf),
    /// A folder's files were counted on a worker: the count (or why it
    /// couldn't be read) and the folder's ident when the count began.
    Counted(PathBuf, Ident, Result<u64, String>),
    /// E4 was confirmed, for the item with this ident.
    Confirmed(PathBuf, Ident),
    /// "Delete Permanently?" was confirmed (no trash here); same ident.
    DeleteConfirmed(PathBuf, Ident),
    /// Another window trashed (or deleted) this note or folder: if this
    /// window shows a note in it, it moves on.
    Trashed(PathBuf),
    /// E3's Undo took the item back: this window shows `reopen` again if it
    /// still shows `expect`, the note it moved on to.
    Undone {
        reopen: Option<PathBuf>,
        expect: Option<PathBuf>,
    },
}

/// A window's Move to Trash.
#[derive(Debug, Default)]
pub(super) struct TrashFlow {
    /// A folder's files are being counted; another request waits for the
    /// answer.
    counting: bool,
}

impl TrashFlow {
    pub(super) fn update(&mut self, msg: TrashMsg, ctx: &mut impl WinCtx) {
        match msg {
            TrashMsg::Request(rel) => self.request(rel, ctx),
            TrashMsg::Counted(rel, asked, counted) => {
                self.counting = false;
                self.counted(rel, asked, counted, ctx);
            }
            TrashMsg::Confirmed(rel, asked) => {
                if still_the_item(&rel, asked, ctx) {
                    trash_now(rel, ctx);
                }
            }
            TrashMsg::DeleteConfirmed(rel, asked) => {
                if still_the_item(&rel, asked, ctx) {
                    delete_now(rel, ctx);
                }
            }
            TrashMsg::Trashed(gone) => history::leave(&gone, ctx),
            TrashMsg::Undone { reopen, expect } => {
                if let Some(note) = reopen
                    && ctx.shown_rel() == expect
                    && ctx.vault().visible(&note)
                {
                    ctx.open(note);
                }
            }
        }
    }

    /// NOTE-07: Move to Trash on a note or a folder. A folder with files in
    /// it asks first (E4).
    fn request(&mut self, rel: PathBuf, ctx: &mut impl WinCtx) {
        let abs = ctx.vault().root().join(&rel);
        if std::fs::symlink_metadata(&abs).is_ok_and(|m| m.is_dir()) {
            // Counting reads the whole folder: a worker does it, and the
            // answer comes back as `Counted`. Until then, asking again does
            // nothing.
            if self.counting {
                return;
            }
            self.counting = true;
            let asked = ident(&abs);
            let tx = ctx.tx().clone();
            glib::spawn_future_local(async move {
                let counted = gio::spawn_blocking(move || {
                    count_files(&abs).map_err(|e| format!("{}: {e}", abs.display()))
                })
                .await
                .unwrap_or_else(|_| Err("the count panicked".into()));
                tx.send(WinMsg::Trash(TrashMsg::Counted(rel, asked, counted)))
                    .ok();
            });
            return;
        }
        trash_now(rel, ctx);
    }

    /// A folder's count came back: nothing in it trashes at once, files ask
    /// first (E4), and a folder that can't be read is left alone.
    fn counted(
        &mut self,
        rel: PathBuf,
        asked: Ident,
        counted: Result<u64, String>,
        ctx: &mut impl WinCtx,
    ) {
        let name = item_name(&rel);
        let now = || ident(&ctx.vault().root().join(&rel));
        match after_count(&counted, asked, now) {
            AfterCount::Trash => trash_now(rel, ctx),
            AfterCount::CountAgain => self.request(rel, ctx),
            AfterCount::Ask(files) => {
                let (tx, parent) = (ctx.tx().clone(), ctx.sidebar().widget().clone());
                glib::spawn_future_local(async move {
                    if dialogs::trash_folder(&parent, &name, files).await {
                        tx.send(WinMsg::Trash(TrashMsg::Confirmed(rel, asked))).ok();
                    }
                });
            }
            AfterCount::Unreadable => {
                // Not asked, not trashed: nothing is done to what can't be
                // read.
                if let Err(e) = counted {
                    eprintln!("burrow: can't read {e}");
                }
                ctx.toast(gettext_f(
                    "Couldn’t move “{name}” to the trash",
                    &[("name", &name)],
                ));
            }
        }
    }
}

/// What a folder's count comes to.
#[derive(Debug, PartialEq, Eq)]
enum AfterCount {
    /// Nothing in it, and it is still the folder that was counted.
    Trash,
    /// Nothing in it, but it was renamed or replaced meanwhile: what is at
    /// the path now is counted afresh (and nothing happens if nothing is).
    CountAgain,
    /// E4: files in it, so ask first.
    Ask(u64),
    /// It couldn't be read.
    Unreadable,
}

/// `now` reads the ident of what is at the path now, only when it matters.
fn after_count(
    counted: &Result<u64, String>,
    asked: Ident,
    now: impl FnOnce() -> Ident,
) -> AfterCount {
    match counted {
        Ok(0) if asked.is_some() && now() == asked => AfterCount::Trash,
        Ok(0) => AfterCount::CountAgain,
        Ok(files) => AfterCount::Ask(*files),
        Err(_) => AfterCount::Unreadable,
    }
}

/// The answer to E4 or "Delete Permanently?" is for the item that was
/// asked about. If something else is at the path now (replaced, renamed and
/// another taking the name), nothing is done.
fn still_the_item(rel: &Path, asked: Ident, ctx: &impl WinCtx) -> bool {
    if same_item(asked, || ident(&ctx.vault().root().join(rel))) {
        return true;
    }
    ctx.toast(gettext_f(
        "“{name}” changed while you were deciding. Nothing was done.",
        &[("name", &item_name(rel))],
    ));
    false
}

/// Whether the item asked about (`asked`) is what is at its path `now`.
fn same_item(asked: Ident, now: impl FnOnce() -> Ident) -> bool {
    asked.is_some() && now() == asked
}

/// NOTE-07: hide `rel`, move this window off it, and offer Undo (E3). The
/// vault trashes it six seconds later.
fn trash_now(rel: PathBuf, ctx: &mut impl WinCtx) {
    let name = item_name(&rel);
    let before = ctx.shown_rel().filter(|n| n.starts_with(&rel));
    match ctx.vault().trash_item(ctx.id(), &rel) {
        Ok(id) => {
            history::leave(&rel, ctx);
            // The next note shows, but nothing in the tree is selected: a
            // second Delete (or key repeat) must not trash it too.
            ctx.sidebar().clear_selection();
            let expect = ctx.shown_rel();
            trash_toast(id, name, before, expect, ctx);
        }
        Err(TrashError::NoTrash) => ask_delete_permanently(rel, name, ctx),
        Err(TrashError::Busy) => ctx.toast_busy(),
        Err(TrashError::Missing) => {}
    }
}

/// NOTE-07: this location has no trash. Burrow asks; it never deletes for
/// good without the answer.
fn ask_delete_permanently(rel: PathBuf, name: String, ctx: &impl WinCtx) {
    let (tx, parent) = (ctx.tx().clone(), ctx.sidebar().widget().clone());
    let asked = ident(&ctx.vault().root().join(&rel));
    glib::spawn_future_local(async move {
        if dialogs::delete_permanently(&parent, &name).await {
            tx.send(WinMsg::Trash(TrashMsg::DeleteConfirmed(rel, asked)))
                .ok();
        }
    });
}

/// The user agreed to delete `rel` for good.
fn delete_now(rel: PathBuf, ctx: &mut impl WinCtx) {
    match ctx.vault().delete_permanently(ctx.id(), &rel) {
        Ok(()) => {
            history::leave(&rel, ctx);
            ctx.sidebar().clear_selection();
        }
        Err(TrashError::Busy) => ctx.toast_busy(),
        Err(TrashError::Missing | TrashError::NoTrash) => {}
    }
}

/// E3: "“Name” moved to trash", Undo, at high priority so a new deletion
/// replaces the one before (whose trash the vault has just committed).
fn trash_toast(
    id: u64,
    name: String,
    before: Option<PathBuf>,
    expect: Option<PathBuf>,
    ctx: &impl WinCtx,
) {
    let toast = adw::Toast::builder()
        .title(gettext_f("“{name}” moved to trash", &[("name", &name)]))
        .button_label(gettext("Undo"))
        .priority(adw::ToastPriority::High)
        // The trash happens as it goes.
        .timeout(burrow_core::trash::TrashQueue::DELAY.as_secs() as u32)
        .use_markup(false)
        .build();
    let (vault, tx) = (ctx.vault().downgrade(), ctx.tx().clone());
    toast.connect_button_clicked(move |_| {
        let Some(vault) = vault.upgrade() else { return };
        let (before, expect, name, tx) = (before.clone(), expect.clone(), name.clone(), tx.clone());
        // During a move the Undo waits for it (and the trash with it).
        vault.request_undo(id, move |result| {
            let msg = match result {
                Ok(_) => WinMsg::Trash(TrashMsg::Undone {
                    reopen: before,
                    expect,
                }),
                Err(e) => WinMsg::Toast(undo_refused_text(&e, &name)),
            };
            tx.send(msg).ok();
        });
    });
    ctx.toasts().add_toast(toast);
}

/// Why E3's Undo didn't take the item back.
fn undo_refused_text(e: &UndoError, name: &str) -> String {
    match e {
        UndoError::Busy => failure_text(&MoveError::Busy, "", false),
        UndoError::Committing => gettext_f(
            "“{name}” is already on its way to the trash",
            &[("name", name)],
        ),
        UndoError::Committed => gettext_f(
            "“{name}” is already in the trash. You can restore it from Files.",
            &[("name", name)],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const A: Ident = Some((1, 10));
    const B: Ident = Some((1, 11));

    // E4: an empty folder trashes at once, but only the folder that was
    // counted; files ask first; an unreadable folder is left alone.
    #[test]
    fn a_counted_folder_trashes_asks_counts_again_or_stays() {
        let read = Cell::new(false);
        let after = |counted: Result<u64, String>, asked, now| {
            read.set(false);
            let to = after_count(&counted, asked, || {
                read.set(true);
                now
            });
            (to, read.get())
        };
        assert_eq!(after(Ok(0), A, A), (AfterCount::Trash, true));
        // Replaced meanwhile, gone, or never read: counted afresh.
        assert_eq!(after(Ok(0), A, B), (AfterCount::CountAgain, true));
        assert_eq!(after(Ok(0), A, None), (AfterCount::CountAgain, true));
        assert_eq!(after(Ok(0), None, None), (AfterCount::CountAgain, false));
        // The path is read again only for an empty folder.
        assert_eq!(after(Ok(3), A, B), (AfterCount::Ask(3), false));
        assert_eq!(
            after(Err("x: denied".into()), A, A),
            (AfterCount::Unreadable, false)
        );
    }

    // An answer is for the item asked about: a folder replaced or renamed
    // away while E4 or "Delete Permanently?" was up is left alone.
    #[test]
    fn an_answer_is_for_the_item_asked_about() {
        assert!(same_item(A, || A));
        assert!(!same_item(A, || B));
        assert!(!same_item(A, || None));
        // Nothing could be read when it was asked: never.
        assert!(!same_item(None, || None));
    }

    #[test]
    fn a_refused_undo_says_why() {
        assert_eq!(
            undo_refused_text(&UndoError::Busy, "Plan"),
            "Still updating links. Try again in a moment."
        );
        assert_eq!(
            undo_refused_text(&UndoError::Committing, "Plan"),
            "“Plan” is already on its way to the trash"
        );
        assert_eq!(
            undo_refused_text(&UndoError::Committed, "Plan"),
            "“Plan” is already in the trash. You can restore it from Files."
        );
    }
}
