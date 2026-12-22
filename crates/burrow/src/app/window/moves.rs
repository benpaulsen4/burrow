//! Moves and renames (NOTE-04 to NOTE-06, NAV-02, NAV-03): the title
//! field's rename, a folder's rename popover, New Folder, Move To… and a
//! drop on the tree, and E2's "Updated links" toast with its Undo.

use super::{PendingFocus, Route, WinCtx, WinMsg, item_name};
use crate::app::folder_popover;
use crate::app::move_dialog::{self, MoveDialog};
use crate::app::sidebar::can_drop;
use crate::app::vault::{
    FolderError, MoveError, MoveOutcome, RenameFailure, failure_text, missed_text, skipped_text,
    undo_failure_text, updated_text,
};
use crate::i18n::{gettext, gettext_f};
use crate::note_header::TitleEvent;
use burrow_core::title::{self, of_path};
use relm4::adw::prelude::*;
use relm4::gtk::glib;
use relm4::{Controller, adw};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

/// What moves and renames are asked to do.
#[derive(Debug)]
pub enum MoveMsg {
    /// The title field of the pane with this serial (a message from a pane
    /// that has since been replaced is ignored).
    Title(u32, TitleEvent),
    /// A title rename's worker is done (NOTE-04). Boxed: `RenameFailure`
    /// and the outcome are large.
    TitleMoved {
        from: PathBuf,
        explicit: bool,
        result: Box<Result<(PathBuf, MoveOutcome), RenameFailure>>,
    },
    /// F2 on a note in the tree: open it (unless it is open), then the
    /// title.
    RenameRow(PathBuf),
    /// `win.rename-item` (D1, D2): rename a note (its title field) or a
    /// folder (its popover).
    RenameItem(PathBuf),
    /// `win.rename-folder`, and F2 on a folder row (NAV-03): the folder's
    /// rename popover, over its row.
    RenameFolder(PathBuf),
    /// `win.new-folder`: the New Folder popover, over a placeholder row in
    /// this folder (empty: the vault root).
    NewFolder(PathBuf),
    /// `win.move-to`: the Move To… dialog for a note or folder.
    MoveTo(PathBuf),
    /// The Move To… dialog closed.
    MoveToClosed,
    /// Move `from` (a note or folder) into the folder `into` (empty: the
    /// vault root): Move To… and a drop on the tree (NOTE-06).
    Into { from: PathBuf, into: PathBuf },
    /// A folder rename's or a move's worker is done. `into` is the folder
    /// the item went into, to open it in this window's tree.
    Done {
        what: String,
        rename: bool,
        into: Option<PathBuf>,
        result: Box<Result<MoveOutcome, MoveError>>,
    },
    /// A move has been running for half a second: "Updating links…".
    Slow,
    /// A leave or close was refused because a move is renaming this
    /// window's note and its edits can't be saved yet.
    Held,
    /// The vault renamed or moved a note or a folder
    /// (`Vault::path_renamed`): this window's note and history follow.
    PathRenamed { from: PathBuf, to: PathBuf },
    /// Several renames at once (VLT-08), applied simultaneously.
    PathsRenamed(Vec<(PathBuf, PathBuf)>),
}

/// A window's moves and renames.
#[derive(Default)]
pub(super) struct MoveFlow {
    /// NAV-02: the Move To… dialog while it is open.
    dialog: Option<Controller<MoveDialog>>,
    /// "Updating links…" while a slow move runs.
    progress: Option<adw::Toast>,
    /// The "can't be used" toast while it is up: a new one replaces it.
    char_toast: Option<adw::Toast>,
}

impl MoveFlow {
    pub(super) fn update(
        &mut self,
        msg: MoveMsg,
        ctx: &mut impl WinCtx,
        root: &adw::ApplicationWindow,
    ) {
        match msg {
            MoveMsg::Title(serial, ev) if serial == ctx.serial() => self.title_event(ev, ctx),
            MoveMsg::Title(..) => {}
            MoveMsg::TitleMoved {
                from,
                explicit,
                result,
            } => self.title_moved(from, explicit, *result, ctx),
            MoveMsg::RenameRow(rel) => rename_note_row(rel, ctx),
            MoveMsg::RenameItem(rel) => {
                if ctx.sidebar().folder_item(&rel).is_some() {
                    rename_folder(rel, ctx);
                } else {
                    rename_note_row(rel, ctx);
                }
            }
            MoveMsg::RenameFolder(rel) => rename_folder(rel, ctx),
            MoveMsg::NewFolder(parent) => new_folder(parent, ctx),
            MoveMsg::MoveTo(rel) => self.move_to(rel, ctx, root),
            MoveMsg::MoveToClosed => self.dialog = None,
            MoveMsg::Into { from, into } => start_move(from, into, ctx),
            MoveMsg::Done {
                what,
                rename,
                into,
                result,
            } => self.move_done(what, rename, into, *result, ctx),
            MoveMsg::Slow => self.move_is_slow(ctx),
            MoveMsg::Held => ctx.toast_busy(),
            MoveMsg::PathRenamed { from, to } => ctx.apply_renamed(&[(from, to)]),
            MoveMsg::PathsRenamed(pairs) => ctx.apply_renamed(&pairs),
        }
    }

    /// NOTE-01, NOTE-04: what the title field asks for.
    fn title_event(&mut self, ev: TitleEvent, ctx: &mut impl WinCtx) {
        let Some(rel) = ctx.shown_rel() else { return };
        let header = match ctx.shown().borrow().as_ref() {
            Some(p) => p.header().clone(),
            None => return,
        };
        let taken = gettext("A note with this name already exists");
        match ev {
            TitleEvent::Entered => {
                let siblings = ctx.vault().siblings(&rel).ok().map(|s| (rel, s));
                *ctx.siblings() = siblings;
            }
            TitleEvent::Refused(msg) => {
                // Replaces the last one, so holding a key doesn't stack them.
                if let Some(t) = self.char_toast.take() {
                    t.dismiss();
                }
                let t = adw::Toast::builder().title(msg).use_markup(false).build();
                ctx.toasts().add_toast(t.clone());
                self.char_toast = Some(t);
            }
            TitleEvent::Typing(text) => {
                if !matches!(ctx.siblings(), Some((r, _)) if *r == rel) {
                    let siblings = ctx.vault().siblings(&rel).ok().map(|s| (rel.clone(), s));
                    *ctx.siblings() = siblings;
                }
                let siblings = ctx.siblings();
                let names = siblings.as_ref().map_or(&[][..], |(_, s)| &s[..]);
                match title::check_rename(&text, names) {
                    Err(title::RenameError::Taken) => header.set_error(Some(&taken)),
                    _ => header.set_error(None),
                }
            }
            TitleEvent::Commit { text, explicit } => {
                // Surrounding space isn't part of a title.
                let text = text.trim().to_string();
                if text == of_path(&rel) {
                    // Enter on the title as it is keeps it for good.
                    if explicit {
                        ctx.vault().fix_title(&rel);
                        if let Some(p) = ctx.shown().borrow().as_ref() {
                            header.set_title(&p.name(), false);
                        }
                        focus_body_now(ctx);
                    }
                    return;
                }
                // NOTE-04, NOTE-05: a title the user commits rewrites the
                // links to the note (an auto-title rename never does). The
                // work runs on a worker: `TitleMoved` finishes it.
                let tx = ctx.tx().clone();
                let from = rel.clone();
                let started = ctx
                    .vault()
                    .rename_note_rewriting(&rel, &text, move |result| {
                        tx.send(WinMsg::Move(MoveMsg::TitleMoved {
                            from,
                            explicit,
                            result: Box::new(result),
                        }))
                        .ok();
                    });
                match started {
                    Ok(()) => watch_slow(ctx.tx().clone()),
                    Err(e) => match refusal(&e, explicit, &rel) {
                        Refusal::Field(Some(msg)) => header.set_error(Some(&msg)),
                        Refusal::Field(None) => {}
                        Refusal::Revert => {
                            header.revert();
                            toast_rename_failure(&e, &rel, ctx);
                            if explicit {
                                focus_body_now(ctx);
                            }
                        }
                    },
                }
            }
        }
    }

    /// NAV-02, NOTE-06: the Move To… dialog for a note or folder.
    fn move_to(&mut self, rel: PathBuf, ctx: &mut impl WinCtx, root: &adw::ApplicationWindow) {
        // One at a time: a second controller would replace the first, whose
        // dialog would still be up with nobody to hear it close.
        if self.dialog.is_some() {
            return;
        }
        if rel.as_os_str().is_empty()
            || std::fs::symlink_metadata(ctx.vault().root().join(&rel)).is_err()
        {
            return;
        }
        // As rename and New Folder: not while a move runs.
        if ctx.vault().move_running() {
            ctx.toast_busy();
            return;
        }
        let file = rel
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (vault, from) = (ctx.vault().downgrade(), rel.clone());
        self.dialog = Some(MoveDialog::present(
            root,
            move_dialog::Init {
                name: item_name(&rel),
                from: rel,
                folders: ctx.vault().tree().folders(),
                taken: Box::new(move |folder| {
                    vault
                        .upgrade()
                        .and_then(|v| v.entry_names(folder).ok())
                        .is_some_and(|names| burrow_core::title::is_taken(&file, names))
                }),
            },
            ctx.tx(),
            move |out| match out {
                move_dialog::Output::Chosen(into) => WinMsg::Move(MoveMsg::Into {
                    from: from.clone(),
                    into,
                }),
                move_dialog::Output::Closed => WinMsg::Move(MoveMsg::MoveToClosed),
            },
        ));
    }

    /// A folder rename or a move is done: E2's toast, or why not.
    fn move_done(
        &mut self,
        what: String,
        rename: bool,
        into: Option<PathBuf>,
        result: Result<MoveOutcome, MoveError>,
        ctx: &mut impl WinCtx,
    ) {
        self.end_progress();
        match result {
            Ok(outcome) => {
                // Show where it went, in this window's tree.
                if let Some(dir) = into {
                    ctx.sidebar().expand_to(&dir);
                }
                report_move(outcome, ctx);
            }
            Err(e) => move_failed(&e, &what, rename, ctx),
        }
    }

    fn move_is_slow(&mut self, ctx: &impl WinCtx) {
        if ctx.vault().move_running() && self.progress.is_none() {
            let t = adw::Toast::builder()
                .title(gettext("Updating links…"))
                // Until the result replaces it.
                .timeout(0)
                .use_markup(false)
                .build();
            ctx.toasts().add_toast(t.clone());
            self.progress = Some(t);
        }
    }

    fn end_progress(&mut self) {
        if let Some(t) = self.progress.take() {
            t.dismiss();
        }
    }

    /// The worker is done with a title rename (NOTE-04).
    fn title_moved(
        &mut self,
        from: PathBuf,
        explicit: bool,
        result: Result<(PathBuf, MoveOutcome), RenameFailure>,
        ctx: &mut impl WinCtx,
    ) {
        self.end_progress();
        let header = ctx.shown().borrow().as_ref().map(|p| p.header().clone());
        match result {
            Ok((to, outcome)) => {
                ctx.vault().fix_title(&to);
                ctx.apply_renamed(&[(from, to)]);
                report_move(outcome, ctx);
            }
            Err(e) => {
                if let Some(h) = &header {
                    h.revert();
                }
                toast_rename_failure(&e, &from, ctx);
            }
        }
        // Through `after_update`, which never focuses a note page that is
        // off screen (WIN-04): the user may have gone back meanwhile.
        if explicit && ctx.shown().borrow().is_some() {
            ctx.set_focus(PendingFocus::Body);
        }
    }
}

/// The note's body takes the focus now.
fn focus_body_now(ctx: &impl WinCtx) {
    if let Some(p) = ctx.shown().borrow().as_ref() {
        p.grab_focus();
    }
}

/// If the move is still running after half a second, say so.
fn watch_slow(tx: relm4::Sender<WinMsg>) {
    glib::timeout_add_local_once(Duration::from_millis(500), move || {
        tx.send(WinMsg::Move(MoveMsg::Slow)).ok();
    });
}

/// F2 on a note row, and Rename… in its menu (D1): open the note (unless it
/// is open) and focus its title.
fn rename_note_row(rel: PathBuf, ctx: &mut impl WinCtx) {
    match ctx.route(&rel, false) {
        Route::Here => ctx.focus_title(),
        Route::Owner(owner) => {
            // Another window has it: bring it forward, title first.
            ctx.vault().present(owner);
            ctx.vault().send(owner, WinMsg::RenameNote);
            ctx.sidebar().select(ctx.shown_rel().as_deref());
        }
        Route::Open | Route::NewWindow => {
            if ctx.open(rel) {
                ctx.focus_title();
            }
        }
    }
}

/// NAV-03, NAV-02: the rename popover over a folder's row. The rename is a
/// move (`Vault::move_item`), so links to what is in the folder follow.
fn rename_folder(rel: PathBuf, ctx: &mut impl WinCtx) {
    let Some(item) = ctx.sidebar().folder_item(&rel) else {
        return;
    };
    if ctx.vault().move_running() {
        ctx.toast_busy();
        return;
    }
    let old = item.name();
    let parent = rel.parent().map(Path::to_path_buf).unwrap_or_default();
    let siblings = other_names(ctx.vault().entry_names(&parent).unwrap_or_default(), &old);
    let (vault, tx) = (ctx.vault().downgrade(), ctx.tx().clone());
    let (row, name) = (item.clone(), old.clone());
    let side = ctx.sidebar().clone();
    let popover = folder_popover::build(folder_popover::Init {
        text: old.clone(),
        button: gettext("Rename"),
        siblings,
        commit: Box::new(move |new| {
            if new == name {
                return Ok(());
            }
            let Some(vault) = vault.upgrade() else {
                return Err(gettext("Couldn’t rename the folder"));
            };
            // Where the folder is now: another window may have moved it.
            let from = row.rel();
            let to = from.with_file_name(new);
            let (done, what) = (tx.clone(), name.clone());
            vault
                .move_item(&from, &to, move |result| {
                    done.send(WinMsg::Move(MoveMsg::Done {
                        what,
                        rename: true,
                        into: None,
                        result: Box::new(result),
                    }))
                    .ok();
                })
                .map_err(|e| failure_text(&e, &name, true))?;
            watch_slow(tx.clone());
            Ok(())
        }),
        closed: Box::new(move || side.popover_closed()),
    });
    ctx.sidebar().popup_over(&item, &popover, || {});
}

/// The names a folder's rename can't take: its siblings'. Its own name
/// isn't a clash (a case-only rename is legal).
fn other_names(mut siblings: Vec<String>, own: &str) -> Vec<String> {
    if let Some(at) = siblings.iter().position(|n| *n == own) {
        siblings.remove(at);
    }
    siblings
}

/// NAV-02: the New Folder popover, over a stand-in row for the folder in
/// `parent`.
fn new_folder(parent: PathBuf, ctx: &mut impl WinCtx) {
    if ctx.vault().move_running() {
        ctx.toast_busy();
        return;
    }
    let sidebar = ctx.sidebar().clone();
    let Some(placeholder) = sidebar.begin_new_folder(&parent) else {
        return;
    };
    let placeholder = Rc::new(placeholder);
    let item = sidebar.placeholder_item(&placeholder);
    let siblings = ctx.vault().entry_names(&parent).unwrap_or_default();
    let (vault, side, ph) = (
        ctx.vault().downgrade(),
        sidebar.clone(),
        placeholder.clone(),
    );
    let popover = folder_popover::build(folder_popover::Init {
        text: String::new(),
        button: gettext("Create"),
        siblings,
        commit: Box::new(move |name| {
            let Some(vault) = vault.upgrade() else {
                return Err(gettext("Couldn’t create the folder"));
            };
            match vault.create_folder(&ph.parent(), name) {
                Ok(rel) => {
                    // Where the next New Note goes (NOTE-02).
                    side.select_row(&rel);
                    Ok(())
                }
                Err(e) => Err(folder_error_text(&e)),
            }
        }),
        closed: {
            let (side, ph) = (sidebar.clone(), placeholder.clone());
            Box::new(move || {
                side.end_new_folder(&ph);
                side.popover_closed();
            })
        },
    });
    let (side, ph) = (sidebar.clone(), placeholder);
    sidebar.popup_over(&item, &popover, move || side.end_new_folder(&ph));
}

/// Why New Folder failed, for under the popover's entry.
fn folder_error_text(e: &FolderError) -> String {
    match e {
        FolderError::Busy => failure_text(&MoveError::Busy, "", false),
        FolderError::Taken => gettext("This name is already taken"),
        FolderError::Invalid => gettext("This name can’t be used"),
        FolderError::Io(e) => {
            eprintln!("burrow: can't create the folder: {e}");
            gettext("Couldn’t create the folder")
        }
    }
}

/// NOTE-06: move `from` into the folder `into` (Move To…, a drop). The
/// worker's result comes back as `Done`.
fn start_move(from: PathBuf, into: PathBuf, ctx: &mut impl WinCtx) {
    let Some(file) = from.file_name() else { return };
    if !can_drop(&from, &into) {
        return;
    }
    let to = into.join(file);
    let what = item_name(&from);
    let (tx, w, dir) = (ctx.tx().clone(), what.clone(), into.clone());
    let started = ctx.vault().move_item(&from, &to, move |result| {
        tx.send(WinMsg::Move(MoveMsg::Done {
            what: w,
            rename: false,
            into: Some(dir),
            result: Box::new(result),
        }))
        .ok();
    });
    match started {
        Ok(()) => watch_slow(ctx.tx().clone()),
        Err(e) => move_failed(&e, &what, false, ctx),
    }
}

/// The toast for a refused or failed move. The ones that say the vault may
/// be partly changed stay up longer.
fn move_failed(e: &MoveError, what: &str, rename: bool, ctx: &impl WinCtx) {
    if let MoveError::Rename(io) = e {
        eprintln!("burrow: can't move {what}: {io}");
    }
    toast_failure(
        failure_text(e, what, rename),
        may_have_changed_vault(e),
        ctx,
    );
}

/// A failure toast; `long` for the ones that say the vault may be partly
/// changed, which stay up longer.
fn toast_failure(msg: String, long: bool, ctx: &impl WinCtx) {
    ctx.toasts().add_toast(
        adw::Toast::builder()
            .title(msg)
            .timeout(if long { 10 } else { 5 })
            .use_markup(false)
            .build(),
    );
}

/// Whether a failed move says the vault may be partly changed.
fn may_have_changed_vault(e: &MoveError) -> bool {
    matches!(
        e,
        MoveError::Links {
            unrestored: true,
            ..
        } | MoveError::PartlyMoved { .. }
    )
}

/// The toast for a refused or failed title rename, if it needs one.
fn toast_rename_failure(e: &RenameFailure, rel: &Path, ctx: &impl WinCtx) {
    if let Some(msg) = rename_failure_text(e, rel) {
        let long = matches!(e, RenameFailure::Move(m) if may_have_changed_vault(m));
        toast_failure(msg, long, ctx);
    }
}

/// The toast for a refused or failed title rename, if it needs one: a title
/// that is invalid or taken only reverts the field.
fn rename_failure_text(e: &RenameFailure, rel: &Path) -> Option<String> {
    let name = of_path(rel);
    match e {
        RenameFailure::Title(_) | RenameFailure::Move(MoveError::Taken) => None,
        RenameFailure::Move(m) => {
            if let MoveError::Rename(io) = m {
                eprintln!("burrow: can't rename {}: {io}", rel.display());
            }
            Some(match m {
                // The note changed under the rename, not a move gone wrong:
                // `failure_text`'s words for these are about moves.
                MoveError::Invalid | MoveError::Changed => {
                    gettext_f("Couldn’t rename “{name}”", &[("name", &name)])
                }
                m => failure_text(m, &name, true),
            })
        }
    }
}

/// What a title the vault wouldn't rename to does to the field.
#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    /// The text stays, to be fixed or tried again, with this error under
    /// it.
    Field(Option<String>),
    /// The field goes back to the note's name, and a toast says why (if
    /// anything needs saying).
    Revert,
}

/// Enter on a taken name stays in the field to be fixed (leaving it
/// reverts); Enter while the vault is busy keeps what was typed and says
/// why, so it can be tried again. Anything else reverts.
fn refusal(e: &RenameFailure, explicit: bool, rel: &Path) -> Refusal {
    match e {
        e if explicit && e.is_taken() => {
            Refusal::Field(Some(gettext("A note with this name already exists")))
        }
        RenameFailure::Move(MoveError::Indexing | MoveError::Busy) if explicit => {
            Refusal::Field(rename_failure_text(e, rel))
        }
        _ => Refusal::Revert,
    }
}

/// E2 (NOTE-05): "Updated links in N notes" with Undo, after a rename or
/// move that rewrote links. Nothing shows for N = 0.
fn report_move(outcome: MoveOutcome, ctx: &impl WinCtx) {
    // Never silent: an open note the move couldn't rewrite is said.
    if let Some(msg) = missed_text(outcome.missed) {
        ctx.toast(msg);
    }
    let Some(undo) = outcome.undo else { return };
    let toast = adw::Toast::builder()
        .title(updated_text(outcome.updated))
        .button_label(gettext("Undo"))
        // Longer than a plain toast: Undo takes back many files.
        .timeout(10)
        .use_markup(false)
        .build();
    let (vault, toasts) = (ctx.vault().downgrade(), ctx.toasts().downgrade());
    // The button can only be pressed once.
    let undo = RefCell::new(Some(undo));
    toast.connect_button_clicked(move |_| {
        let Some(undo) = undo.take() else { return };
        let Some(vault) = vault.upgrade() else { return };
        let say = {
            let toasts = toasts.clone();
            move |msg: String| {
                if let Some(t) = toasts.upgrade() {
                    t.add_toast(adw::Toast::builder().title(msg).use_markup(false).build());
                }
            }
        };
        let again = say.clone();
        let started = vault.undo_move(&undo, move |result| match result {
            Ok(o) => {
                if let Some(msg) = skipped_text(o.skipped) {
                    again(msg);
                }
            }
            Err(e) => {
                eprintln!("burrow: can't undo the move: {e:?}");
                again(undo_failure_text(&e));
            }
        });
        if let Err(e) = started {
            eprintln!("burrow: can't undo the move: {e:?}");
            say(undo_failure_text(&e));
        }
    });
    ctx.toasts().add_toast(toast);
}

#[cfg(test)]
mod tests {
    use super::*;

    // The words a refused or failed title rename says, one per case: what the
    // separate `RenameFailure` mirror said before it was folded into
    // `MoveError`'s path (NOTE-04).
    #[test]
    fn a_failed_title_rename_says_what_it_said_before() {
        let say = |e: RenameFailure| rename_failure_text(&e, Path::new("Plan.md"));
        let io = || std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        // Only the field reverts: no toast.
        assert_eq!(say(RenameFailure::Title(title::RenameError::Taken)), None);
        assert_eq!(say(MoveError::Taken.into()), None);
        assert_eq!(
            say(title::RenameError::Invalid(title::TitleError::Empty).into()),
            None
        );
        let rename = Some("Couldn’t rename “Plan”".to_owned());
        assert_eq!(say(io().into()), rename);
        // A move refused as Invalid or Changed is the note changing under
        // the rename: the same words, not the move's.
        assert_eq!(say(MoveError::Invalid.into()), rename);
        assert_eq!(say(MoveError::Changed.into()), rename);
        assert_eq!(
            say(MoveError::Indexing.into()).as_deref(),
            Some("Burrow is still reading the vault. Try again in a moment.")
        );
        assert_eq!(
            say(MoveError::Busy.into()).as_deref(),
            Some("Still updating links. Try again in a moment.")
        );
        assert_eq!(
            say(MoveError::NoIndex.into()).as_deref(),
            Some("Couldn’t read the vault’s links, so “Plan” wasn’t renamed")
        );
        // These name the note they say, which isn't always the renamed one.
        let partly = MoveError::PartlyMoved { name: "B".into() };
        assert_eq!(
            say(partly.into()).as_deref(),
            Some("Couldn’t move “B”. The vault may be partly changed.")
        );
        let links = |unrestored| MoveError::Links {
            name: "B".into(),
            unrestored,
        };
        assert_eq!(
            say(links(false).into()).as_deref(),
            Some("Couldn’t update links in “B”")
        );
        assert_eq!(
            say(links(true).into()).as_deref(),
            Some("Couldn’t update links in “B”. The vault may be partly changed.")
        );
    }

    #[test]
    fn a_failure_that_may_have_changed_the_vault_stays_up_longer() {
        assert!(may_have_changed_vault(&MoveError::PartlyMoved {
            name: "B".into()
        }));
        let links = |unrestored| MoveError::Links {
            name: "B".into(),
            unrestored,
        };
        assert!(may_have_changed_vault(&links(true)));
        assert!(!may_have_changed_vault(&links(false)));
        assert!(!may_have_changed_vault(&MoveError::Busy));
    }

    // NOTE-04: Enter keeps a taken or busy title in the field, with why;
    // leaving the field, or any other refusal, reverts it.
    #[test]
    fn a_refused_title_stays_in_the_field_or_reverts() {
        let rel = Path::new("Plan.md");
        let taken = || RenameFailure::from(MoveError::Taken);
        let field = |s: &str| Refusal::Field(Some(s.to_owned()));
        assert_eq!(
            refusal(&taken(), true, rel),
            field("A note with this name already exists")
        );
        assert_eq!(
            refusal(&title::RenameError::Taken.into(), true, rel),
            field("A note with this name already exists")
        );
        assert_eq!(
            refusal(&MoveError::Busy.into(), true, rel),
            field("Still updating links. Try again in a moment.")
        );
        assert_eq!(
            refusal(&MoveError::Indexing.into(), true, rel),
            field("Burrow is still reading the vault. Try again in a moment.")
        );
        // Leaving the field: back to the name.
        assert_eq!(refusal(&taken(), false, rel), Refusal::Revert);
        assert_eq!(
            refusal(&MoveError::Busy.into(), false, rel),
            Refusal::Revert
        );
        // Anything else, either way.
        assert_eq!(
            refusal(&MoveError::NoIndex.into(), true, rel),
            Refusal::Revert
        );
        assert_eq!(
            refusal(&MoveError::Invalid.into(), true, rel),
            Refusal::Revert
        );
    }

    // NAV-03: a folder's own name, once, isn't a clash for its rename.
    #[test]
    fn a_folder_rename_clashes_only_with_its_siblings() {
        let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            other_names(names(&["A", "Work", "b.md"]), "Work"),
            names(&["A", "b.md"])
        );
        assert_eq!(other_names(names(&["A"]), "Work"), names(&["A"]));
    }

    #[test]
    fn a_new_folder_failure_says_why() {
        assert_eq!(
            folder_error_text(&FolderError::Busy),
            "Still updating links. Try again in a moment."
        );
        assert_eq!(
            folder_error_text(&FolderError::Taken),
            "This name is already taken"
        );
        assert_eq!(
            folder_error_text(&FolderError::Invalid),
            "This name can’t be used"
        );
    }
}
