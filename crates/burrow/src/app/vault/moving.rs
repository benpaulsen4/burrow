//! NOTE-04, NOTE-05, NOTE-06: rename or move one note or folder, and keep
//! every link pointing where it did. Every path that renames or moves
//! (the title field, the folder popover, Move To…, drag and drop) goes
//! through [`Vault::move_item`], and Undo through [`Vault::undo_move`].
//!
//! How it divides the work (decisions in spec §20):
//! - **Planning and finishing are on the main thread; the disk work is on a
//!   worker.** `prepare` reads the index and the open notes' buffers, the
//!   worker reads the closed notes, runs `rewrite` and `apply_batch`, and
//!   `finish` does Burrow's own bookkeeping when the result comes back over a
//!   channel. A rename that touches hundreds of notes can take seconds on a
//!   slow disk; the window stays alive meanwhile.
//! - **Closed notes** (not in any window) are written by one
//!   `fs::apply_batch` together with the rename: all or nothing. Each write
//!   carries the hash of the bytes its edits were computed on, so a file
//!   changed from outside in between is never overwritten (FILE-02).
//! - **Open notes** are never in the batch: their buffer is the truth, and
//!   the autosave writes them (NOTE-05). Their edits go into the buffer
//!   *after* the batch succeeded, as one undo step each, so a failed batch
//!   leaves every buffer untouched. The worker computes them from a
//!   snapshot taken at planning; if the user typed meanwhile, `finish`
//!   computes them again from the buffer as it is now.
//! - **While a move runs, saves are held** (`Vault::move_running`): the
//!   batch renames files, and an autosave to the old path would recreate or
//!   lose a note. The held autosaves are re-armed when the move is done, and
//!   leaving a note or closing a window waits for it (the window refuses).
//! - **Nothing is written that did not change** (FILE-03): `rewrite` returns
//!   no edits for a link that is still right, and a note with no edits is not
//!   in the batch.

use super::*;
use crate::app::paths::ident;
use crate::app::vault_index::Status;
use crate::i18n::{gettext, gettext_f, ngettext_f};
use burrow_core::fs::{BatchError, BatchRename, BatchWrite, apply_batch, note_text};
use burrow_core::links::Catalog;
use burrow_core::links::rewrite::{Edit, Moves, apply, revert, rewrite};
use burrow_core::title;
use std::collections::HashMap;
use std::sync::Arc;

/// What a successful move (or Undo) did.
#[derive(Debug)]
pub struct MoveOutcome {
    /// How many notes had links rewritten, counting only those whose edits
    /// landed (E2's N). For Undo, how many were put back.
    pub updated: usize,
    /// Undo only: notes left as they are because their links no longer read
    /// as they did.
    pub skipped: usize,
    /// A move only: open notes whose links the move should have rewritten
    /// but couldn't (their pane went, or couldn't take the edit).
    pub missed: usize,
    /// What Undo needs; `None` when nothing was rewritten (no toast).
    pub undo: Option<MoveUndo>,
}

/// Everything `Vault::undo_move` needs to take a move back.
#[derive(Clone, Debug)]
pub struct MoveUndo {
    from: PathBuf,
    to: PathBuf,
    /// The moved item's (device, inode) when the move finished: Undo refuses
    /// if what is at `to` now is something else (it was replaced or renamed
    /// and another file took the name).
    ident: Option<(u64, u64)>,
    /// `MoveState::rename_gen` after the move: Undo is void if a later path
    /// change touched `from` or `to` (the name may be another note's now).
    gen_: u64,
    /// For each rewritten note, where it was before the move and the edits
    /// made to its text.
    edits: Vec<(PathBuf, Vec<Edit>)>,
}

/// Why a move was refused or failed. Whatever the variant, nothing has
/// changed on disk, except `PartlyMoved` and `Links { unrestored: true }`,
/// which say the vault may have.
#[derive(Debug)]
pub enum MoveError {
    /// The source is missing, or the target is inside the source, or the
    /// target's folder doesn't exist.
    Invalid,
    /// Something with that name (in any case) is already at the target.
    Taken,
    /// The index isn't built yet, so the links that need rewriting aren't
    /// known. Moving without it would break them.
    Indexing,
    /// The index failed and a second try to build it hasn't produced one:
    /// the links can't be known, so nothing is renamed (never rename
    /// without rewriting).
    NoIndex,
    /// Another move is still running.
    Busy,
    /// Undo: what is at the target now isn't the item that was moved.
    Changed,
    /// The rename itself failed, and nothing else was done.
    Rename(io::Error),
    /// The rename failed and putting the earlier steps back failed too.
    PartlyMoved { name: String },
    /// A note's links couldn't be written (or the note changed on disk since
    /// it was read): the rename was reverted too. `unrestored` is true when
    /// the batch's own rollback failed for some file.
    Links { name: String, unrestored: bool },
}

/// What a running move keeps from being saved: the notes it affects.
#[derive(Debug)]
pub struct MoveHold {
    pub(super) from: PathBuf,
    pub(super) to: PathBuf,
    /// The notes the move may write: the open ones it will edit, and every
    /// closed one it plans to write in the batch (a pane opened on one of
    /// those during the move must not autosave into the batch).
    pub(super) open: BTreeSet<PathBuf>,
    /// Keeps the application alive until the move is over.
    pub(super) _app: Option<gio::ApplicationHoldGuard>,
}

impl MoveHold {
    /// Whether a save of the note at `rel` must wait: it is the moved item
    /// or under it (its file is being renamed), at or under where it lands,
    /// or an open note whose links are being rewritten. Every other note
    /// saves normally.
    pub fn holds(&self, rel: &Path) -> bool {
        rel.starts_with(&self.from) || rel.starts_with(&self.to) || self.open.contains(rel)
    }
}

/// NOTE-04, NOTE-05: the running move, what waits for it, and the log of
/// path changes that voids a move's Undo.
pub(super) struct MoveState {
    /// A move runs on its worker: saves of the panes it affects are held.
    hold: Option<MoveHold>,
    /// Watcher batches that arrived during the move, replayed after it.
    queued: Vec<Vec<Change>>,
    /// NOTE-03 empty notes left during a move: deleted once it is done
    /// (`delete_empty_note`), never while its renames run.
    empty_later: Vec<PathBuf>,
    /// Every path change `move_paths` made, newest last, with a number: a
    /// move's Undo is void if a later one touched its paths.
    rename_gen: u64,
    renames: std::collections::VecDeque<(u64, PathBuf, PathBuf)>,
}

impl MoveState {
    pub(super) fn new() -> Self {
        MoveState {
            hold: None,
            queued: Vec::new(),
            empty_later: Vec::new(),
            rename_gen: 0,
            renames: std::collections::VecDeque::new(),
        }
    }

    pub(super) fn running(&self) -> bool {
        self.hold.is_some()
    }

    /// The move is over: the hold goes (the application may exit again)
    /// and the watcher batches it held back come out, oldest first.
    fn release(&mut self) -> Vec<Vec<Change>> {
        self.hold = None;
        std::mem::take(&mut self.queued)
    }

    /// An empty note to delete once the move is done.
    pub(super) fn delete_later(&mut self, rel: &Path) {
        self.empty_later.push(rel.to_path_buf());
    }

    pub(super) fn take_later(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.empty_later)
    }

    /// `from` was renamed to `to`: the notes waiting to be deleted follow.
    pub(super) fn remap_later(&mut self, from: &Path, to: &Path) {
        for p in &mut self.empty_later {
            if let Some(n) = vault::reprefix(p, from, to) {
                *p = n;
            }
        }
    }

    /// Log a path change: a move's Undo is void if a later one touched its
    /// paths. Only the newest 256 are kept.
    pub(super) fn log_path_change(&mut self, from: PathBuf, to: PathBuf) {
        self.rename_gen += 1;
        let gen_ = self.rename_gen;
        self.renames.push_back((gen_, from, to));
        if self.renames.len() > 256 {
            self.renames.pop_front();
        }
    }

    /// Log the removal of `rel` as a rename to a name that can't exist (one
    /// per removal), so a move's Undo token that touches it is void
    /// (`renamed_since`).
    pub(super) fn log_removed(&mut self, rel: &Path) {
        let gone = PathBuf::from(format!(".burrow-trashed-{}", self.rename_gen + 1));
        self.log_path_change(rel.to_path_buf(), gone);
    }

    /// An Undo of a trash: the last removal of `rel` is reversed, so a
    /// move's Undo finds the note again (`renamed_after`).
    pub(super) fn log_restored(&mut self, rel: &Path) {
        let gone = self
            .renames
            .iter()
            .rev()
            .find(|(_, f, t)| f == rel && t.to_string_lossy().starts_with(".burrow-trashed-"))
            .map(|(_, _, t)| t.clone());
        if let Some(gone) = gone {
            self.log_path_change(gone, rel.to_path_buf());
        }
    }

    /// Whether a path change after generation `gen_` touched any of `paths`
    /// (or, since only the newest are kept, may have).
    fn renamed_since(&self, gen_: u64, paths: &[&Path]) -> bool {
        if self.renames.front().is_some_and(|(g, _, _)| *g > gen_ + 1) {
            return true;
        }
        let overlaps = |a: &Path, c: &Path| a.starts_with(c) || c.starts_with(a);
        self.renames
            .iter()
            .filter(|(g, _, _)| *g > gen_)
            .any(|(_, f, t)| paths.iter().any(|p| overlaps(p, f) || overlaps(p, t)))
    }

    /// Where `path` is now, following each path change logged after
    /// generation `gen_` in order. A removal (logged as a rename to a name
    /// that can't exist) leads nowhere, so the note isn't found.
    fn renamed_after(&self, gen_: u64, mut path: PathBuf) -> PathBuf {
        for (_, from, to) in self.renames.iter().filter(|(g, _, _)| *g > gen_) {
            if let Some(p) = burrow_core::vault::reprefix(&path, from, to) {
                path = p;
            }
        }
        path
    }

    #[cfg(test)]
    pub(super) fn set_hold(&mut self, hold: Option<MoveHold>) {
        self.hold = hold;
    }

    #[cfg(test)]
    pub(super) fn queued(&self) -> usize {
        self.queued.len()
    }
}

/// An operation refused because a move is running (§20: every mutating
/// operation checks it). The window says "Still updating links".
pub fn move_busy() -> io::Error {
    io::Error::new(io::ErrorKind::ResourceBusy, "a move is running")
}

/// The toast for a failed move or rename. `what` is the moved item's name;
/// `rename` says whether the user renamed it (else moved it).
pub fn failure_text(e: &MoveError, what: &str, rename: bool) -> String {
    match e {
        MoveError::Links { name, unrestored } => {
            let base = gettext_f("Couldn’t update links in “{name}”", &[("name", name)]);
            if *unrestored {
                // Honest: the rollback itself failed, so some files may hold
                // the new links without the rename, or the reverse.
                format!("{base}. {}", gettext("The vault may be partly changed."))
            } else {
                base
            }
        }
        MoveError::PartlyMoved { name } => format!(
            "{}. {}",
            gettext_f("Couldn’t move “{name}”", &[("name", name)]),
            gettext("The vault may be partly changed.")
        ),
        MoveError::Indexing => gettext("Burrow is still reading the vault. Try again in a moment."),
        MoveError::NoIndex if rename => gettext_f(
            "Couldn’t read the vault’s links, so “{name}” wasn’t renamed",
            &[("name", what)],
        ),
        MoveError::NoIndex => gettext_f(
            "Couldn’t read the vault’s links, so “{name}” wasn’t moved",
            &[("name", what)],
        ),
        MoveError::Busy => gettext("Still updating links. Try again in a moment."),
        MoveError::Taken => gettext("An item with this name already exists there"),
        MoveError::Invalid => gettext_f("Couldn’t move “{name}” there", &[("name", what)]),
        MoveError::Changed => gettext("Couldn’t undo the move"),
        MoveError::Rename(_) if rename => gettext_f("Couldn’t rename “{name}”", &[("name", what)]),
        MoveError::Rename(_) => gettext_f("Couldn’t move “{name}”", &[("name", what)]),
    }
}

/// The toast when Undo itself fails.
pub fn undo_failure_text(e: &MoveError) -> String {
    match e {
        MoveError::Links { .. } | MoveError::PartlyMoved { .. } => failure_text(e, "", false),
        _ => gettext("Couldn’t undo the move"),
    }
}

/// The toast after Undo, or none: how many notes were left as they are.
pub fn skipped_text(skipped: usize) -> Option<String> {
    (skipped > 0).then(|| {
        ngettext_f(
            "Undone. Links in {n} note had changed since, so they were left as they are.",
            "Undone. Links in {n} notes had changed since, so they were left as they are.",
            skipped as u32,
            &[("n", &skipped.to_string())],
        )
    })
}

/// The toast after a move when some open notes couldn't take the rewrite
/// of their links.
pub fn missed_text(missed: usize) -> Option<String> {
    (missed > 0).then(|| {
        ngettext_f(
            "Links in {n} open note couldn’t be updated",
            "Links in {n} open notes couldn’t be updated",
            missed as u32,
            &[("n", &missed.to_string())],
        )
    })
}

/// The text E2 shows.
pub fn updated_text(n: usize) -> String {
    ngettext_f(
        "Updated links in {n} note",
        "Updated links in {n} notes",
        n as u32,
        &[("n", &n.to_string())],
    )
}

/// What to do with an open note's pane when links are rewritten.
#[derive(Debug, PartialEq, Eq)]
pub enum OpenTake {
    /// Edit its buffer.
    Take,
    /// Leave it alone and don't count it: Burrow never saves this pane (a
    /// read-only note, such as one that isn't valid UTF-8, or one whose
    /// changes the user discarded), exactly like a closed note that isn't
    /// text Burrow edits (FILE-01).
    Skip,
    /// It can't take the edit now (not loaded yet, or stuck behind a disk
    /// banner) but links to the moved item: the move fails.
    Fail,
}

/// The pure part of choosing how an open note takes a rewrite. `required` is
/// true for a note the index says links to the move.
pub fn open_decision(
    loaded: bool,
    can_write: bool,
    discarded: bool,
    stuck: bool,
    required: bool,
) -> OpenTake {
    if !can_write || discarded {
        OpenTake::Skip
    } else if !loaded || stuck {
        if required {
            OpenTake::Fail
        } else {
            OpenTake::Skip
        }
    } else {
        OpenTake::Take
    }
}

/// An open note's buffer, as far as the move needs it. The pane implements
/// it through its slot; the tests use a fake.
pub trait OpenBuffer {
    fn text(&self) -> Option<String>;
    /// Put the edits (byte ranges of `expected`) in as one undo step. False,
    /// with nothing changed, if the buffer isn't exactly `expected`.
    fn apply(&self, expected: &str, edits: &[(std::ops::Range<usize>, String)]) -> bool;
}

impl OpenBuffer for PaneSlot {
    fn text(&self) -> Option<String> {
        self.borrow().as_ref().and_then(Pane::text)
    }
    fn apply(&self, expected: &str, edits: &[(std::ops::Range<usize>, String)]) -> bool {
        self.borrow()
            .as_ref()
            .is_some_and(|p| p.apply_link_edits(expected, edits))
    }
}

/// How an open note's edits ended up.
#[derive(Debug, PartialEq, Eq)]
pub enum Landed {
    /// These edits went in; they are what Undo reverts.
    Edits(Vec<Edit>),
    /// Nothing to do any more (the user removed the link meanwhile).
    Nothing,
    /// Undo only: the note's links no longer read as they did.
    Skipped,
}

/// Put an open note's planned `edits` (computed from `snapshot`) into its
/// buffer. If the user typed since the snapshot, `again` computes the edits
/// against the buffer as it is now instead of dropping them. `None` when the
/// buffer can't take them at all.
pub fn land_in_buffer(
    buf: &dyn OpenBuffer,
    snapshot: &str,
    planned: Vec<Edit>,
    again: impl Fn(&str) -> Option<Vec<Edit>>,
) -> Option<Landed> {
    let put = |text: &str, edits: &[Edit]| {
        let ranges: Vec<_> = edits
            .iter()
            .map(|e| (e.range.clone(), e.new.clone()))
            .collect();
        buf.apply(text, &ranges)
    };
    let now = buf.text()?;
    let (text, edits) = if now == snapshot {
        (now, planned)
    } else {
        match again(&now) {
            Some(e) => (now, e),
            None => return Some(Landed::Skipped),
        }
    };
    if edits.is_empty() {
        return Some(Landed::Nothing);
    }
    put(&text, &edits).then_some(Landed::Edits(edits))
}

/// What the worker does to each note.
#[derive(Clone)]
enum Plan {
    Rewrite {
        before: Arc<Catalog>,
        after: Arc<Catalog>,
    },
    /// Undo: the edits to take back, by where the note is now.
    Revert(Arc<HashMap<PathBuf, Vec<Edit>>>),
}

impl Plan {
    /// The edits this plan makes to the note at `path` (where it is before
    /// the rename) holding `text`. `None`: Undo can't find the links it
    /// rewrote any more.
    fn edits_for(&self, moves: &Moves, path: &Path, text: &str) -> Option<Vec<Edit>> {
        match self {
            Plan::Rewrite { before, after } => Some(rewrite(text, path, moves, before, after)),
            Plan::Revert(map) => map.get(path).and_then(|e| revert(text, e)),
        }
    }
}

/// A note to look at: where it is before this operation's rename, and its
/// text if a window has it open (the snapshot taken at planning).
struct Cand {
    path: PathBuf,
    open: Option<String>,
    /// The index says it links to the move: failing to read it fails the move.
    required: bool,
}

/// Everything the worker needs. All `Send`.
struct Task {
    root: PathBuf,
    moves: Moves,
    plan: Plan,
    cands: Vec<Cand>,
}

struct Job {
    path: PathBuf,
    text: String,
    edits: Vec<Edit>,
    /// The hash of the bytes read: `Some` for a closed note (written by the
    /// batch), `None` for an open one (edited in its buffer).
    hash: Option<ContentHash>,
}

/// What the worker found and did.
struct Done {
    jobs: Vec<Job>,
    skipped: usize,
    result: Result<(), MoveError>,
}

impl Task {
    /// The disk work: read the closed notes, compute the edits, and apply
    /// the batch. No Vault, no GTK.
    fn run(mut self) -> Done {
        // Developer check: make the worker slow, to watch the window stay
        // alive (`BURROW_TRACE_MOVE_DELAY_MS`).
        crate::hooks::delay(crate::hooks::Delay::Move);
        let mut jobs = Vec::new();
        let mut skipped = 0;
        for c in std::mem::take(&mut self.cands) {
            let fail = || MoveError::Links {
                name: title::of_path(&c.path),
                unrestored: false,
            };
            let (text, hash) = match c.open {
                Some(text) => (text, None),
                None => match read_closed(&self.root.join(&c.path)) {
                    Ok(Some((text, hash))) => (text, Some(hash)),
                    // Undo: a note whose links were rewritten is gone from
                    // where it should be. Never left silently: counted, so
                    // the toast says links in it were left as they are.
                    Ok(None) if c.required && matches!(self.plan, Plan::Revert(_)) => {
                        skipped += 1;
                        continue;
                    }
                    Ok(None) => continue,
                    Err(_) if c.required => {
                        return Done {
                            jobs,
                            skipped,
                            result: Err(fail()),
                        };
                    }
                    Err(_) => continue,
                },
            };
            let Some(edits) = self.plan.edits_for(&self.moves, &c.path, &text) else {
                skipped += 1;
                continue;
            };
            if !edits.is_empty() {
                jobs.push(Job {
                    path: c.path,
                    text,
                    edits,
                    hash,
                });
            }
        }
        let result = self.batch(&jobs);
        Done {
            jobs,
            skipped,
            result,
        }
    }

    fn batch(&self, jobs: &[Job]) -> Result<(), MoveError> {
        let root = &self.root;
        let Some((from, to)) = self.moves.pairs().first().cloned() else {
            return Err(MoveError::Invalid);
        };
        let writes: Vec<BatchWrite> = jobs
            .iter()
            .filter_map(|j| {
                j.hash.map(|hash| BatchWrite {
                    path: root.join(&j.path),
                    contents: apply(&j.text, &j.edits),
                    expected: Some(hash),
                })
            })
            .collect();
        let renames = [BatchRename {
            from: root.join(&from),
            to: root.join(&to),
        }];
        let Err(e) = apply_batch(&writes, &renames) else {
            return Ok(());
        };
        let name_of = |p: &Path| title::of_path(p.strip_prefix(root).unwrap_or(p));
        Err(match e {
            BatchError::Write {
                path, unrestored, ..
            }
            | BatchError::Conflict { path, unrestored } => MoveError::Links {
                name: name_of(&path),
                unrestored: !unrestored.is_empty(),
            },
            BatchError::Rename {
                error, unrestored, ..
            } => {
                if !unrestored.is_empty() {
                    MoveError::PartlyMoved {
                        name: title::of_path(&from),
                    }
                } else if error.kind() == io::ErrorKind::AlreadyExists {
                    MoveError::Taken
                } else {
                    MoveError::Rename(error)
                }
            }
        })
    }
}

/// A closed note's text and the hash of its bytes. `Ok(None)`: gone, or not
/// text Burrow edits (FILE-01).
fn read_closed(full: &Path) -> io::Result<Option<(String, ContentHash)>> {
    let bytes = match std::fs::read(full) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let hash = content_hash(&bytes);
    Ok(note_text(bytes).ok().map(|t| (t, hash)))
}

/// A planned operation: the worker's `task`, and what `finish` needs.
struct Prepared {
    /// For `BURROW_TRACE_MOVE`: when planning began, and how long it took.
    began: std::time::Instant,
    planned: std::time::Duration,
    /// Taken by `start` (or the tests) to run.
    task: Option<Task>,
    /// What `finish` needs to compute an open note's edits again.
    plan: Plan,
    moves: Moves,
    from: PathBuf,
    to: PathBuf,
    undoing: bool,
}

impl Vault {
    /// Whether a move is running on its worker. Saves are held and leaving a
    /// note waits meanwhile (see the module docs).
    pub fn move_running(&self) -> bool {
        self.0.borrow().moves.running()
    }

    /// Whether a save of `rel` is held by the move that is running.
    pub fn save_held(&self, rel: &Path) -> bool {
        self.0
            .borrow()
            .moves
            .hold
            .as_ref()
            .is_some_and(|h| h.holds(rel))
    }

    /// A batch from the watcher: applied at once, or queued while a move
    /// runs and replayed when it is done (so the vault never sees the move's
    /// own renames before the move has finished, and `path_renamed` never
    /// runs twice for one rename).
    pub(super) fn watch_batch(&self, batch: Vec<Change>) {
        if self.move_running() {
            self.0.borrow_mut().moves.queued.push(batch);
        } else {
            self.apply(batch);
        }
    }

    /// The move is over (done or failed): saves are no longer held, the
    /// autosaves are re-armed, and what the watcher reported meanwhile is
    /// applied.
    pub(super) fn release_move(&self) {
        // Dropping the hold lets the application exit again.
        let queued = self.0.borrow_mut().moves.release();
        self.send_all(|| WinMsg::Edited);
        for batch in queued {
            self.apply(batch);
        }
        // An Undo of a trash asked for during the move (NOTE-07), after the
        // watcher's batches are in, and before the trash timer can fire.
        self.run_requested_undos();
        // NOTE-03: empty notes left during the move go now.
        self.delete_empty_later();
    }

    /// Move or rename `from` (a note or a folder) to `to`, both vault-relative
    /// and `to` the item's full new path. Rewrites links (NOTE-05, NOTE-06):
    /// see the module docs. Refusals come back at once as `Err`; otherwise
    /// the work runs on a worker and `done` is called on the main loop with
    /// the result. On `Ok` the tree, claims, history, `state.json`, index and
    /// windows have followed, and the caller shows E2's toast for
    /// `updated > 0`. On `Err` nothing has changed.
    pub fn move_item(
        &self,
        from: &Path,
        to: &Path,
        done: impl FnOnce(Result<MoveOutcome, MoveError>) + 'static,
    ) -> Result<(), MoveError> {
        let prep = self.prepare_move(from, to)?;
        self.start(prep, Box::new(done));
        Ok(())
    }

    /// E2's Undo: the inverse rename, and the inverse of each rewrite applied
    /// to the notes' *current* text, so later edits survive. A note whose
    /// rewritten links no longer read as they did is skipped (counted in
    /// `skipped`). Like `move_item`.
    pub fn undo_move(
        &self,
        undo: &MoveUndo,
        done: impl FnOnce(Result<MoveOutcome, MoveError>) + 'static,
    ) -> Result<(), MoveError> {
        let prep = self.prepare_undo(undo)?;
        self.start(prep, Box::new(done));
        Ok(())
    }

    /// Run `prep.task` on a worker; `finish` on the main loop when it is
    /// back.
    fn start(&self, mut prep: Prepared, cb: Box<dyn FnOnce(Result<MoveOutcome, MoveError>)>) {
        let (tx, rx) = relm4::channel::<Done>();
        let Some(task) = prep.task.take() else {
            self.release_move();
            cb(Err(MoveError::Invalid));
            return;
        };
        let fx = self.fx();
        let spawned = fx.spawn_move_worker(Box::new(move || {
            tx.send(task.run()).ok();
        }));
        if let Err(e) = spawned {
            self.release_move();
            cb(Err(MoveError::Rename(e)));
            return;
        }
        let weak = Rc::downgrade(&self.0);
        fx.spawn(Box::pin(async move {
            let done = rx.recv().await;
            let Some(inner) = weak.upgrade() else { return };
            let v = Vault(inner);
            let result = match done {
                Some(d) => v.finish(prep, d),
                None => {
                    // The worker panicked.
                    v.release_move();
                    Err(MoveError::Rename(io::Error::other(
                        "the move's worker failed",
                    )))
                }
            };
            cb(result);
        }));
    }

    /// Plan a move on the main thread: refusals, the index, the open notes.
    fn prepare_move(&self, from: &Path, to: &Path) -> Result<Prepared, MoveError> {
        let began = std::time::Instant::now();
        if self.move_running() || self.trash_committing() {
            return Err(MoveError::Busy);
        }
        self.check_move(from, to)?;
        let moves = Moves::new(vec![(from.to_path_buf(), to.to_path_buf())]);
        // Never rename without rewriting: while the index builds the links
        // aren't known, and if the worker failed, try once more.
        let mut status = self.index_status();
        if status == Status::Failed {
            self.begin_build();
            status = self.index_status();
        }
        match status {
            Status::Ready => {}
            Status::Building => return Err(MoveError::Indexing),
            Status::Failed => return Err(MoveError::NoIndex),
        }
        let (plan, before) = self
            .with_index(|ix| (ix.plan_move(&moves), ix.catalog().clone()))
            .ok_or(MoveError::Indexing)?;
        // An open note's buffer can hold a link the index hasn't seen
        // (typed, not yet saved): look at every open note too.
        let mut paths: BTreeSet<PathBuf> = plan.affected.iter().cloned().collect();
        paths.extend(self.claimed().into_iter().map(|(_, n)| n));
        let mut cands = Vec::new();
        for path in paths {
            let required = plan.affected.contains(&path);
            match self.open_text(&path, required)? {
                OpenState::Closed => cands.push(Cand {
                    path,
                    open: None,
                    required,
                }),
                OpenState::Open(text) => cands.push(Cand {
                    path,
                    open: Some(text),
                    required,
                }),
                OpenState::Skip => {}
            }
        }
        let plan = Plan::Rewrite {
            before: Arc::new(before),
            after: Arc::new(plan.after),
        };
        // Every refusal is behind us: only now does a pending trash of the
        // target name commit (NOTE-07).
        self.commit_conflicting(to).map_err(MoveError::Rename)?;
        self.begin(Prepared {
            began,
            planned: Default::default(),
            task: Some(Task {
                root: self.root(),
                moves: moves.clone(),
                plan: plan.clone(),
                cands,
            }),
            plan,
            moves,
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            undoing: false,
        })
    }

    fn prepare_undo(&self, undo: &MoveUndo) -> Result<Prepared, MoveError> {
        let began = std::time::Instant::now();
        if self.move_running() || self.trash_committing() {
            return Err(MoveError::Busy);
        }
        self.check_move(&undo.to, &undo.from)?;
        if self.renamed_since(undo.gen_, &[&undo.from, &undo.to]) {
            return Err(MoveError::Changed);
        }
        // What is at the target must be the very item that was moved. A
        // note Burrow saved since (the autosave replaces the file, so a new
        // inode) still counts: it holds what Burrow last wrote there.
        if let Some(id) = undo.ident
            && ident(&self.root().join(&undo.to)) != Some(id)
            && !self.is_own_write(&undo.to)
        {
            return Err(MoveError::Changed);
        }
        let forward = Moves::new(vec![(undo.from.clone(), undo.to.clone())]);
        let back = forward.inverse();
        let mut by_now: HashMap<PathBuf, Vec<Edit>> = HashMap::new();
        let mut cands = Vec::new();
        for (before, edits) in &undo.edits {
            // Where the note is now: after the move, and after any rename
            // since that didn't touch the move itself (the user's, or an
            // auto-title retitle).
            let path = self.renamed_after(
                undo.gen_,
                forward.map(before).unwrap_or_else(|| before.clone()),
            );
            match self.open_text(&path, true)? {
                OpenState::Closed => cands.push(Cand {
                    path: path.clone(),
                    open: None,
                    required: true,
                }),
                OpenState::Open(text) => cands.push(Cand {
                    path: path.clone(),
                    open: Some(text),
                    required: true,
                }),
                OpenState::Skip => continue,
            }
            by_now.insert(path, edits.clone());
        }
        let plan = Plan::Revert(Arc::new(by_now));
        self.commit_conflicting(&undo.from)
            .map_err(MoveError::Rename)?;
        self.begin(Prepared {
            began,
            planned: Default::default(),
            task: Some(Task {
                root: self.root(),
                moves: back.clone(),
                plan: plan.clone(),
                cands,
            }),
            plan,
            moves: back,
            from: undo.to.clone(),
            to: undo.from.clone(),
            undoing: true,
        })
    }

    /// The point of no return for planning: a move is running from here.
    fn begin(&self, mut prep: Prepared) -> Result<Prepared, MoveError> {
        // Only the open notes the move will edit are held (those in its
        // jobs); every other pane saves normally.
        let open = prep
            .task
            .iter()
            .flat_map(|t| &t.cands)
            .filter(|c| {
                // Closed candidates are all held: the worker decides which
                // of them it writes, and a window may open one meanwhile.
                c.open.as_deref().is_none_or(|text| {
                    prep.plan
                        .edits_for(&prep.moves, &c.path, text)
                        .is_some_and(|e| !e.is_empty())
                })
            })
            .map(|c| c.path.clone())
            .collect();
        // The process must not exit mid-batch, whatever the windows say.
        let app = self.fx().hold_app();
        self.0.borrow_mut().moves.hold = Some(MoveHold {
            from: prep.from.clone(),
            to: prep.to.clone(),
            open,
            _app: app,
        });
        prep.planned = prep.began.elapsed();
        Ok(prep)
    }

    /// Whether `path` is open in a window, and if so its buffer's text: the
    /// snapshot the edits are computed from. A pane Burrow won't save, or
    /// that can't take the edit, is `Skip` (or an error if the index says it
    /// links to the move: its links would be left broken).
    fn open_text(&self, path: &Path, required: bool) -> Result<OpenState, MoveError> {
        let slot = {
            let b = self.0.borrow();
            b.wins
                .claims
                .owner(path)
                .and_then(|w| b.wins.windows.get(&w))
                .map(|e| e.slot.clone())
        };
        let Some(slot) = slot else {
            return Ok(OpenState::Closed);
        };
        let (text, can_write, discarded, stuck) = {
            let pane = slot.borrow();
            let Some(p) = pane.as_ref() else {
                return Ok(OpenState::Closed);
            };
            (p.text(), p.can_write(), p.is_discarded(), p.is_stuck())
        };
        match open_decision(text.is_some(), can_write, discarded, stuck, required) {
            OpenTake::Take => Ok(OpenState::Open(text.unwrap_or_default())),
            OpenTake::Skip => Ok(OpenState::Skip),
            OpenTake::Fail => Err(MoveError::Links {
                name: title::of_path(path),
                unrestored: false,
            }),
        }
    }

    /// The worker is done: Burrow's own bookkeeping, on the main thread.
    fn finish(&self, prep: Prepared, done: Done) -> Result<MoveOutcome, MoveError> {
        let finishing = std::time::Instant::now();
        let (began, planned) = (prep.began, prep.planned);
        let r = self.finish_inner(prep, done);
        if crate::hooks::trace(crate::hooks::Trace::Move) {
            eprintln!(
                "burrow: move: planned on the main thread in {:.0} ms, worker and wait {:.0} ms, finished on the main thread in {:.0} ms",
                planned.as_secs_f64() * 1000.0,
                (finishing - began).saturating_sub(planned).as_secs_f64() * 1000.0,
                finishing.elapsed().as_secs_f64() * 1000.0,
            );
        }
        r
    }

    fn finish_inner(&self, prep: Prepared, done: Done) -> Result<MoveOutcome, MoveError> {
        if let Err(e) = done.result {
            self.release_move();
            return Err(e);
        }
        let Prepared {
            plan,
            moves,
            from,
            to,
            undoing,
            ..
        } = prep;
        // The disk is done. The rest is Burrow's own bookkeeping.
        self.path_renamed(&from, &to);
        let gen_ = self.0.borrow().moves.rename_gen;
        // The rename's own report from the watcher must not look like an
        // outside change to an open note that moved with it (VLT-08). What
        // the file holds, as far as Burrow knows, is what the pane last read
        // or wrote: that, never a fresh read of the disk, which could hold an
        // outside change made during the move.
        for (_, note) in self.claimed() {
            if note.starts_with(&to)
                && self.last_written(&note).is_none()
                && let Some(hash) = self.base_hash(&note)
            {
                self.note_written(&note, hash);
            }
        }
        let mut skipped = done.skipped;
        // Open notes whose rewrite couldn't land in their buffer.
        let mut missed = 0;
        let mut edits_done: Vec<(PathBuf, Vec<Edit>)> = Vec::new();
        for j in &done.jobs {
            let now = moves.map(&j.path).unwrap_or_else(|| j.path.clone());
            match j.hash {
                Some(_) => {
                    // Closed when read; a window may have opened it since,
                    // and has the old text.
                    let text = apply(&j.text, &j.edits);
                    // Before the watcher sees the write (VLT-08).
                    self.note_written(&now, content_hash(text.as_bytes()));
                    self.note_saved(&now, &text);
                    if let Some(w) = self.owner_of(&now) {
                        self.send(w, WinMsg::ChangedOnDisk(now.clone()));
                    }
                    edits_done.push((j.path.clone(), j.edits.clone()));
                }
                None => {
                    let slot = {
                        let b = self.0.borrow();
                        b.wins
                            .claims
                            .owner(&now)
                            .and_then(|w| b.wins.windows.get(&w))
                            .map(|e| e.slot.clone())
                    };
                    // A pane the move affects can't be left or closed while
                    // it runs (§20), so these shouldn't happen; if one does,
                    // it is counted, never dropped silently.
                    let Some(slot) = slot else {
                        eprintln!("burrow: {} closed during the move", j.path.display());
                        missed += 1;
                        continue;
                    };
                    let again = |text: &str| plan.edits_for(&moves, &j.path, text);
                    match land_in_buffer(&slot, &j.text, j.edits.clone(), again) {
                        Some(Landed::Edits(edits)) => {
                            let text = slot.text().unwrap_or_default();
                            // The index follows the buffer now; the autosave
                            // writes the same text a moment later.
                            self.index_changed(vec![IndexOp::Update(now, text)]);
                            edits_done.push((j.path.clone(), edits));
                        }
                        Some(Landed::Nothing) => {}
                        Some(Landed::Skipped) => skipped += 1,
                        None => {
                            eprintln!(
                                "burrow: the open note {} couldn't take the rewrite",
                                j.path.display()
                            );
                            missed += 1;
                        }
                    }
                }
            }
        }
        self.release_move();
        let updated = edits_done.len();
        let undo = (!undoing && updated > 0).then(|| MoveUndo {
            from: from.clone(),
            gen_,
            ident: ident(&self.root().join(&to)),
            to: to.clone(),
            edits: edits_done,
        });
        // An Undo says these were left as they are, with the others it
        // skipped; a move says its links weren't updated.
        let (skipped, missed) = if undoing {
            (skipped + missed, 0)
        } else {
            (skipped, missed)
        };
        Ok(MoveOutcome {
            updated,
            skipped,
            missed,
            undo,
        })
    }

    /// NAV-02: the link to the note at `rel`, brackets and all, written as
    /// LINK-06 says from the vault root: the shortest name that is
    /// unambiguous, else the vault path. Until the index is built the vault
    /// path (always unambiguous) stands in.
    pub fn link_text(&self, rel: &Path) -> String {
        let text = self
            .with_index(|ix| ix.catalog().wiki_text(Path::new(""), rel))
            .unwrap_or_else(|| rel.with_extension("").to_string_lossy().into_owned());
        format!("[[{text}]]")
    }

    /// Whether a path change after generation `gen_` touched any of `paths`
    /// (or, since only the newest are kept, may have).
    fn renamed_since(&self, gen_: u64, paths: &[&Path]) -> bool {
        self.0.borrow().moves.renamed_since(gen_, paths)
    }

    /// Where `path` is now, following each path change logged after
    /// generation `gen_` in order. A removal (logged as a rename to a name
    /// that can't exist) leads nowhere, so the note isn't found.
    fn renamed_after(&self, gen_: u64, path: PathBuf) -> PathBuf {
        self.0.borrow().moves.renamed_after(gen_, path)
    }

    /// What the pane open on `note` last read or wrote.
    fn base_hash(&self, note: &Path) -> Option<ContentHash> {
        if let Some(h) = self.fx().pane_base(note) {
            return Some(h);
        }
        let slot = {
            let b = self.0.borrow();
            b.wins
                .claims
                .owner(note)
                .and_then(|w| b.wins.windows.get(&w))
                .map(|e| e.slot.clone())
        }?;
        let pane = slot.borrow();
        pane.as_ref().map(Pane::saved_hash)
    }

    /// The refusals that need no index.
    fn check_move(&self, from: &Path, to: &Path) -> Result<(), MoveError> {
        let root = self.root();
        if from == to
            || from.as_os_str().is_empty()
            || to.as_os_str().is_empty()
            || to.starts_with(from)
            || std::fs::symlink_metadata(root.join(from)).is_err()
            // NOTE-07: an item waiting for the trash is gone as far as the
            // user knows (a Move To… dialog left open, say).
            || self.0.borrow().trash.hides(from)
        {
            return Err(MoveError::Invalid);
        }
        let dir = root.join(to.parent().unwrap_or(Path::new("")));
        if !dir.is_dir() {
            return Err(MoveError::Invalid);
        }
        // NOTE-07: a name that waits for the trash is free. The trash commits
        // only once every refusal is behind us (`prepare_move`, `prepare_undo`).
        let dir_rel = to.parent().unwrap_or(Path::new(""));
        // Any case, as NOTE-04 says; the item's own name differing only in
        // case is a rename, not a clash.
        let own = (from.parent().unwrap_or(Path::new("")) == dir_rel)
            .then(|| from.file_name().map(|n| n.to_string_lossy().into_owned()))
            .flatten();
        let names = self.entry_names(dir_rel).map_err(MoveError::Rename)?;
        let want = to.file_name().map(|n| n.to_string_lossy().into_owned());
        let taken = want.is_some_and(|w| {
            title::is_taken(
                &w,
                names.iter().filter(|n| Some(n.as_str()) != own.as_deref()),
            )
        });
        if taken {
            return Err(MoveError::Taken);
        }
        Ok(())
    }
}

enum OpenState {
    Closed,
    Open(String),
    Skip,
}

#[cfg(test)]
mod tests {
    use super::super::index_hub::IndexMsg;
    use super::super::test_support::*;
    use super::*;
    use burrow_core::vault::LARGE_NOTE_BYTES;
    use std::os::unix::fs::PermissionsExt;

    fn read(v: &Vault, rel: &str) -> String {
        std::fs::read_to_string(v.root().join(rel)).unwrap()
    }

    #[test]
    fn read_closed_gives_what_burrow_edits_and_its_hash() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str, bytes: &[u8]| {
            let p = dir.path().join(name);
            std::fs::write(&p, bytes).unwrap();
            p
        };
        let (text, hash) = read_closed(&path("ok.md", b"[[A]]\r\n")).unwrap().unwrap();
        assert_eq!(text, "[[A]]\r\n");
        assert_eq!(hash, burrow_core::fs::content_hash(b"[[A]]\r\n"));
        // FILE-01: invalid UTF-8, a NUL byte and a large note are left alone.
        assert!(
            read_closed(&path("bad.md", &[0xff, 0xfe]))
                .unwrap()
                .is_none()
        );
        assert!(read_closed(&path("nul.md", b"[[A]]\0")).unwrap().is_none());
        let big = vec![b'a'; LARGE_NOTE_BYTES as usize + 1];
        assert!(read_closed(&path("big.md", &big)).unwrap().is_none());
        assert!(read_closed(&dir.path().join("gone.md")).unwrap().is_none());
    }

    #[test]
    fn a_rename_rewrites_the_notes_that_link_and_only_those() {
        let (_d, v) = built_vault_of(&[
            ("A.md", "See [[Old]] and [x](Old.md).\n"),
            ("B.md", "Nothing here.\n"),
            ("Old.md", "# Old\n"),
        ]);
        let b_mtime = std::fs::metadata(v.root().join("B.md"))
            .unwrap()
            .modified()
            .unwrap();
        let out = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        assert_eq!(out.updated, 1);
        assert_eq!(read(&v, "A.md"), "See [[New]] and [x](New.md).\n");
        assert!(v.root().join("New.md").is_file() && !v.root().join("Old.md").exists());
        // FILE-03: the note that didn't change wasn't touched.
        let after = std::fs::metadata(v.root().join("B.md"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(b_mtime, after);
        // The index follows: the link resolves, and A is backlinked.
        assert!(backlinked(&v, "New.md"));
    }

    #[test]
    fn a_move_that_changes_nothing_reports_zero_and_offers_no_undo() {
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", ""), ("Dir/x.md", "")]);
        // Moving into a folder: [[Old]] still resolves by name.
        let out = v
            .move_item_now(Path::new("Old.md"), Path::new("Dir/Old.md"))
            .unwrap();
        assert_eq!(out.updated, 0);
        assert!(out.undo.is_none());
        assert_eq!(read(&v, "A.md"), "[[Old]]\n");
    }

    #[test]
    fn a_folder_move_rewrites_what_changes_and_links_inside_it() {
        let (_d, v) = built_vault_of(&[
            ("F/Inner.md", "[[Out]] and [rel](../Out.md)\n"),
            ("Out.md", "[[Inner]]\n"),
            ("Other/Out.md", ""),
        ]);
        let out = v
            .move_item_now(Path::new("F"), Path::new("Other/F"))
            .unwrap();
        // `[[Out]]` is an exact vault path and keeps meaning the root note;
        // the relative link must climb one folder more (NOTE-06).
        assert_eq!(out.updated, 1);
        assert_eq!(
            read(&v, "Other/F/Inner.md"),
            "[[Out]] and [rel](../../Out.md)\n"
        );
        assert_eq!(read(&v, "Out.md"), "[[Inner]]\n");
        assert!(!v.root().join("F").exists());
    }

    #[test]
    fn undo_puts_back_the_rename_and_the_links_but_keeps_later_edits() {
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]] one\n"), ("Old.md", "x\n")]);
        let out = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        // The user edits A afterwards.
        write(&v.root(), "A.md", "[[New]] one\nand more\n");
        let skipped = v.undo_move_now(out.undo.as_ref().unwrap()).unwrap().skipped;
        assert_eq!(skipped, 0);
        assert_eq!(read(&v, "A.md"), "[[Old]] one\nand more\n");
        assert!(v.root().join("Old.md").is_file());
    }

    #[test]
    fn undo_skips_a_note_whose_links_changed_and_says_so() {
        let (_d, v) = built_vault_of(&[
            ("A.md", "[[Old]]\n"),
            ("B.md", "[[Old]]\n"),
            ("Old.md", "x\n"),
        ]);
        let out = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        assert_eq!(out.updated, 2);
        write(&v.root(), "A.md", "no link now\n");
        let skipped = v.undo_move_now(out.undo.as_ref().unwrap()).unwrap().skipped;
        assert_eq!(skipped, 1);
        assert_eq!(read(&v, "A.md"), "no link now\n");
        assert_eq!(read(&v, "B.md"), "[[Old]]\n");
        assert!(skipped_text(1).unwrap().contains("1 note"));
    }

    #[test]
    fn undo_follows_a_rewritten_note_renamed_since() {
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", "x\n")]);
        let out = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        // The user (or an auto-title retitle) renames the linking note.
        v.rename_note(Path::new("A.md"), "A2").unwrap();
        let o = v.undo_move_now(out.undo.as_ref().unwrap()).unwrap();
        assert_eq!((o.updated, o.skipped), (1, 0));
        assert_eq!(read(&v, "A2.md"), "[[Old]]\n");
        assert!(v.root().join("Old.md").is_file());
    }

    #[test]
    fn undo_counts_a_rewritten_note_that_is_gone() {
        let (_d, v) = built_vault_of(&[
            ("A.md", "[[Old]]\n"),
            ("B.md", "[[Old]]\n"),
            ("Old.md", "x\n"),
        ]);
        let out = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        std::fs::remove_file(v.root().join("A.md")).unwrap();
        let o = v.undo_move_now(out.undo.as_ref().unwrap()).unwrap();
        // Never silent: the toast says links in one note were left.
        assert_eq!(o.skipped, 1);
        assert_eq!(read(&v, "B.md"), "[[Old]]\n");
    }

    #[test]
    fn while_a_move_runs_notes_are_not_made_renamed_or_deleted() {
        let (_d, v) = built_vault_of(&[("A.md", "a\n")]);
        let blank = v.new_note(Path::new("")).unwrap();
        v.hold_for_tests(true);
        let busy = |e: std::io::Error| e.kind() == std::io::ErrorKind::ResourceBusy;
        assert!(v.new_note(Path::new("")).is_err_and(busy));
        assert!(v.new_named_note(Path::new("F"), "Plan").is_err_and(busy));
        assert!(!v.root().join("F").exists());
        assert!(matches!(
            v.rename_note(Path::new("A.md"), "B"),
            Err(RenameFailure::Move(MoveError::Busy))
        ));
        assert!(v.root().join("A.md").is_file());
        // An empty note left meanwhile waits for the move, then goes.
        assert!(!v.delete_empty_note(&blank));
        assert!(v.root().join(&blank).is_file());
        v.release_move();
        assert!(!v.root().join(&blank).exists());
        assert!(!v.tree().contains(&blank));
    }

    #[test]
    fn a_dropped_open_rewrite_is_counted() {
        assert_eq!(missed_text(0), None);
        assert!(missed_text(2).unwrap().contains("2 open notes"));
    }

    #[test]
    fn a_taken_name_is_refused_in_any_case_and_nothing_changes() {
        let (_d, v) =
            built_vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", ""), ("new.md", "mine\n")]);
        let e = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap_err();
        assert!(matches!(e, MoveError::Taken), "{e:?}");
        assert_eq!(read(&v, "A.md"), "[[Old]]\n");
        assert!(v.root().join("Old.md").is_file());
    }

    #[test]
    fn a_name_that_differs_only_in_accent_form_is_refused() {
        let (_d, v) = built_vault_of(&[("Old.md", ""), ("caf\u{e9}.md", "mine\n")]);
        let e = v
            .move_item_now(Path::new("Old.md"), Path::new("cafe\u{301}.md"))
            .unwrap_err();
        assert!(matches!(e, MoveError::Taken), "{e:?}");
        assert!(v.root().join("Old.md").is_file());
    }

    #[test]
    fn a_vault_already_holding_two_accent_twins_opens_and_lists_both() {
        let (_d, v) = built_vault_of(&[("caf\u{e9}.md", "one\n"), ("cafe\u{301}.md", "two\n")]);
        assert_eq!(v.entry_names(Path::new("")).unwrap().len(), 2);
        assert_eq!(v.notes().len(), 2);
    }

    #[test]
    fn a_folder_into_itself_or_a_missing_folder_is_refused() {
        let (_d, v) = built_vault_of(&[("F/a.md", ""), ("F/G/b.md", "")]);
        for to in ["F/G/F", "F/F", "Nowhere/F"] {
            let e = v.move_item_now(Path::new("F"), Path::new(to)).unwrap_err();
            assert!(matches!(e, MoveError::Invalid), "{to}: {e:?}");
        }
    }

    #[test]
    fn while_the_index_builds_a_move_is_refused() {
        let (_dir, v) = vault_of(&[("A.md", "[[Old]]"), ("Old.md", "")]);
        let e = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap_err();
        assert!(matches!(e, MoveError::Indexing), "{e:?}");
        assert!(v.root().join("Old.md").is_file());
    }

    #[test]
    fn a_failed_index_is_built_again_and_the_move_still_refused() {
        let (_dir, v) = vault_of(&[("A.md", "[[Old]]"), ("Old.md", "")]);
        let fail = |v: &Vault| {
            let mut b = v.0.borrow_mut();
            let build = b.hub.index.start();
            b.hub.index.fail(build);
        };
        // No worker channel: the second try can't start, so the honest
        // refusal, and nothing was renamed.
        fail(&v);
        let e = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap_err();
        assert!(matches!(e, MoveError::NoIndex), "{e:?}");
        assert!(v.root().join("Old.md").is_file());
        assert_eq!(
            failure_text(&e, "Old", true),
            "Couldn’t read the vault’s links, so “Old” wasn’t renamed"
        );
        // With a worker channel the status goes back to Building: the usual
        // "still reading" refusal.
        let (tx, _rx) = relm4::channel::<IndexMsg>();
        v.0.borrow_mut().hub.index_tx = Some(tx);
        fail(&v);
        let e = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap_err();
        assert!(matches!(e, MoveError::Indexing), "{e:?}");
        assert_eq!(v.index_status(), Status::Building);
        assert!(v.root().join("Old.md").is_file());
    }

    #[test]
    fn create_folder_waits_for_a_running_move() {
        let (d, v) = built_vault_of(&[("a.md", "x")]);
        let mut prep = v
            .prepare_move(Path::new("a.md"), Path::new("b.md"))
            .unwrap();
        assert!(v.move_running());
        assert!(matches!(
            v.create_folder(Path::new(""), "F"),
            Err(FolderError::Busy)
        ));
        assert!(!d.path().join("F").exists());
        let done = prep.task.take().unwrap().run();
        v.finish(prep, done).unwrap();
        assert!(v.create_folder(Path::new(""), "F").is_ok());
    }

    #[test]
    fn a_second_move_is_refused_while_one_runs_and_saves_are_held() {
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", ""), ("Z.md", "")]);
        assert!(!v.move_running());
        let mut prep = v
            .prepare_move(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        assert!(v.move_running());
        let busy = v
            .move_item_now(Path::new("Z.md"), Path::new("Zed.md"))
            .unwrap_err();
        assert!(matches!(busy, MoveError::Busy), "{busy:?}");
        assert_eq!(
            failure_text(&busy, "Z", true),
            "Still updating links. Try again in a moment."
        );
        let done = prep.task.take().unwrap().run();
        let out = v.finish(prep, done).unwrap();
        assert_eq!(out.updated, 1);
        assert!(!v.move_running());
        // A failed one releases the hold too.
        let e = v
            .move_item_now(Path::new("Nope.md"), Path::new("X.md"))
            .unwrap_err();
        assert!(matches!(e, MoveError::Invalid));
        assert!(!v.move_running());
    }

    #[test]
    fn a_note_changed_on_disk_since_it_was_read_is_never_overwritten() {
        // Planning reads nothing; the worker reads A, then an outside program
        // changes it before the batch: simulated by running the worker's
        // steps by hand with A's old bytes.
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", "")]);
        let mut prep = v
            .prepare_move(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        let task = prep.task.take().unwrap();
        let (text, hash) = read_closed(&v.root().join("A.md")).unwrap().unwrap();
        let Plan::Rewrite { before, after } = &task.plan else {
            panic!("a rewrite")
        };
        let edits = rewrite(&text, Path::new("A.md"), &task.moves, before, after);
        write(&v.root(), "A.md", "[[Old]]\nsomeone else typed this\n");
        let job = Job {
            path: "A.md".into(),
            text,
            edits,
            hash: Some(hash),
        };
        let e = task.batch(&[job]).unwrap_err();
        v.release_move();
        assert!(
            matches!(&e, MoveError::Links { name, unrestored: false } if name == "A"),
            "{e:?}"
        );
        assert_eq!(read(&v, "A.md"), "[[Old]]\nsomeone else typed this\n");
        assert!(v.root().join("Old.md").is_file());
    }

    #[test]
    fn undo_refuses_when_the_moved_item_is_no_longer_there() {
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]] x\n"), ("Old.md", "mine\n")]);
        let out = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        // The moved note goes elsewhere and a different file takes its name.
        std::fs::rename(v.root().join("New.md"), v.root().join("Elsewhere.md")).unwrap();
        write(&v.root(), "New.md", "someone else's\n");
        let e = v.undo_move_now(out.undo.as_ref().unwrap()).unwrap_err();
        assert!(matches!(e, MoveError::Changed), "{e:?}");
        assert_eq!(undo_failure_text(&e), "Couldn’t undo the move");
        assert_eq!(read(&v, "New.md"), "someone else's\n");
        assert_eq!(read(&v, "A.md"), "[[New]] x\n");
    }

    #[test]
    fn a_move_holds_the_saves_of_the_notes_it_affects_and_no_others() {
        let h = MoveHold {
            from: "F".into(),
            to: "Other/F".into(),
            open: ["Links.md".into()].into(),
            _app: None,
        };
        // The moved item and what is under it, before and after.
        assert!(h.holds(Path::new("F")));
        assert!(h.holds(Path::new("F/Inner.md")));
        assert!(h.holds(Path::new("Other/F/Inner.md")));
        // An open note whose links are rewritten.
        assert!(h.holds(Path::new("Links.md")));
        // Everything else saves normally.
        assert!(!h.holds(Path::new("Unrelated.md")));
        assert!(!h.holds(Path::new("Other/x.md")));
        assert!(!h.holds(Path::new("Fx/a.md")));
        // And through the vault, for as long as the move runs.
        let (_d, v) = built_vault_of(&[("F/a.md", ""), ("Unrelated.md", "")]);
        assert!(!v.save_held(Path::new("F/a.md")));
        let mut prep = v.prepare_move(Path::new("F"), Path::new("G")).unwrap();
        assert!(v.save_held(Path::new("F/a.md")));
        assert!(!v.save_held(Path::new("Unrelated.md")));
        let done = prep.task.take().unwrap().run();
        v.finish(prep, done).unwrap();
        assert!(!v.save_held(Path::new("G/a.md")));
    }

    #[test]
    fn a_closed_note_the_batch_writes_is_held_if_a_window_opens_it() {
        let h = MoveHold {
            from: "Old.md".into(),
            to: "New.md".into(),
            open: ["Linking.md".into(), "Dir/Other.md".into()].into(),
            _app: None,
        };
        assert!(h.holds(Path::new("Linking.md")));
        assert!(h.holds(Path::new("Dir/Other.md")));
        assert!(!h.holds(Path::new("Dir/Else.md")));
        // Through the vault: every closed candidate is held from planning.
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]]\n"), ("Z.md", "x\n"), ("Old.md", "")]);
        let mut prep = v
            .prepare_move(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        assert!(v.save_held(Path::new("A.md")));
        assert!(!v.save_held(Path::new("Z.md")));
        let done = prep.task.take().unwrap().run();
        v.finish(prep, done).unwrap();
        assert!(!v.save_held(Path::new("A.md")));
    }

    #[test]
    fn quit_and_the_last_window_wait_for_a_running_move_even_with_nothing_dirty() {
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", "")]);
        let ask = |v: &Vault, wins: Option<&[WinId]>| {
            glib::MainContext::new().block_on(v.confirm_leave(wins))
        };
        assert!(ask(&v, None));
        let mut prep = v
            .prepare_move(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        // Quit or a vault switch (every window), and the only window.
        assert!(!ask(&v, None));
        assert!(!ask(&v, Some(&[WinId(1)])));
        let done = prep.task.take().unwrap().run();
        v.finish(prep, done).unwrap();
        assert!(ask(&v, None));
    }

    #[test]
    fn watcher_batches_wait_for_a_running_move_and_replay_after_it() {
        use burrow_core::vault::watch::Change;
        let (d, v) = built_vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", "")]);
        let mut prep = v
            .prepare_move(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        // Something outside makes a note while the worker runs, and the
        // watcher reports it, with the move's own rename.
        write(d.path(), "Outside.md", "hi\n");
        let done = prep.task.take().unwrap().run();
        v.watch_batch(vec![
            Change::Present {
                path: "Outside.md".into(),
                is_dir: false,
            },
            Change::Renamed {
                from: "Old.md".into(),
                to: "New.md".into(),
            },
        ]);
        // Not applied yet: the vault doesn't know the note, and the rename
        // hasn't been seen by `apply_renames` (it would run path_renamed).
        assert!(!v.knows(Path::new("Outside.md")));
        assert!(v.knows(Path::new("Old.md")));
        v.finish(prep, done).unwrap();
        // Replayed after the finish: the rename was already applied once by
        // the move and wasn't repeated; the new note is known.
        assert!(v.knows(Path::new("Outside.md")));
        assert!(v.knows(Path::new("New.md")) && !v.knows(Path::new("Old.md")));
        assert!(v.0.borrow().moves.queued() == 0);
        // With no move running a batch goes straight in.
        write(d.path(), "Later.md", "x\n");
        v.watch_batch(vec![Change::Present {
            path: "Later.md".into(),
            is_dir: false,
        }]);
        assert!(v.knows(Path::new("Later.md")));
    }

    #[test]
    fn undo_is_void_once_a_later_rename_touched_the_names() {
        let (d, v) = built_vault_of(&[("A.md", "[[Old]] x\n"), ("Old.md", "mine\n")]);
        let out = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        // New -> Elsewhere, then a new note takes the name "New" (an
        // auto-title, say), written by Burrow.
        v.rename_note(Path::new("New.md"), "Elsewhere").unwrap();
        write(d.path(), "New.md", "a different note\n");
        v.note_written(Path::new("New.md"), content_hash(b"a different note\n"));
        let e = v.undo_move_now(out.undo.as_ref().unwrap()).unwrap_err();
        assert!(matches!(e, MoveError::Changed), "{e:?}");
        assert_eq!(read(&v, "New.md"), "a different note\n");
        assert_eq!(read(&v, "A.md"), "[[New]] x\n");
        // A rename elsewhere doesn't void it.
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]] x\n"), ("Old.md", ""), ("Z.md", "")]);
        let out = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        v.rename_note(Path::new("Z.md"), "Zed").unwrap();
        v.undo_move_now(out.undo.as_ref().unwrap()).unwrap();
        assert_eq!(read(&v, "A.md"), "[[Old]] x\n");
    }

    #[test]
    fn a_move_whose_task_is_gone_lets_go_instead_of_staying_running() {
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", "")]);
        let mut prep = v
            .prepare_move(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        prep.task = None;
        let result = std::rc::Rc::new(std::cell::RefCell::new(None));
        let r = result.clone();
        v.start(prep, Box::new(move |res| *r.borrow_mut() = Some(res)));
        assert!(!v.move_running());
        assert!(matches!(
            result.borrow().as_ref(),
            Some(Err(MoveError::Invalid))
        ));
    }

    #[test]
    fn undo_accepts_a_moved_note_that_burrow_saved_since() {
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]] x\n"), ("Old.md", "mine\n")]);
        let out = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        // The autosave: a new file (new inode) at the new name, remembered.
        let full = v.root().join("New.md");
        burrow_core::fs::write_atomic(&full, "mine, edited\n").unwrap();
        v.note_written(Path::new("New.md"), content_hash(b"mine, edited\n"));
        v.undo_move_now(out.undo.as_ref().unwrap()).unwrap();
        assert_eq!(read(&v, "Old.md"), "mine, edited\n");
        assert_eq!(read(&v, "A.md"), "[[Old]] x\n");
    }

    #[test]
    fn the_watchers_report_of_a_note_move_changes_nothing() {
        use burrow_core::vault::watch::Change;
        let (d, v) = built_vault_of(&[
            ("A.md", "[[Old]] a\n"),
            ("B.md", "[[Old]] b\n"),
            ("Old.md", "# Old\n"),
        ]);
        // Both linking notes and the moved one are in windows.
        v.claim(WinId(1), Path::new("A.md")).unwrap();
        v.claim(WinId(2), Path::new("Old.md")).unwrap();
        // What the moved note's pane last read.
        v.fake_effects()
            .set_pane_base("New.md", content_hash(b"# Old\n"));
        v.move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        let _ = sent(&v);
        // What the debouncer reports: the rewritten notes, then the rename.
        v.apply(vec![
            Change::Present {
                path: "A.md".into(),
                is_dir: false,
            },
            Change::Present {
                path: "B.md".into(),
                is_dir: false,
            },
            Change::Renamed {
                from: "Old.md".into(),
                to: "New.md".into(),
            },
        ]);
        let msgs = sent(&v);
        assert!(
            !msgs
                .iter()
                .any(|(_, m)| matches!(m, Sent::ChangedOnDisk(_) | Sent::DeletedOnDisk(_))),
            "{msgs:?}"
        );
        // The index still holds the rewritten links, and the claim followed.
        assert_eq!(links_of(&v, "A.md"), ["New"]);
        assert_eq!(links_of(&v, "B.md"), ["New"]);
        assert!(backlinked(&v, "New.md"));
        assert_eq!(v.owner_of(Path::new("New.md")), Some(WinId(2)));
        a_real_edit_is_reported(&d, &v, "A.md", WinId(1));
    }

    #[test]
    fn the_watchers_report_of_a_folder_move_changes_nothing() {
        use burrow_core::vault::watch::Change;
        let (d, v) = built_vault_of(&[
            ("F/Inner.md", "[[Out]] and [r](../Out.md)\n"),
            ("Out.md", "[[Inner]]\n"),
            ("Other/x.md", ""),
        ]);
        v.claim(WinId(1), Path::new("F/Inner.md")).unwrap();
        v.claim(WinId(2), Path::new("Out.md")).unwrap();
        v.fake_effects().set_pane_base(
            "Other/F/Inner.md",
            content_hash(b"[[Out]] and [r](../Out.md)\n"),
        );
        v.move_item_now(Path::new("F"), Path::new("Other/F"))
            .unwrap();
        let _ = sent(&v);
        v.apply(vec![
            Change::Present {
                path: "F/Inner.md".into(),
                is_dir: false,
            },
            Change::Renamed {
                from: "F".into(),
                to: "Other/F".into(),
            },
        ]);
        let msgs = sent(&v);
        assert!(
            !msgs
                .iter()
                .any(|(_, m)| matches!(m, Sent::ChangedOnDisk(_) | Sent::DeletedOnDisk(_))),
            "{msgs:?}"
        );
        assert_eq!(links_of(&v, "Other/F/Inner.md"), ["Out", "../../Out.md"]);
        assert_eq!(v.owner_of(Path::new("Other/F/Inner.md")), Some(WinId(1)));
        assert!(v.is_own_write(Path::new("Other/F/Inner.md")));
        a_real_edit_is_reported(&d, &v, "Out.md", WinId(2));
    }

    /// The control for "nothing was reported": the same recorder does see
    /// an edit from outside, so an empty result above isn't an empty
    /// recording.
    fn a_real_edit_is_reported(d: &tempfile::TempDir, v: &Vault, rel: &str, win: WinId) {
        let _ = sent(v);
        write(d.path(), rel, "edited elsewhere\n");
        v.apply(vec![present(rel, false)]);
        let msgs = sent(v);
        assert!(
            msgs.contains(&(win, Sent::ChangedOnDisk(rel.into()))),
            "{msgs:?}"
        );
    }

    #[test]
    fn an_unwritable_linking_note_fails_the_move_and_reverts_everything() {
        let (_d, v) = built_vault_of(&[
            ("Ok.md", "[[Old]]\n"),
            ("Locked/L.md", "[[Old]]\n"),
            ("Old.md", "x\n"),
        ]);
        let locked = v.root().join("Locked");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(locked.join("probe"), "").is_ok() {
            // Running as root: the folder is writable regardless.
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
            burrow_core::fixture::skip_test("directory permissions are not enforced for this user");
            return;
        }
        let e = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap_err();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            matches!(&e, MoveError::Links { name, unrestored: false } if name == "L"),
            "{e:?}"
        );
        // Everything is as it was: no rename, no partial rewrite, no litter.
        assert_eq!(read(&v, "Ok.md"), "[[Old]]\n");
        assert_eq!(read(&v, "Locked/L.md"), "[[Old]]\n");
        assert!(v.root().join("Old.md").is_file() && !v.root().join("New.md").exists());
        let litter: Vec<_> = std::fs::read_dir(v.root())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with(".burrow-"))
            .collect();
        assert!(litter.is_empty(), "{litter:?}");
        assert!(backlinked(&v, "Old.md"));
    }

    #[test]
    fn a_rename_the_disk_refuses_is_a_plain_rename_failure() {
        let (_d, v) = built_vault_of(&[("Locked/Old.md", "x\n"), ("A.md", "[[Old]]\n")]);
        let locked = v.root().join("Locked");
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        if std::fs::write(locked.join("probe"), "").is_ok() {
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
            burrow_core::fixture::skip_test("directory permissions are not enforced for this user");
            return;
        }
        let e = v
            .move_item_now(Path::new("Locked/Old.md"), Path::new("Locked/New.md"))
            .unwrap_err();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(e, MoveError::Rename(_)), "{e:?}");
        assert_eq!(read(&v, "A.md"), "[[Old]]\n");
        assert_eq!(
            failure_text(&e, "Old", true),
            "Couldn’t rename “Old”".to_string()
        );
    }

    #[test]
    fn burrows_own_rewrites_and_rename_are_not_outside_changes() {
        let (_d, v) = built_vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", "")]);
        v.move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        // A was written by Burrow, and its hash is remembered under its path.
        assert!(v.is_own_write(Path::new("A.md")));
        // The watcher's report of the rename finds nothing new to do.
        assert!(!v.knows(Path::new("Old.md")) && v.knows(Path::new("New.md")));
    }

    #[test]
    fn a_copied_link_is_the_shortest_name_that_is_unambiguous() {
        let (_d, v) = built_vault_of(&[
            ("Homelab/NAS.md", ""),
            ("Work/Plan.md", ""),
            ("Work/Notes.md", ""),
            ("Journal/Notes.md", ""),
        ]);
        assert_eq!(v.link_text(Path::new("Homelab/NAS.md")), "[[NAS]]");
        assert_eq!(v.link_text(Path::new("Work/Notes.md")), "[[Work/Notes]]");
        // Before the index is built: the vault path.
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "A/B.md", "");
        let early = vault_in(dir.path());
        assert_eq!(early.link_text(Path::new("A/B.md")), "[[A/B]]");
    }

    #[test]
    fn an_open_pane_burrow_never_saves_is_skipped_not_counted() {
        use OpenTake::*;
        // (loaded, can_write, discarded, stuck, required)
        assert_eq!(open_decision(true, true, false, false, true), Take);
        // A read-only pane (not valid UTF-8, too large) and a discarded one
        // are like closed notes Burrow doesn't edit, even when required.
        assert_eq!(open_decision(true, false, false, false, true), Skip);
        assert_eq!(open_decision(true, true, true, false, true), Skip);
        assert_eq!(open_decision(false, false, false, false, true), Skip);
        // One that can't take the edit now fails the move only if it links.
        assert_eq!(open_decision(false, true, false, false, true), Fail);
        assert_eq!(open_decision(true, true, false, true, true), Fail);
        assert_eq!(open_decision(false, true, false, false, false), Skip);
        assert_eq!(open_decision(true, true, false, true, false), Skip);
    }

    /// An open note's buffer.
    struct Fake(std::cell::RefCell<String>);
    impl OpenBuffer for Fake {
        fn text(&self) -> Option<String> {
            Some(self.0.borrow().clone())
        }
        fn apply(&self, expected: &str, edits: &[(std::ops::Range<usize>, String)]) -> bool {
            if *self.0.borrow() != expected {
                return false;
            }
            let edits: Vec<Edit> = edits
                .iter()
                .map(|(r, n)| Edit {
                    range: r.clone(),
                    old: String::new(),
                    new: n.clone(),
                })
                .collect();
            let new = apply(expected, &edits);
            *self.0.borrow_mut() = new;
            true
        }
    }

    fn open_plan(text: &str) -> (Moves, Catalog, Catalog, Vec<Edit>) {
        let moves = Moves::new(vec![("Old.md".into(), "New.md".into())]);
        let before = Catalog::new(["Old.md".into(), "n.md".into()]);
        let after = Catalog::new(["New.md".into(), "n.md".into()]);
        let edits = rewrite(text, Path::new("n.md"), &moves, &before, &after);
        (moves, before, after, edits)
    }

    #[test]
    fn typing_while_the_worker_runs_recomputes_the_open_notes_edits() {
        let snapshot = "see [[Old]] here\n";
        let (moves, before, after, planned) = open_plan(snapshot);
        // The user typed a line above, and another link, after the snapshot.
        let typed = "new first line\nsee [[Old]] here and [[Old]]\n";
        let buf = Fake(std::cell::RefCell::new(typed.into()));
        let again = |t: &str| Some(rewrite(t, Path::new("n.md"), &moves, &before, &after));
        let landed = land_in_buffer(&buf, snapshot, planned, again).unwrap();
        assert!(
            matches!(&landed, Landed::Edits(e) if e.len() == 2),
            "{landed:?}"
        );
        assert_eq!(
            buf.text().unwrap(),
            "new first line\nsee [[New]] here and [[New]]\n"
        );
    }

    #[test]
    fn an_unchanged_buffer_takes_the_planned_edits_and_a_removed_link_is_nothing() {
        let snapshot = "see [[Old]]\n";
        let (moves, before, after, planned) = open_plan(snapshot);
        let again = |t: &str| Some(rewrite(t, Path::new("n.md"), &moves, &before, &after));
        let buf = Fake(std::cell::RefCell::new(snapshot.into()));
        let landed = land_in_buffer(&buf, snapshot, planned.clone(), again).unwrap();
        assert_eq!(landed, Landed::Edits(planned.clone()));
        assert_eq!(buf.text().unwrap(), "see [[New]]\n");
        // The user deleted the link meanwhile: nothing to do, nothing counted.
        let buf = Fake(std::cell::RefCell::new("no link now\n".into()));
        let landed = land_in_buffer(&buf, snapshot, planned.clone(), again).unwrap();
        assert_eq!(landed, Landed::Nothing);
        assert_eq!(buf.text().unwrap(), "no link now\n");
        // Undo's recompute failing: skipped, buffer untouched.
        let buf = Fake(std::cell::RefCell::new("changed\n".into()));
        let landed = land_in_buffer(&buf, snapshot, planned, |_| None).unwrap();
        assert_eq!(landed, Landed::Skipped);
        assert_eq!(buf.text().unwrap(), "changed\n");
    }

    #[test]
    fn failure_copy() {
        let e = MoveError::Links {
            name: "Plan".into(),
            unrestored: false,
        };
        assert_eq!(
            failure_text(&e, "x", true),
            "Couldn’t update links in “Plan”"
        );
        let e = MoveError::Links {
            name: "Plan".into(),
            unrestored: true,
        };
        assert_eq!(
            failure_text(&e, "x", true),
            "Couldn’t update links in “Plan”. The vault may be partly changed."
        );
        let e = MoveError::PartlyMoved { name: "Old".into() };
        assert_eq!(
            failure_text(&e, "x", true),
            "Couldn’t move “Old”. The vault may be partly changed."
        );
        assert_eq!(
            undo_failure_text(&MoveError::Busy),
            "Couldn’t undo the move"
        );
        assert_eq!(updated_text(1), "Updated links in 1 note");
        assert_eq!(updated_text(3), "Updated links in 3 notes");
        assert!(skipped_text(0).is_none());
    }
}
