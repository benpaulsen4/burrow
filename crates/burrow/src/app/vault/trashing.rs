//! NOTE-07: delayed trash. Deleting a note or a folder hides it at once and
//! trashes it six seconds later, on quit, or when something takes its name.
//!
//! How it works (decisions in spec §20):
//! - **Hidden means gone from the vault, not from the disk.** `trash_item`
//!   queues the path in `TrashQueue` and runs `sync_subtree`, which treats
//!   hidden paths as absent: the entries, the tree, the index (so link
//!   resolution, autocomplete and backlinks), `state.json`'s recent list,
//!   and every window's history lose it, exactly as if it had been deleted
//!   from outside. Undo takes it out of the queue and runs the same scan
//!   again, which brings it all back. Nothing needs filtering at the reader.
//! - **The watcher** sees the item on disk the whole time. Events for hidden
//!   paths are ignored (`TrashState::hides`), so the tree never flickers it
//!   back; an outside rename of a pending item remaps the queue
//!   (`pending_renamed`); the removal event after the real trash finds
//!   nothing to do.
//! - **Committing** is `gio::File::trash`, run asynchronously (`start_commits`)
//!   for the timer and for a second deletion, and blocking only for quit and
//!   for a name conflict, which need the name free now. While an async commit
//!   runs the item sits in `TrashState::committing`, still hidden, and the
//!   application is held so it can't exit halfway. A move waits for it
//!   (`trash_committing`).
//! - **Names.** A pending item's name counts as free in every "taken" check
//!   (`stems_in_folder`, `entry_names`), and whatever then creates that name
//!   (new note, New Folder, rename, move, a note made from a link) first
//!   calls `commit_conflicting`, which trashes the pending item now. That is
//!   the single rule; there is no other way a pending name is touched.
//! - **No trash.** `access::can-trash` is asked before the toast, so a
//!   location without trash goes straight to "Delete “Name” Permanently?"
//!   (`TrashError::NoTrash`, the window asks). If the trash call itself says
//!   "not supported" later, the same question is asked then. Nothing is ever
//!   deleted permanently without it; at quit the item is left on disk.
//! - **Undo tokens of moves.** A trashed item's name can be taken by another
//!   note before Undo of an earlier move runs, so the trash is logged in
//!   `Inner::renames` (as a rename to a name that can't exist) and
//!   `renamed_since` voids those tokens.

use super::*;
use crate::app::paths::ident;
use crate::i18n::{gettext, gettext_f};
use burrow_core::trash::{Pending, TrashQueue};
use std::time::Instant;

/// Why a trash or a permanent delete didn't start.
#[derive(Debug)]
pub enum TrashError {
    /// A move is running on its worker (its renames could race this).
    Busy,
    /// The item is gone, or already waiting for the trash.
    Missing,
    /// This location has no trash: ask before deleting for good.
    NoTrash,
}

/// Why Undo of a trash didn't restore the item.
#[derive(Debug, PartialEq, Eq)]
pub enum UndoError {
    /// A move is running on its worker (`request_undo` waits for it).
    Busy,
    /// The six seconds ran out and the trash is on its way: it may still
    /// fail, which brings the item back by itself.
    Committing,
    /// The trash has happened.
    Committed,
}

/// An Undo asked for while a move ran (`Vault::request_undo`).
pub(super) type DeferredUndo = (u64, Box<dyn FnOnce(Result<PathBuf, UndoError>)>);

/// How a trash (or delete) ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TrashEnd {
    Done,
    /// The location has no trash.
    NoTrash,
    /// The user said no to the permanent delete: the item stays.
    Cancelled,
    Failed(String),
}

/// What an item took out of `state.json` when it was hidden, to give back on
/// Undo.
#[derive(Debug)]
pub(super) struct Meta {
    id: u64,
    /// The window that deleted it: the one a later question is asked in.
    win: WinId,
    recent: Vec<PathBuf>,
    auto_titled: Vec<PathBuf>,
    expanded: Vec<PathBuf>,
}

impl Meta {
    fn of(id: u64, win: WinId, state: &VaultState, path: &Path) -> Meta {
        let under = |p: &&PathBuf| p.starts_with(path);
        Meta {
            id,
            win,
            recent: state.recent.iter().filter(under).cloned().collect(),
            auto_titled: state.auto_titled.iter().filter(under).cloned().collect(),
            expanded: state.expanded.iter().filter(under).cloned().collect(),
        }
    }

    /// `from` was renamed to `to`: the saved paths follow.
    pub(super) fn remap(&mut self, from: &Path, to: &Path) {
        for p in self
            .recent
            .iter_mut()
            .chain(&mut self.auto_titled)
            .chain(&mut self.expanded)
        {
            if let Some(n) = vault::reprefix(p, from, to) {
                *p = n;
            }
        }
    }

    fn restore(self, state: &mut VaultState) {
        for p in self.recent {
            if !state.recent.contains(&p) {
                state.recent.push(p);
            }
        }
        state.auto_titled.extend(self.auto_titled);
        state.expanded.extend(self.expanded);
    }
}

/// NOTE-07: what waits for the trash and what is on its way there.
pub(super) struct TrashState {
    /// Items waiting to be trashed. Hidden everywhere (tree, index, name
    /// checks, history) but still on disk.
    queue: TrashQueue,
    /// What each pending item took out of `state.json`, for Undo.
    meta: Vec<Meta>,
    /// Items on their way to the trash (or being deleted) on a worker: out
    /// of the queue, still on disk, still hidden.
    committing: Vec<(u64, PathBuf)>,
    commit_seq: u64,
    /// The window that asked for each commit (by key), for its question.
    commit_win: HashMap<u64, WinId>,
    /// The queue id of each commit that came from the queue (by key), so an
    /// Undo can tell "on its way" from "done".
    commit_ids: HashMap<u64, u64>,
    /// Undos asked for during a move, run when it is over.
    undo_requested: Vec<DeferredUndo>,
}

impl TrashState {
    pub(super) fn new() -> Self {
        TrashState {
            queue: TrashQueue::new(),
            meta: Vec::new(),
            committing: Vec::new(),
            commit_seq: 0,
            commit_win: HashMap::new(),
            commit_ids: HashMap::new(),
            undo_requested: Vec::new(),
        }
    }

    /// The path is, or is under, an item waiting to be trashed or on its
    /// way to the trash.
    pub(super) fn hides(&self, rel: &Path) -> bool {
        self.queue.hides(rel) || self.committing.iter().any(|(_, p)| rel.starts_with(p))
    }

    /// The path is, or is under, an item waiting to be trashed (not one on
    /// its way): its name counts as free.
    pub(super) fn pending(&self, rel: &Path) -> bool {
        self.queue.hides(rel)
    }

    /// Queue `rel`, with what it takes out of `state`. Returns its id and
    /// what the queue let go of (an earlier item, to commit now).
    fn push(
        &mut self,
        win: WinId,
        rel: &Path,
        now: Instant,
        state: &VaultState,
    ) -> (u64, Vec<Pending>) {
        let (id, committed) = self.queue.push(rel.to_path_buf(), now);
        self.meta.push(Meta::of(id, win, state, rel));
        (id, committed)
    }

    /// Items just taken out of the queue are on their way: hidden until
    /// they are gone (or restored). Returns them with their keys.
    fn begin(&mut self, items: Vec<Pending>) -> Vec<(u64, PathBuf)> {
        items
            .into_iter()
            .map(|p| {
                let win = self
                    .meta
                    .iter()
                    .position(|m| m.id == p.id)
                    .map(|i| self.meta.remove(i).win);
                let key = self.next_key(p.path.clone());
                self.commit_ids.insert(key, p.id);
                if let Some(w) = win {
                    self.commit_win.insert(key, w);
                }
                (key, p.path)
            })
            .collect()
    }

    /// A permanent delete that `win` asked for is on its way. Returns its
    /// key.
    fn begin_delete(&mut self, win: WinId, rel: &Path) -> u64 {
        let key = self.next_key(rel.to_path_buf());
        self.commit_win.insert(key, win);
        key
    }

    fn next_key(&mut self, rel: PathBuf) -> u64 {
        self.commit_seq += 1;
        let key = self.commit_seq;
        self.committing.push((key, rel));
        key
    }

    /// The commit `key` ended, one way or another.
    fn end(&mut self, key: u64) {
        self.committing.retain(|(k, _)| *k != key);
        self.commit_win.remove(&key);
        self.commit_ids.remove(&key);
    }

    /// Undo of the item `id`: out of the queue, with what it took given
    /// back to `state`.
    fn undo(&mut self, id: u64, state: &mut VaultState) -> Result<Pending, UndoError> {
        let Some(pending) = self.queue.undo(id) else {
            return Err(if self.commit_ids.values().any(|i| *i == id) {
                UndoError::Committing
            } else {
                UndoError::Committed
            });
        };
        if let Some(i) = self.meta.iter().position(|m| m.id == id) {
            let meta = self.meta.remove(i);
            meta.restore(state);
        }
        Ok(pending)
    }

    /// `from` was renamed to `to`: a pending item at or under it follows.
    pub(super) fn remap(&mut self, from: &Path, to: &Path) {
        self.queue.remap(from, to);
        for m in &mut self.meta {
            m.remap(from, to);
        }
    }

    /// The window that asked for the commit `key`, if it said.
    fn window_of(&self, key: u64) -> Option<WinId> {
        self.commit_win.get(&key).copied()
    }
}

/// What a worker commit does when the trash says "not supported".
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Trash it; on "not supported" ask, then delete.
    Trash,
    /// The user already agreed to delete it for good.
    Delete,
}

impl Vault {
    /// NOTE-07: move `rel` (a note or a folder, vault-relative) to the trash
    /// in six seconds. It is gone from the vault now (see the module docs);
    /// the returned id is what `undo_trash` takes. `win` is the window that
    /// asked: the others are told so they can leave the note if they show
    /// it, and the caller does the same for itself. An item queued before
    /// starts its (asynchronous) commit now, as a new deletion replaces the
    /// toast.
    pub fn trash_item(&self, win: WinId, rel: &Path) -> Result<u64, TrashError> {
        self.check_deletable(rel)?;
        if !self.fx().can_trash(&self.root().join(rel)) {
            return Err(TrashError::NoTrash);
        }
        let now = self.fx().now();
        let (id, committed) = {
            let mut b = self.0.borrow_mut();
            let b = &mut *b;
            let (id, committed) = b.trash.push(win, rel, now, &b.state);
            // The trash is a path change for the Undo tokens of moves.
            b.log_removed(rel);
            (id, committed)
        };
        // Out of the queue means "on its way": hidden all the same.
        let committed = self.begin_commit(committed);
        self.hide(Some(win), rel);
        self.start_commits(committed);
        self.arm_timer();
        Ok(id)
    }

    /// NOTE-07: delete `rel` for good, after the user said yes to "Delete
    /// “Name” Permanently?". Hidden at once like a trash, but there is no
    /// Undo.
    pub fn delete_permanently(&self, win: WinId, rel: &Path) -> Result<(), TrashError> {
        self.check_deletable(rel)?;
        let items = {
            let mut b = self.0.borrow_mut();
            b.log_removed(rel);
            let key = b.trash.begin_delete(win, rel);
            vec![(key, rel.to_path_buf())]
        };
        self.hide(Some(win), rel);
        for (key, rel) in items {
            self.spawn_commit(key, rel, Mode::Delete);
        }
        Ok(())
    }

    fn check_deletable(&self, rel: &Path) -> Result<(), TrashError> {
        if self.move_running() {
            return Err(TrashError::Busy);
        }
        if rel.as_os_str().is_empty()
            || self.0.borrow().trash.hides(rel)
            || std::fs::symlink_metadata(self.root().join(rel)).is_err()
        {
            return Err(TrashError::Missing);
        }
        Ok(())
    }

    /// Undo of a trash (E3): the item comes back to the tree, the index and
    /// `state.json`'s lists. Refused while a move runs, and once the trash
    /// has happened. Returns the item's path (it may have been renamed
    /// from outside meanwhile).
    pub fn undo_trash(&self, id: u64) -> Result<PathBuf, UndoError> {
        if self.move_running() {
            return Err(UndoError::Busy);
        }
        let pending = {
            let mut b = self.0.borrow_mut();
            let b = &mut *b;
            let pending = b.trash.undo(id, &mut b.state)?;
            b.log_restored(&pending.path);
            pending
        };
        self.resync(&pending.path);
        Ok(pending.path)
    }

    /// `undo_trash`, but an Undo asked for while a move runs isn't lost: it
    /// is remembered and runs when the move is over (`release_move`, after
    /// the queued watcher batches), and the item isn't trashed meanwhile (the
    /// timer waits for the move too). `done` gets the result, now or then.
    pub fn request_undo(&self, id: u64, done: impl FnOnce(Result<PathBuf, UndoError>) + 'static) {
        if self.move_running() {
            self.0
                .borrow_mut()
                .trash
                .undo_requested
                .push((id, Box::new(done)));
        } else {
            done(self.undo_trash(id));
        }
    }

    /// The move is over: the Undos asked for meanwhile run.
    pub(super) fn run_requested_undos(&self) {
        let asked = std::mem::take(&mut self.0.borrow_mut().trash.undo_requested);
        for (id, done) in asked {
            done(self.undo_trash(id));
        }
    }

    /// A move must wait: an item is on its way to the trash, and a rename
    /// could run under it. (Watcher batches don't wait: hidden paths are
    /// ignored by `apply`.)
    pub(super) fn trash_committing(&self) -> bool {
        !self.0.borrow().trash.committing.is_empty()
    }

    /// NOTE-07: something is about to take the name `rel`. A pending trash of
    /// it (or of a folder containing it) commits first, so the name is
    /// really free. Fails, with the item restored, if the trash can't take
    /// it (no trash here: the user hasn't agreed to delete it).
    pub(super) fn commit_conflicting(&self, rel: &Path) -> io::Result<()> {
        let items = {
            let mut b = self.0.borrow_mut();
            let taken = b.trash.queue.take_conflicting(rel);
            drop(b);
            self.begin_commit(taken)
        };
        let fx = self.fx();
        let mut failed = None;
        for (key, path) in items {
            let end = fx.trash_blocking(&self.root().join(&path));
            if end != TrashEnd::Done {
                failed = Some(match &end {
                    TrashEnd::Failed(m) => m.clone(),
                    _ => gettext("This location has no trash"),
                });
            }
            self.commit_done(key, &path, end);
        }
        match failed {
            None => Ok(()),
            Some(m) => Err(io::Error::other(m)),
        }
    }

    /// Quit (or leaving the vault): everything pending is trashed now. An
    /// item the trash can't take stays where it is; the user is never asked
    /// at this point and nothing is deleted for good.
    pub fn commit_all_now(&self) {
        let items = {
            let mut b = self.0.borrow_mut();
            let all = b.trash.queue.drain();
            drop(b);
            self.begin_commit(all)
        };
        let fx = self.fx();
        for (key, path) in items {
            let end = fx.trash_blocking(&self.root().join(&path));
            if end != TrashEnd::Done {
                eprintln!(
                    "burrow: couldn't trash {} at quit ({end:?}); it stays where it is",
                    path.display()
                );
            }
            self.end_commit(key);
        }
    }

    /// Items just taken out of the queue are on their way: hidden until they
    /// are gone (or restored). Returns them with their keys.
    fn begin_commit(&self, items: Vec<Pending>) -> Vec<(u64, PathBuf)> {
        self.0.borrow_mut().trash.begin(items)
    }

    /// Run the commits of items from the queue: on a worker, asynchronously.
    fn start_commits(&self, items: Vec<(u64, PathBuf)>) {
        for (key, rel) in items {
            self.spawn_commit(key, rel, Mode::Trash);
        }
    }

    fn spawn_commit(&self, key: u64, rel: PathBuf, mode: Mode) {
        let vault = self.clone();
        let fx = self.fx();
        self.fx().spawn(Box::pin(async move {
            let abs = vault.root().join(&rel);
            let mut end = match mode {
                Mode::Trash => fx.trash(abs.clone()).await,
                Mode::Delete => TrashEnd::NoTrash,
            };
            if end == TrashEnd::NoTrash {
                // The location has no trash (and `can_trash` didn't know):
                // ask now, then delete or keep. Not held while it is open.
                // What is deleted is what was asked about.
                let asked = ident(&abs);
                let agreed = mode == Mode::Delete
                    || (vault.ask_delete_permanently(key, &rel).await && ident(&abs) == asked);
                end = if agreed {
                    fx.delete(abs.clone()).await
                } else {
                    TrashEnd::Cancelled
                };
            }
            vault.commit_done(key, &rel, end);
        }));
    }

    /// "Delete “Name” Permanently?", for a commit whose trash said "not
    /// supported". No window to ask in (the app is closing) means no.
    async fn ask_delete_permanently(&self, key: u64, rel: &Path) -> bool {
        // The window that deleted the item, else any.
        let win = {
            let b = self.0.borrow();
            b.trash
                .window_of(key)
                .and_then(|id| b.wins.windows.get(&id))
                .or_else(|| b.wins.windows.values().next())
                .map(|e| e.ctl.widget().clone())
        };
        let fx = self.fx();
        fx.ask_delete_permanently(win, item_label(rel)).await
    }

    fn end_commit(&self, key: u64) {
        self.0.borrow_mut().trash.end(key);
    }

    /// A commit ended. The item is gone (nothing to do: the watcher's
    /// removal finds nothing), or it stays and comes back into the vault.
    pub(super) fn commit_done(&self, key: u64, rel: &Path, end: TrashEnd) {
        self.end_commit(key);
        match end {
            TrashEnd::Done => {}
            TrashEnd::Cancelled | TrashEnd::NoTrash => self.resync(rel),
            TrashEnd::Failed(msg) => {
                eprintln!("burrow: couldn't trash {}: {msg}", rel.display());
                self.resync(rel);
                self.say(gettext_f(
                    "Couldn’t move “{name}” to the trash",
                    &[("name", &item_label(rel))],
                ));
            }
        }
    }

    /// The six seconds are up (or a move that held it back is over): commit
    /// what is due.
    fn commit_due(&self) {
        if self.move_running() {
            // The move's renames could pass under a trash.
            self.arm_timer_after(Duration::from_millis(500));
            return;
        }
        let now = self.fx().now();
        let due = self.0.borrow_mut().trash.queue.due(now);
        let items = self.begin_commit(due);
        self.start_commits(items);
    }

    fn arm_timer(&self) {
        self.arm_timer_after(TrashQueue::DELAY + Duration::from_millis(50));
    }

    fn arm_timer_after(&self, after: Duration) {
        let weak = self.downgrade();
        self.fx().after(
            after,
            Box::new(move || {
                if let Some(v) = weak.upgrade() {
                    v.commit_due();
                }
            }),
        );
    }

    /// Hide `rel`: nobody has it open, the other windows are told, and the
    /// scan finds it gone.
    fn hide(&self, win: Option<WinId>, rel: &Path) {
        self.0.borrow_mut().wins.claims.removed_under(rel);
        let others: Vec<WinId> = self
            .0
            .borrow()
            .wins
            .windows
            .keys()
            .copied()
            .filter(|id| Some(*id) != win)
            .collect();
        for id in others {
            self.send(id, WinMsg::Trashed(rel.to_path_buf()));
        }
        self.resync(rel);
    }

    /// Make the vault agree with the disk at `rel`, and tell the windows.
    /// Hidden paths count as absent.
    fn resync(&self, rel: &Path) {
        let changed = self.sync_subtree(rel);
        self.flush_index_reads(&[]);
        if changed {
            self.tree_changed();
        }
    }

    /// A pending item was renamed from outside: the queue follows it.
    pub(super) fn pending_renamed(&self, from: &Path, to: &Path) {
        self.0.borrow_mut().trash.remap(from, to);
    }

    /// Say something in a window (any): a failure with nobody to ask.
    fn say(&self, text: String) {
        let msg = WinMsg::Toast(text);
        self.fx().sending(WinId(0), &msg);
        let first = self.0.borrow().wins.windows.keys().next().copied();
        if let Some(id) = first {
            self.send(id, msg);
        }
    }
}

impl Inner {
    /// Log the removal of `rel` as a rename to a name that can't exist (one
    /// per removal), so a move's Undo token that touches it is void
    /// (`renamed_since`).
    fn log_removed(&mut self, rel: &Path) {
        let gone = PathBuf::from(format!(".burrow-trashed-{}", self.rename_gen + 1));
        self.log_path_change(rel.to_path_buf(), gone);
    }

    /// An Undo of a trash: the last removal of `rel` is reversed, so a
    /// move's Undo finds the note again (`renamed_after`).
    fn log_restored(&mut self, rel: &Path) {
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

    fn log_path_change(&mut self, from: PathBuf, to: PathBuf) {
        self.rename_gen += 1;
        let gen_ = self.rename_gen;
        self.renames.push_back((gen_, from, to));
        if self.renames.len() > 256 {
            self.renames.pop_front();
        }
    }
}

/// What a note or a folder is called in a toast or a dialog.
fn item_label(rel: &Path) -> String {
    if vault::is_note_path(rel) {
        rel.file_stem()
    } else {
        rel.file_name()
    }
    .map(|n| n.to_string_lossy().into_owned())
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;

    fn trashed(v: &Vault) -> Vec<PathBuf> {
        v.fake_effects().trashed()
    }

    #[test]
    fn a_trash_the_platform_refuses_asks_then_deletes() {
        let (dir, v) = built_vault_of(&[("a.md", "x")]);
        let fx = v.fake_effects();
        // `access::can-trash` didn't know; the trash call says "not supported".
        fx.set_trash_supported(false);
        fx.set_trash_query(true);
        fx.answer_delete_permanently(true);
        v.trash_item(WinId(1), Path::new("a.md")).unwrap();
        fx.advance(TrashQueue::DELAY + Duration::from_millis(60));
        run_until(&v, || !dir.path().join("a.md").exists());
        assert_eq!(fx.asked_delete_permanently(), ["a"]);
        assert!(!v.knows(Path::new("a.md")));
        assert!(v.0.borrow().trash.committing.is_empty());
    }

    #[test]
    fn a_trash_the_platform_refuses_is_kept_when_the_user_says_no() {
        let (dir, v) = built_vault_of(&[("a.md", "x")]);
        let fx = v.fake_effects();
        fx.set_trash_supported(false);
        fx.set_trash_query(true);
        v.trash_item(WinId(1), Path::new("a.md")).unwrap();
        fx.advance(TrashQueue::DELAY + Duration::from_millis(60));
        settle(&v);
        assert_eq!(fx.asked_delete_permanently(), ["a"]);
        assert!(dir.path().join("a.md").exists());
        assert!(v.knows(Path::new("a.md")), "back in the vault");
        assert!(v.tree().contains(Path::new("a.md")));
        assert!(v.0.borrow().trash.committing.is_empty());
    }

    #[test]
    fn a_permanent_delete_that_fails_brings_the_item_back_and_says_so() {
        let (dir, v) = built_vault_of(&[("A.md", "x")]);
        v.fake_effects().fail_deletes("denied");
        v.delete_permanently(WinId(1), Path::new("A.md")).unwrap();
        assert!(!v.knows(Path::new("A.md")));
        settle(&v);
        assert!(dir.path().join("A.md").exists());
        assert!(v.knows(Path::new("A.md")), "visible again");
        assert!(sent(&v).iter().any(|(_, m)| matches!(m, Sent::Toast(_))));
    }

    #[test]
    fn a_trashed_note_is_gone_from_the_vault_but_not_the_disk() {
        let (dir, v) = built_vault_of(&[
            ("Gift ideas.md", "x"),
            ("Plan.md", "see [[Gift ideas]]"),
            ("Other.md", "y"),
        ]);
        assert!(backlinked(&v, "Gift ideas.md"));
        v.note_viewed(Path::new("Gift ideas.md"));
        v.trash_item(WinId(1), Path::new("Gift ideas.md")).unwrap();
        assert!(dir.path().join("Gift ideas.md").exists(), "not yet");
        assert!(!v.tree().contains(Path::new("Gift ideas.md")));
        assert!(!v.knows(Path::new("Gift ideas.md")));
        assert!(!v.visible(Path::new("Gift ideas.md")));
        assert!(v.0.borrow().state.recent.is_empty());
        assert!(
            v.with_index(|ix| ix.note(Path::new("Gift ideas.md")).is_none())
                .unwrap()
        );
        assert!(trashed(&v).is_empty());
    }

    #[test]
    fn undo_puts_everything_back() {
        let (dir, v) = built_vault_of(&[("Gift ideas.md", "x"), ("Plan.md", "see [[Gift ideas]]")]);
        v.note_viewed(Path::new("Gift ideas.md"));
        v.0.borrow_mut()
            .state
            .auto_titled
            .insert(PathBuf::from("Gift ideas.md"));
        let id = v.trash_item(WinId(1), Path::new("Gift ideas.md")).unwrap();
        assert!(
            !v.0.borrow()
                .state
                .auto_titled
                .contains(Path::new("Gift ideas.md"))
        );
        let back = v.undo_trash(id).unwrap();
        assert_eq!(back, Path::new("Gift ideas.md"));
        assert!(v.tree().contains(Path::new("Gift ideas.md")));
        assert!(v.knows(Path::new("Gift ideas.md")));
        assert!(v.visible(Path::new("Gift ideas.md")));
        assert!(
            v.0.borrow()
                .state
                .recent
                .contains(&PathBuf::from("Gift ideas.md"))
        );
        assert!(
            v.0.borrow()
                .state
                .auto_titled
                .contains(Path::new("Gift ideas.md"))
        );
        assert!(backlinked(&v, "Gift ideas.md"), "the link resolves again");
        assert!(dir.path().join("Gift ideas.md").exists());
        // Nothing is left to commit.
        v.fake_effects().advance(Duration::from_secs(60));
        assert!(trashed(&v).is_empty());
        assert_eq!(v.undo_trash(id), Err(UndoError::Committed));
    }

    #[test]
    fn the_time_running_out_trashes_it() {
        let (dir, v) = built_vault_of(&[("A.md", "x"), ("B.md", "y")]);
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        let fx = v.fake_effects();
        fx.advance(Duration::from_secs(1));
        assert!(trashed(&v).is_empty(), "not before the delay");
        fx.advance(TrashQueue::DELAY);
        settle(&v);
        assert_eq!(trashed(&v), [dir.path().join("A.md")]);
        assert!(!dir.path().join("A.md").exists());
        assert!(dir.path().join("B.md").exists());
        assert!(v.0.borrow().trash.committing.is_empty());
    }

    #[test]
    fn a_second_deletion_commits_the_first() {
        let (dir, v) = built_vault_of(&[("A.md", "x"), ("B.md", "y")]);
        let first = v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        let second = v.trash_item(WinId(1), Path::new("B.md")).unwrap();
        assert_eq!(v.undo_trash(first), Err(UndoError::Committing));
        settle(&v);
        assert_eq!(trashed(&v), [dir.path().join("A.md")]);
        assert_eq!(v.undo_trash(first), Err(UndoError::Committed));
        assert!(!v.knows(Path::new("A.md")), "the first stays gone");
        assert!(!v.knows(Path::new("B.md")));
        v.undo_trash(second).unwrap();
        assert!(v.knows(Path::new("B.md")));
    }

    #[test]
    fn quitting_commits_everything_pending() {
        let (dir, v) = built_vault_of(&[("A.md", "x"), ("F/B.md", "y")]);
        v.trash_item(WinId(1), Path::new("F")).unwrap();
        v.commit_all_now();
        assert_eq!(trashed(&v), [dir.path().join("F")]);
        assert!(!dir.path().join("F").exists());
        assert!(dir.path().join("A.md").exists());
        // Again: nothing more.
        v.commit_all_now();
        assert_eq!(trashed(&v).len(), 1);
    }

    #[test]
    fn a_folder_goes_with_what_is_in_it_and_comes_back_whole() {
        let (_dir, v) = built_vault_of(&[
            ("Recipes/Pie.md", "x"),
            ("Recipes/Soups/Gazpacho.md", "y"),
            ("Plan.md", "[[Pie]]"),
        ]);
        let id = v.trash_item(WinId(1), Path::new("Recipes")).unwrap();
        assert_eq!(note_paths(&v), ["Plan.md"]);
        assert!(
            v.with_index(|ix| ix.note(Path::new("Recipes/Pie.md")).is_none())
                .unwrap()
        );
        v.undo_trash(id).unwrap();
        let mut now = note_paths(&v);
        now.sort();
        assert_eq!(
            now,
            ["Plan.md", "Recipes/Pie.md", "Recipes/Soups/Gazpacho.md"]
        );
        assert!(v.tree().contains(Path::new("Recipes/Soups/Gazpacho.md")));
        assert!(backlinked(&v, "Recipes/Pie.md"));
    }

    #[test]
    fn the_watcher_neither_flickers_a_pending_item_back_nor_minds_its_removal() {
        let (dir, v) = built_vault_of(&[("A.md", "x"), ("B.md", "y")]);
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        // Events for the item and a rescan, with the file still on disk.
        v.apply(vec![present("A.md", false), Change::Removed("B.md".into())]);
        assert!(!v.tree().contains(Path::new("A.md")));
        assert!(!v.knows(Path::new("A.md")));
        v.apply(vec![Change::Rescan]);
        assert!(!v.tree().contains(Path::new("A.md")));
        assert!(!v.knows(Path::new("A.md")));
        // The real trash, and its removal event.
        v.commit_all_now();
        std::fs::remove_file(dir.path().join("A.md")).ok();
        v.apply(vec![Change::Removed("A.md".into())]);
        assert!(!v.tree().contains(Path::new("A.md")));
    }

    #[test]
    fn an_outside_rename_of_a_pending_item_remaps_it() {
        let (dir, v) = built_vault_of(&[("A.md", "x")]);
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        std::fs::rename(dir.path().join("A.md"), dir.path().join("Z.md")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "A.md".into(),
            to: "Z.md".into(),
        }]);
        assert!(
            !v.knows(Path::new("Z.md")),
            "still hidden under its new name"
        );
        assert!(!v.tree().contains(Path::new("Z.md")));
        v.commit_all_now();
        assert_eq!(trashed(&v), [dir.path().join("Z.md")]);
    }

    #[test]
    fn renaming_the_folder_around_a_pending_note_remaps_it() {
        let (dir, v) = built_vault_of(&[("F/A.md", "x"), ("F/B.md", "y")]);
        v.trash_item(WinId(1), Path::new("F/A.md")).unwrap();
        std::fs::rename(dir.path().join("F"), dir.path().join("G")).unwrap();
        v.path_renamed(Path::new("F"), Path::new("G"));
        v.commit_all_now();
        assert_eq!(trashed(&v), [dir.path().join("G/A.md")]);
    }

    #[test]
    fn a_pending_name_is_free_and_taking_it_commits_the_trash() {
        let (dir, v) = built_vault_of(&[("Gift ideas.md", "old"), ("Other.md", "o")]);
        v.trash_item(WinId(1), Path::new("Gift ideas.md")).unwrap();
        // The name checks call it free.
        assert!(
            !v.siblings(Path::new("Other.md"))
                .unwrap()
                .contains(&"Gift ideas".to_string())
        );
        assert!(
            !v.entry_names(Path::new(""))
                .unwrap()
                .contains(&"Gift ideas.md".to_string())
        );
        // Renaming another note to it commits the trash first.
        let to = v.rename_note(Path::new("Other.md"), "Gift ideas").unwrap();
        assert_eq!(to, Path::new("Gift ideas.md"));
        assert_eq!(trashed(&v), [dir.path().join("Gift ideas.md")]);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("Gift ideas.md")).unwrap(),
            "o"
        );
    }

    #[test]
    fn new_notes_and_folders_take_a_pending_name() {
        let (dir, v) = built_vault_of(&[("Untitled.md", ""), ("Plans/x.md", "x")]);
        v.trash_item(WinId(1), Path::new("Untitled.md")).unwrap();
        let rel = v.new_note(Path::new("")).unwrap();
        assert_eq!(
            rel,
            Path::new("Untitled.md"),
            "the free name, after the trash"
        );
        assert_eq!(trashed(&v), [dir.path().join("Untitled.md")]);
        v.trash_item(WinId(1), Path::new("Plans")).unwrap();
        assert_eq!(
            v.create_folder(Path::new(""), "plans").unwrap(),
            Path::new("plans")
        );
        assert_eq!(trashed(&v).len(), 2);
    }

    #[test]
    fn a_move_onto_a_pending_name_commits_it() {
        let (dir, v) = built_vault_of(&[("A.md", "a"), ("F/A.md", "old")]);
        v.trash_item(WinId(1), Path::new("F/A.md")).unwrap();
        v.move_item_now(Path::new("A.md"), Path::new("F/A.md"))
            .unwrap();
        assert_eq!(trashed(&v), [dir.path().join("F/A.md")]);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("F/A.md")).unwrap(),
            "a"
        );
    }

    #[test]
    fn a_trash_that_cannot_be_made_refuses_and_restores_the_item() {
        let (dir, v) = built_vault_of(&[("A.md", "x"), ("B.md", "y")]);
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        v.fake_effects().set_trash_supported(false);
        let e = v.rename_note(Path::new("B.md"), "A").unwrap_err();
        assert!(matches!(e, RenameFailure::Io(_)));
        // Nothing was deleted: A is back in the vault, B untouched.
        assert!(v.knows(Path::new("A.md")));
        assert!(dir.path().join("A.md").exists() && dir.path().join("B.md").exists());
    }

    #[test]
    fn no_trash_asks_before_anything_and_deletes_only_when_told() {
        let (dir, v) = built_vault_of(&[("A.md", "x")]);
        v.fake_effects().set_trash_supported(false);
        assert!(matches!(
            v.trash_item(WinId(1), Path::new("A.md")),
            Err(TrashError::NoTrash)
        ));
        assert!(dir.path().join("A.md").exists(), "refusing deletes nothing");
        assert!(v.knows(Path::new("A.md")));
        v.delete_permanently(WinId(1), Path::new("A.md")).unwrap();
        assert!(!v.knows(Path::new("A.md")), "hidden at once");
        settle(&v);
        assert!(!dir.path().join("A.md").exists());
        assert!(!v.knows(Path::new("A.md")));
        assert!(!v.tree().contains(Path::new("A.md")));
    }

    #[test]
    fn a_folder_is_deleted_recursively_for_good() {
        let (dir, v) = built_vault_of(&[("F/A.md", "x"), ("F/G/B.md", "y"), ("K.md", "k")]);
        v.delete_permanently(WinId(1), Path::new("F")).unwrap();
        settle(&v);
        assert!(!dir.path().join("F").exists());
        assert_eq!(note_paths(&v), ["K.md"]);
    }

    #[test]
    fn a_failed_trash_brings_the_item_back() {
        let (dir, v) = built_vault_of(&[("A.md", "x")]);
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        // The timer's commit failed (as `commit_done` is told by the worker).
        let key = {
            let mut b = v.0.borrow_mut();
            let due = b.trash.queue.drain();
            drop(b);
            v.begin_commit(due)[0].0
        };
        v.commit_done(key, Path::new("A.md"), TrashEnd::Failed("denied".into()));
        assert!(v.knows(Path::new("A.md")), "visible again");
        assert!(dir.path().join("A.md").exists());
        assert!(sent(&v).iter().any(|(_, m)| matches!(m, Sent::Toast(_))));
    }

    #[test]
    fn trash_and_undo_refuse_while_a_move_runs() {
        let (_dir, v) = built_vault_of(&[("A.md", "x"), ("B.md", "y")]);
        let id = v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        v.hold_for_tests(true);
        assert!(matches!(
            v.trash_item(WinId(1), Path::new("B.md")),
            Err(TrashError::Busy)
        ));
        assert_eq!(v.undo_trash(id), Err(UndoError::Busy));
        assert!(
            v.0.borrow().trash.pending(Path::new("A.md")),
            "still pending"
        );
        v.hold_for_tests(false);
        v.undo_trash(id).unwrap();
    }

    #[test]
    fn a_trash_voids_the_undo_of_an_earlier_move_that_touched_it() {
        let (dir, v) = built_vault_of(&[("A.md", "x"), ("L.md", "[[A]]")]);
        let moved = v
            .move_item_now(Path::new("A.md"), Path::new("B.md"))
            .unwrap();
        let undo = moved.undo.unwrap();
        v.trash_item(WinId(1), Path::new("B.md")).unwrap();
        v.commit_all_now();
        // Another note takes the name the move's Undo would rename.
        write(dir.path(), "B.md", "someone else");
        assert!(matches!(v.undo_move_now(&undo), Err(MoveError::Changed)));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("B.md")).unwrap(),
            "someone else"
        );
        assert!(!dir.path().join("A.md").exists());
    }

    #[test]
    fn a_trash_undone_leaves_the_move_undo_able_to_revert_the_note() {
        let (dir, v) = built_vault_of(&[("A.md", "[[Old]]\n"), ("Old.md", "x\n")]);
        let moved = v
            .move_item_now(Path::new("Old.md"), Path::new("New.md"))
            .unwrap();
        let id = v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        v.undo_trash(id).unwrap();
        let o = v.undo_move_now(moved.undo.as_ref().unwrap()).unwrap();
        assert_eq!((o.updated, o.skipped), (1, 0));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("A.md")).unwrap(),
            "[[Old]]\n"
        );
    }

    #[test]
    fn what_is_missing_or_already_pending_is_refused_quietly() {
        let (_dir, v) = built_vault_of(&[("A.md", "x")]);
        assert!(matches!(
            v.trash_item(WinId(1), Path::new("nope.md")),
            Err(TrashError::Missing)
        ));
        assert!(matches!(
            v.trash_item(WinId(1), Path::new("")),
            Err(TrashError::Missing)
        ));
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        assert!(matches!(
            v.trash_item(WinId(1), Path::new("A.md")),
            Err(TrashError::Missing)
        ));
    }

    #[test]
    fn other_windows_are_told_and_the_open_note_is_released() {
        let (_dir, v) = built_vault_of(&[("A.md", "x")]);
        v.claim(WinId(2), Path::new("A.md")).unwrap();
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        assert_eq!(v.owner_of(Path::new("A.md")), None);
        assert!(v.0.borrow().state.windows.iter().all(|w| w.note.is_none()));
    }

    #[test]
    fn recent_and_new_windows_skip_a_pending_note() {
        let (_dir, v) = built_vault_of(&[("A.md", "x"), ("B.md", "y")]);
        v.note_viewed(Path::new("B.md"));
        v.note_viewed(Path::new("A.md"));
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        assert_eq!(v.recent_unopened().as_deref(), Some(Path::new("B.md")));
    }

    #[test]
    fn an_undo_asked_during_a_move_runs_when_the_move_is_over() {
        let (_dir, v) = built_vault_of(&[("A.md", "x"), ("B.md", "y")]);
        let id = v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        v.hold_for_tests(true);
        let got = std::rc::Rc::new(RefCell::new(None));
        let g = got.clone();
        v.request_undo(id, move |r| *g.borrow_mut() = Some(r));
        assert!(got.borrow().is_none(), "not while the move runs");
        assert!(!v.knows(Path::new("A.md")));
        // The move ends; its release replays the watcher batches, then the undo.
        v.release_move();
        assert_eq!(got.borrow().as_ref(), Some(&Ok(PathBuf::from("A.md"))));
        assert!(v.knows(Path::new("A.md")));
        // And nothing commits it afterwards.
        v.fake_effects().advance(Duration::from_secs(60));
        assert!(trashed(&v).is_empty());
    }

    #[test]
    fn an_undo_with_no_move_running_answers_at_once() {
        let (_dir, v) = built_vault_of(&[("A.md", "x")]);
        let id = v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        let got = std::rc::Rc::new(RefCell::new(None));
        let g = got.clone();
        v.request_undo(id, move |r| *g.borrow_mut() = Some(r));
        assert_eq!(got.borrow().as_ref(), Some(&Ok(PathBuf::from("A.md"))));
    }

    #[test]
    fn a_hidden_note_is_not_written_or_saved_back_into_the_index() {
        let (_dir, v) = built_vault_of(&[("A.md", "x"), ("L.md", "see [[A]]")]);
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        // A pane that was still saving (another window's autosave).
        v.note_written(Path::new("A.md"), content_hash(b"later"));
        v.note_saved(Path::new("A.md"), "later [[L]]");
        assert_eq!(v.last_written(Path::new("A.md")), None);
        assert!(
            v.with_index(|ix| ix.note(Path::new("A.md")).is_none())
                .unwrap()
        );
        // Restored, it is indexed again from the disk, not from the stray save.
        let id = v.0.borrow().trash.meta[0].id;
        v.undo_trash(id).unwrap();
        assert!(
            v.with_index(|ix| ix.note(Path::new("A.md")).is_some())
                .unwrap()
        );
    }

    #[test]
    fn a_refused_move_leaves_a_pending_trash_pending() {
        let (dir, v) = built_vault_of(&[("A.md", "a"), ("F/A.md", "old"), ("G/B.md", "b")]);
        v.trash_item(WinId(1), Path::new("F/A.md")).unwrap();
        // The index isn't ready: the move is refused after the name checks.
        v.0.borrow_mut().hub.index.retire();
        let e = v.move_item_now(Path::new("A.md"), Path::new("F/A.md"));
        assert!(e.is_err());
        assert!(trashed(&v).is_empty(), "a refusal commits nothing");
        assert!(dir.path().join("F/A.md").exists());
        // A refusal for the name itself (taken by a visible item) doesn't either.
        let (dir, v) = built_vault_of(&[("A.md", "a"), ("F/A.md", "old"), ("F/B.md", "b")]);
        v.trash_item(WinId(1), Path::new("F/A.md")).unwrap();
        let e = v.move_item_now(Path::new("A.md"), Path::new("F/b.md"));
        assert!(matches!(e, Err(MoveError::Taken)));
        assert!(trashed(&v).is_empty());
        assert!(dir.path().join("F/A.md").exists());
    }

    #[test]
    fn an_item_waiting_for_the_trash_can_not_be_moved_or_renamed() {
        // A Move To… dialog left open while another window trashed the item.
        let (dir, v) = built_vault_of(&[("Draft.md", "d"), ("G/b.md", "")]);
        v.trash_item(WinId(1), Path::new("Draft.md")).unwrap();
        for to in ["G/Draft.md", "Draft 2.md"] {
            let e = v.move_item_now(Path::new("Draft.md"), Path::new(to));
            assert!(matches!(e, Err(MoveError::Invalid)), "{to}: {e:?}");
        }
        assert!(dir.path().join("Draft.md").exists());
        assert!(trashed(&v).is_empty(), "a refusal commits nothing");
        // A folder, and a note inside it.
        let (dir, v) = built_vault_of(&[("F/a.md", "a"), ("G/b.md", "")]);
        v.trash_item(WinId(1), Path::new("F")).unwrap();
        for (from, to) in [("F", "G/F"), ("F/a.md", "G/a.md")] {
            let e = v.move_item_now(Path::new(from), Path::new(to));
            assert!(matches!(e, Err(MoveError::Invalid)), "{from}: {e:?}");
        }
        assert!(dir.path().join("F/a.md").exists());
        assert!(trashed(&v).is_empty());
    }

    #[test]
    fn undo_while_the_trash_is_in_flight_is_not_already_in_the_trash() {
        let (_dir, v) = built_vault_of(&[("A.md", "x")]);
        let id = v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        // The timer took it out of the queue; the worker hasn't finished.
        let due =
            v.0.borrow_mut()
                .trash
                .queue
                .due(Instant::now() + TrashQueue::DELAY * 2);
        let items = v.begin_commit(due);
        assert_eq!(v.undo_trash(id), Err(UndoError::Committing));
        let (key, path) = items[0].clone();
        v.commit_done(key, &path, TrashEnd::Done);
        assert_eq!(v.undo_trash(id), Err(UndoError::Committed));
    }

    #[test]
    fn an_item_that_changed_while_the_question_was_open_is_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "A.md", "x");
        let a = dir.path().join("A.md");
        let asked = ident(&a);
        assert!(asked.is_some());
        assert_eq!(ident(&a), asked);
        // Replaced by another file of the same name. B is written while A
        // still exists, so the two inodes differ (a freed inode can be reused).
        write(dir.path(), "B.md", "z");
        std::fs::rename(dir.path().join("B.md"), &a).unwrap();
        assert_ne!(ident(&a), asked);
        std::fs::remove_file(&a).unwrap();
        assert_eq!(ident(&a), None);
    }
}
