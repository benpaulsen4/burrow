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
//!   paths are ignored (`Inner::is_hidden`), so the tree never flickers it
//!   back; an outside rename of a pending item remaps the queue
//!   (`pending_renamed`); the removal event after the real trash finds
//!   nothing to do.
//! - **Committing** is `gio::File::trash`, run asynchronously for the timer
//!   and blocking for quit and for name conflicts. While it runs the item
//!   sits in `Inner::committing`, still hidden, and the application is held
//!   so it can't exit halfway.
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
use crate::i18n::{gettext, gettext_f};
use burrow_core::trash::Pending;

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
    /// A move is running on its worker.
    Busy,
    /// The trash has already happened (the six seconds ran out).
    Committed,
}

/// How a trash (or delete) ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum TrashEnd {
    Done,
    /// The location has no trash.
    NoTrash,
    /// The user said no to the permanent delete: the item stays.
    #[cfg_attr(test, allow(dead_code))] // only the worker asks
    Cancelled,
    Failed(String),
}

/// What an item took out of `state.json` when it was hidden, to give back on
/// Undo.
#[derive(Debug)]
pub(super) struct Meta {
    id: u64,
    recent: Vec<PathBuf>,
    auto_titled: Vec<PathBuf>,
    expanded: Vec<PathBuf>,
}

impl Meta {
    fn of(id: u64, state: &VaultState, path: &Path) -> Meta {
        let under = |p: &&PathBuf| p.starts_with(path);
        Meta {
            id,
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

/// Whether the file's location has a trash. A query that fails (or doesn't
/// answer) says yes: the trash call itself will say if it can't.
#[cfg(not(test))]
fn can_trash(abs: &Path) -> bool {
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

/// Developer check: `BURROW_TRACE_NO_TRASH=1` makes every location look like
/// one without a trash, for the "Delete Permanently?" flow where no such
/// filesystem can be made.
#[cfg(not(test))]
fn no_trash_forced() -> bool {
    std::env::var_os("BURROW_TRACE_NO_TRASH").is_some()
}

#[cfg(not(test))]
fn classify(r: Result<(), glib::Error>) -> TrashEnd {
    match r {
        Ok(()) => TrashEnd::Done,
        // Already gone (or moved by someone): nothing left to trash.
        Err(e) if e.matches(gio::IOErrorEnum::NotFound) => TrashEnd::Done,
        Err(e) if e.matches(gio::IOErrorEnum::NotSupported) => TrashEnd::NoTrash,
        Err(e) => TrashEnd::Failed(e.message().to_string()),
    }
}

/// `gio::File::trash`, blocking: for quit and for name conflicts, which need
/// the name free now.
#[cfg(not(test))]
fn trash_blocking(abs: &Path) -> TrashEnd {
    if no_trash_forced() {
        return TrashEnd::NoTrash;
    }
    classify(gio::File::for_path(abs).trash(gio::Cancellable::NONE))
}

// The unit tests stand in for the trash: the file leaves the folder, and
// what was trashed is recorded. They must never touch the real trash.
#[cfg(test)]
thread_local! {
    pub(super) static FAKE_TRASH: RefCell<FakeTrash> = RefCell::new(FakeTrash::default());
}

#[cfg(test)]
#[derive(Default)]
pub(super) struct FakeTrash {
    pub no_trash: bool,
    pub trashed: Vec<PathBuf>,
}

#[cfg(test)]
fn can_trash(_: &Path) -> bool {
    !FAKE_TRASH.with(|f| f.borrow().no_trash)
}

#[cfg(test)]
fn trash_blocking(abs: &Path) -> TrashEnd {
    if FAKE_TRASH.with(|f| f.borrow().no_trash) {
        return TrashEnd::NoTrash;
    }
    let gone = if abs.is_dir() {
        std::fs::remove_dir_all(abs)
    } else {
        std::fs::remove_file(abs)
    };
    match gone {
        Ok(()) => {
            FAKE_TRASH.with(|f| f.borrow_mut().trashed.push(abs.to_path_buf()));
            TrashEnd::Done
        }
        Err(e) => TrashEnd::Failed(e.to_string()),
    }
}

/// Delete for good. Only after the user said yes.
fn remove_all(abs: &Path) -> io::Result<()> {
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

/// Keeps the application alive while a trash or a delete runs on a worker.
#[cfg(not(test))]
fn app_hold() -> gio::ApplicationHoldGuard {
    gio::prelude::ApplicationExtManual::hold(&relm4::main_application())
}

#[cfg(not(test))]
async fn trash_async(abs: &Path) -> TrashEnd {
    if no_trash_forced() {
        return TrashEnd::NoTrash;
    }
    let _hold = app_hold();
    classify(
        gio::File::for_path(abs)
            .trash_future(glib::Priority::DEFAULT)
            .await,
    )
}

#[cfg(not(test))]
async fn delete_async(abs: &Path) -> TrashEnd {
    let _hold = app_hold();
    let abs = abs.to_path_buf();
    match gio::spawn_blocking(move || remove_all(&abs)).await {
        Ok(Ok(())) => TrashEnd::Done,
        Ok(Err(e)) => TrashEnd::Failed(e.to_string()),
        Err(_) => TrashEnd::Failed("the delete panicked".into()),
    }
}

/// What a worker commit does when the trash says "not supported".
#[cfg(not(test))]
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
    /// commits now, as a new deletion replaces the toast.
    pub fn trash_item(&self, win: WinId, rel: &Path) -> Result<u64, TrashError> {
        self.check_deletable(rel)?;
        if !can_trash(&self.root().join(rel)) {
            return Err(TrashError::NoTrash);
        }
        let (id, committed) = {
            let mut b = self.0.borrow_mut();
            let (id, committed) = b.trash.push(rel.to_path_buf(), Instant::now());
            let meta = Meta::of(id, &b.state, rel);
            b.trash_meta.push(meta);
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
            b.commit_seq += 1;
            let key = b.commit_seq;
            b.committing.push((key, rel.to_path_buf()));
            vec![(key, rel.to_path_buf())]
        };
        self.hide(Some(win), rel);
        #[cfg(not(test))]
        for (key, rel) in items {
            self.spawn_commit(key, rel, Mode::Delete);
        }
        #[cfg(test)]
        for (key, rel) in items {
            let end = match remove_all(&self.root().join(&rel)) {
                Ok(()) => TrashEnd::Done,
                Err(e) => TrashEnd::Failed(e.to_string()),
            };
            self.commit_done(key, &rel, end);
        }
        Ok(())
    }

    fn check_deletable(&self, rel: &Path) -> Result<(), TrashError> {
        if self.move_running() {
            return Err(TrashError::Busy);
        }
        if rel.as_os_str().is_empty()
            || self.0.borrow().is_hidden(rel)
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
            let pending = b.trash.undo(id).ok_or(UndoError::Committed)?;
            if let Some(i) = b.trash_meta.iter().position(|m| m.id == id) {
                let meta = b.trash_meta.remove(i);
                meta.restore(&mut b.state);
            }
            pending
        };
        self.resync(&pending.path);
        Ok(pending.path)
    }

    /// A move or the watcher's batch must wait: an item is on its way to
    /// the trash, and a rename could run under it.
    pub(super) fn trash_committing(&self) -> bool {
        !self.0.borrow().committing.is_empty()
    }

    /// NOTE-07: something is about to take the name `rel`. A pending trash of
    /// it (or of a folder containing it) commits first, so the name is
    /// really free. Fails, with the item restored, if the trash can't take
    /// it (no trash here: the user hasn't agreed to delete it).
    pub(super) fn commit_conflicting(&self, rel: &Path) -> io::Result<()> {
        let items = {
            let mut b = self.0.borrow_mut();
            let taken = b.trash.take_conflicting(rel);
            drop(b);
            self.begin_commit(taken)
        };
        let mut failed = None;
        for (key, path) in items {
            let end = trash_blocking(&self.root().join(&path));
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
            let all = b.trash.drain();
            drop(b);
            self.begin_commit(all)
        };
        for (key, path) in items {
            let end = trash_blocking(&self.root().join(&path));
            if end != TrashEnd::Done {
                eprintln!(
                    "burrow: couldn't trash {} at quit ({end:?}); it stays where it is",
                    path.display()
                );
            }
            self.0.borrow_mut().committing.retain(|(k, _)| *k != key);
        }
    }

    /// Items just taken out of the queue are on their way: hidden until they
    /// are gone (or restored). Returns them with their keys.
    fn begin_commit(&self, items: Vec<Pending>) -> Vec<(u64, PathBuf)> {
        let mut b = self.0.borrow_mut();
        items
            .into_iter()
            .map(|p| {
                b.trash_meta.retain(|m| m.id != p.id);
                b.commit_seq += 1;
                let key = b.commit_seq;
                b.committing.push((key, p.path.clone()));
                (key, p.path)
            })
            .collect()
    }

    /// Run the commits of items from the queue: on a worker, asynchronously.
    fn start_commits(&self, items: Vec<(u64, PathBuf)>) {
        for (key, rel) in items {
            #[cfg(not(test))]
            self.spawn_commit(key, rel, Mode::Trash);
            #[cfg(test)]
            {
                let end = trash_blocking(&self.root().join(&rel));
                self.commit_done(key, &rel, end);
            }
        }
    }

    #[cfg(not(test))]
    fn spawn_commit(&self, key: u64, rel: PathBuf, mode: Mode) {
        let vault = self.clone();
        glib::spawn_future_local(async move {
            let abs = vault.root().join(&rel);
            let mut end = match mode {
                Mode::Trash => trash_async(&abs).await,
                Mode::Delete => TrashEnd::NoTrash,
            };
            if end == TrashEnd::NoTrash {
                // The location has no trash (and `can_trash` didn't know):
                // ask now, then delete or keep. Not held while it is open.
                let agreed = mode == Mode::Delete || vault.ask_delete_permanently(&rel).await;
                end = if agreed {
                    delete_async(&abs).await
                } else {
                    TrashEnd::Cancelled
                };
            }
            vault.commit_done(key, &rel, end);
        });
    }

    /// "Delete “Name” Permanently?", for a commit whose trash said "not
    /// supported". No window to ask in (the app is closing) means no.
    #[cfg(not(test))]
    async fn ask_delete_permanently(&self, rel: &Path) -> bool {
        let Some(win) = self
            .0
            .borrow()
            .windows
            .values()
            .next()
            .map(|e| e.ctl.widget().clone())
        else {
            return false;
        };
        super::super::dialogs::delete_permanently(&win, &item_label(rel)).await
    }

    /// A commit ended. The item is gone (nothing to do: the watcher's
    /// removal finds nothing), or it stays and comes back into the vault.
    pub(super) fn commit_done(&self, key: u64, rel: &Path, end: TrashEnd) {
        self.0.borrow_mut().committing.retain(|(k, _)| *k != key);
        match end {
            TrashEnd::Done => {}
            TrashEnd::Cancelled | TrashEnd::NoTrash => self.resync(rel),
            TrashEnd::Failed(msg) => {
                eprintln!("burrow: couldn't trash {}: {msg}", rel.display());
                self.resync(rel);
                self.say(gettext_f(
                    "Couldn't move “{name}” to the trash",
                    &[("name", &item_label(rel))],
                ));
            }
        }
    }

    /// The six seconds are up (or a move that held it back is over): commit
    /// what is due.
    #[cfg(not(test))]
    fn commit_due(&self) {
        if self.move_running() {
            // The move's renames could pass under a trash.
            self.arm_timer_after(Duration::from_millis(500));
            return;
        }
        let due = self.0.borrow_mut().trash.due(Instant::now());
        let items = self.begin_commit(due);
        self.start_commits(items);
    }

    #[cfg(not(test))]
    fn arm_timer(&self) {
        self.arm_timer_after(TrashQueue::DELAY + Duration::from_millis(50));
    }

    #[cfg(not(test))]
    fn arm_timer_after(&self, after: Duration) {
        let weak = self.downgrade();
        glib::timeout_add_local_once(after, move || {
            if let Some(v) = weak.upgrade() {
                v.commit_due();
            }
        });
    }

    /// The unit tests have no main loop: they call `commit_due_at`.
    #[cfg(test)]
    fn arm_timer(&self) {}

    /// Tests: commit what is due at `now`.
    #[cfg(test)]
    pub(super) fn commit_due_at(&self, now: Instant) {
        let due = self.0.borrow_mut().trash.due(now);
        let items = self.begin_commit(due);
        self.start_commits(items);
    }

    /// Hide `rel`: nobody has it open, the other windows are told, and the
    /// scan finds it gone.
    fn hide(&self, win: Option<WinId>, rel: &Path) {
        self.0.borrow_mut().claims.removed_under(rel);
        let others: Vec<WinId> = self
            .0
            .borrow()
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
        let mut b = self.0.borrow_mut();
        b.trash.remap(from, to);
        for m in &mut b.trash_meta {
            m.remap(from, to);
        }
    }

    /// Say something in a window (any): a failure with nobody to ask.
    fn say(&self, text: String) {
        #[cfg(test)]
        self.0
            .borrow_mut()
            .sent
            .push((WinId(0), format!("{:?}", WinMsg::Toast(text.clone()))));
        let first = self.0.borrow().windows.keys().next().copied();
        if let Some(id) = first {
            self.send(id, WinMsg::Toast(text));
        }
    }
}

impl Inner {
    /// Log the removal of `rel` as a rename to a name that can't exist, so a
    /// move's Undo token that touches it is void (`renamed_since`).
    fn log_removed(&mut self, rel: &Path) {
        self.rename_gen += 1;
        let gen_ = self.rename_gen;
        self.renames
            .push_back((gen_, rel.to_path_buf(), PathBuf::from(".burrow-trashed")));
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
    use super::super::tests_support::*;
    use super::*;

    fn reset() {
        FAKE_TRASH.with(|f| *f.borrow_mut() = FakeTrash::default());
    }

    fn trashed() -> Vec<PathBuf> {
        FAKE_TRASH.with(|f| f.borrow().trashed.clone())
    }

    fn vault_of(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
        reset();
        let dir = tempfile::tempdir().unwrap();
        for (p, t) in files {
            write(dir.path(), p, t);
        }
        let v = vault_in(dir.path());
        finish_build(&v);
        (dir, v)
    }

    #[test]
    fn a_trashed_note_is_gone_from_the_vault_but_not_the_disk() {
        let (dir, v) = vault_of(&[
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
        assert!(trashed().is_empty());
    }

    #[test]
    fn undo_puts_everything_back() {
        let (dir, v) = vault_of(&[("Gift ideas.md", "x"), ("Plan.md", "see [[Gift ideas]]")]);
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
        v.commit_due_at(Instant::now() + Duration::from_secs(60));
        assert!(trashed().is_empty());
        assert_eq!(v.undo_trash(id), Err(UndoError::Committed));
    }

    #[test]
    fn the_time_running_out_trashes_it() {
        let (dir, v) = vault_of(&[("A.md", "x"), ("B.md", "y")]);
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        v.commit_due_at(Instant::now() + Duration::from_secs(1));
        assert!(trashed().is_empty(), "not before the delay");
        v.commit_due_at(Instant::now() + TrashQueue::DELAY + Duration::from_secs(1));
        assert_eq!(trashed(), [dir.path().join("A.md")]);
        assert!(!dir.path().join("A.md").exists());
        assert!(dir.path().join("B.md").exists());
        assert!(v.0.borrow().committing.is_empty());
    }

    #[test]
    fn a_second_deletion_commits_the_first() {
        let (dir, v) = vault_of(&[("A.md", "x"), ("B.md", "y")]);
        let first = v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        let second = v.trash_item(WinId(1), Path::new("B.md")).unwrap();
        assert_eq!(trashed(), [dir.path().join("A.md")]);
        assert_eq!(v.undo_trash(first), Err(UndoError::Committed));
        assert!(!v.knows(Path::new("A.md")), "the first stays gone");
        assert!(!v.knows(Path::new("B.md")));
        v.undo_trash(second).unwrap();
        assert!(v.knows(Path::new("B.md")));
    }

    #[test]
    fn quitting_commits_everything_pending() {
        let (dir, v) = vault_of(&[("A.md", "x"), ("F/B.md", "y")]);
        v.trash_item(WinId(1), Path::new("F")).unwrap();
        v.commit_all_now();
        assert_eq!(trashed(), [dir.path().join("F")]);
        assert!(!dir.path().join("F").exists());
        assert!(dir.path().join("A.md").exists());
        // Again: nothing more.
        v.commit_all_now();
        assert_eq!(trashed().len(), 1);
    }

    #[test]
    fn a_folder_goes_with_what_is_in_it_and_comes_back_whole() {
        let (_dir, v) = vault_of(&[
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
        let (dir, v) = vault_of(&[("A.md", "x"), ("B.md", "y")]);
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
        let (dir, v) = vault_of(&[("A.md", "x")]);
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
        assert_eq!(trashed(), [dir.path().join("Z.md")]);
    }

    #[test]
    fn renaming_the_folder_around_a_pending_note_remaps_it() {
        let (dir, v) = vault_of(&[("F/A.md", "x"), ("F/B.md", "y")]);
        v.trash_item(WinId(1), Path::new("F/A.md")).unwrap();
        std::fs::rename(dir.path().join("F"), dir.path().join("G")).unwrap();
        v.path_renamed(Path::new("F"), Path::new("G"));
        v.commit_all_now();
        assert_eq!(trashed(), [dir.path().join("G/A.md")]);
    }

    #[test]
    fn a_pending_name_is_free_and_taking_it_commits_the_trash() {
        let (dir, v) = vault_of(&[("Gift ideas.md", "old"), ("Other.md", "o")]);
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
        assert_eq!(trashed(), [dir.path().join("Gift ideas.md")]);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("Gift ideas.md")).unwrap(),
            "o"
        );
    }

    #[test]
    fn new_notes_and_folders_take_a_pending_name() {
        let (dir, v) = vault_of(&[("Untitled.md", ""), ("Plans/x.md", "x")]);
        v.trash_item(WinId(1), Path::new("Untitled.md")).unwrap();
        let rel = v.new_note(Path::new("")).unwrap();
        assert_eq!(
            rel,
            Path::new("Untitled.md"),
            "the free name, after the trash"
        );
        assert_eq!(trashed(), [dir.path().join("Untitled.md")]);
        v.trash_item(WinId(1), Path::new("Plans")).unwrap();
        assert_eq!(
            v.create_folder(Path::new(""), "plans").unwrap(),
            Path::new("plans")
        );
        assert_eq!(trashed().len(), 2);
    }

    #[test]
    fn a_move_onto_a_pending_name_commits_it() {
        let (dir, v) = vault_of(&[("A.md", "a"), ("F/A.md", "old")]);
        v.trash_item(WinId(1), Path::new("F/A.md")).unwrap();
        v.move_item_now(Path::new("A.md"), Path::new("F/A.md"))
            .unwrap();
        assert_eq!(trashed(), [dir.path().join("F/A.md")]);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("F/A.md")).unwrap(),
            "a"
        );
    }

    #[test]
    fn a_trash_that_cannot_be_made_refuses_and_restores_the_item() {
        let (dir, v) = vault_of(&[("A.md", "x"), ("B.md", "y")]);
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        FAKE_TRASH.with(|f| f.borrow_mut().no_trash = true);
        let e = v.rename_note(Path::new("B.md"), "A").unwrap_err();
        assert!(matches!(e, RenameFailure::Io(_)));
        // Nothing was deleted: A is back in the vault, B untouched.
        assert!(v.knows(Path::new("A.md")));
        assert!(dir.path().join("A.md").exists() && dir.path().join("B.md").exists());
    }

    #[test]
    fn no_trash_asks_before_anything_and_deletes_only_when_told() {
        let (dir, v) = vault_of(&[("A.md", "x")]);
        FAKE_TRASH.with(|f| f.borrow_mut().no_trash = true);
        assert!(matches!(
            v.trash_item(WinId(1), Path::new("A.md")),
            Err(TrashError::NoTrash)
        ));
        assert!(dir.path().join("A.md").exists(), "refusing deletes nothing");
        assert!(v.knows(Path::new("A.md")));
        v.delete_permanently(WinId(1), Path::new("A.md")).unwrap();
        assert!(!dir.path().join("A.md").exists());
        assert!(!v.knows(Path::new("A.md")));
        assert!(!v.tree().contains(Path::new("A.md")));
    }

    #[test]
    fn a_folder_is_deleted_recursively_for_good() {
        let (dir, v) = vault_of(&[("F/A.md", "x"), ("F/G/B.md", "y"), ("K.md", "k")]);
        v.delete_permanently(WinId(1), Path::new("F")).unwrap();
        assert!(!dir.path().join("F").exists());
        assert_eq!(note_paths(&v), ["K.md"]);
    }

    #[test]
    fn a_failed_trash_brings_the_item_back() {
        let (dir, v) = vault_of(&[("A.md", "x")]);
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        // The timer's commit failed (as `commit_done` is told by the worker).
        let key = {
            let mut b = v.0.borrow_mut();
            let due = b.trash.drain();
            drop(b);
            v.begin_commit(due)[0].0
        };
        v.commit_done(key, Path::new("A.md"), TrashEnd::Failed("denied".into()));
        assert!(v.knows(Path::new("A.md")), "visible again");
        assert!(dir.path().join("A.md").exists());
        assert!(sent(&v).iter().any(|(_, m)| m.contains("Toast")));
    }

    #[test]
    fn trash_and_undo_refuse_while_a_move_runs() {
        let (_dir, v) = vault_of(&[("A.md", "x"), ("B.md", "y")]);
        let id = v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        v.hold_for_tests(true);
        assert!(matches!(
            v.trash_item(WinId(1), Path::new("B.md")),
            Err(TrashError::Busy)
        ));
        assert_eq!(v.undo_trash(id), Err(UndoError::Busy));
        assert!(v.0.borrow().trash.hides(Path::new("A.md")), "still pending");
        v.hold_for_tests(false);
        v.undo_trash(id).unwrap();
    }

    #[test]
    fn a_trash_voids_the_undo_of_an_earlier_move_that_touched_it() {
        let (dir, v) = vault_of(&[("A.md", "x"), ("L.md", "[[A]]")]);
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
    fn what_is_missing_or_already_pending_is_refused_quietly() {
        let (_dir, v) = vault_of(&[("A.md", "x")]);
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
        let (_dir, v) = vault_of(&[("A.md", "x")]);
        v.claim(WinId(2), Path::new("A.md")).unwrap();
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        assert_eq!(v.owner_of(Path::new("A.md")), None);
        assert!(v.0.borrow().state.windows.iter().all(|w| w.note.is_none()));
    }

    #[test]
    fn recent_and_new_windows_skip_a_pending_note() {
        let (_dir, v) = vault_of(&[("A.md", "x"), ("B.md", "y")]);
        v.note_viewed(Path::new("B.md"));
        v.note_viewed(Path::new("A.md"));
        v.trash_item(WinId(1), Path::new("A.md")).unwrap();
        assert_eq!(v.recent_unopened().as_deref(), Some(Path::new("B.md")));
    }
}
