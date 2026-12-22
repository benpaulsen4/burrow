//! Fixtures shared by the vault service's tests.

use super::effects::{self, LocalBoxFuture};
use super::index_hub::IndexMsg;
use super::moving::MoveUndo;
use super::trashing::TrashEnd;
use super::*;
use crate::app::search_service::{Found, Job, Reply, SearchService};
use crate::app::vault_index::{self as vix, Status};
use crate::app::window::{HistoryMsg, MoveMsg, SideMsg, TrashMsg};
use burrow_core::index::Index;
use std::any::Any;
use std::cell::Cell;
use std::time::Instant;

/// The one place a test vault is opened. It gets a `FakeEffects`
/// (`Vault::fake_effects`), so no test touches the real trash or waits for
/// real time.
pub(crate) fn vault_in(dir: &Path) -> Vault {
    Vault::open(
        dir.to_path_buf(),
        crate::settings::in_memory(),
        Rc::new(FakeEffects::new()),
    )
    .unwrap()
}

/// The tests' stand-in for `GioEffects`. Time stands still until
/// `advance` moves it. Futures run on a main context of the vault's own,
/// when `run_until` or `settle` iterates it (each test runs on its own
/// thread, so they can't share the default one). The trash takes the file
/// out of the folder and records it; it never touches the real trash.
pub(crate) struct FakeEffects {
    start: Instant,
    elapsed: Cell<Duration>,
    /// Timers not yet run: when they are due, in the order they were set.
    timers: RefCell<Vec<Timer>>,
    ctx: glib::MainContext,
    /// What `access::can-trash` says.
    trash_query: Cell<bool>,
    /// Whether the trash call works (else it says "not supported").
    trash_supported: Cell<bool>,
    /// A permanent delete fails with this message.
    delete_fails: RefCell<Option<String>>,
    /// The user's answer to "Delete “Name” Permanently?".
    answer: Cell<bool>,
    asked: RefCell<Vec<String>>,
    trashed: RefCell<Vec<PathBuf>>,
    /// Every message the vault sent, as `Sent`, and every `Found`.
    sent: RefCell<Vec<(WinId, Sent)>>,
    found: RefCell<Vec<(WinId, Found)>>,
    /// What an open note's pane would say it last read or wrote.
    pane_bases: RefCell<HashMap<PathBuf, ContentHash>>,
}

/// A timer: when it is due, and what it runs.
type Timer = (Instant, Box<dyn FnOnce()>);

impl FakeEffects {
    pub(crate) fn new() -> FakeEffects {
        FakeEffects {
            start: Instant::now(),
            elapsed: Cell::new(Duration::ZERO),
            timers: RefCell::new(Vec::new()),
            ctx: glib::MainContext::new(),
            trash_query: Cell::new(true),
            trash_supported: Cell::new(true),
            delete_fails: RefCell::new(None),
            answer: Cell::new(false),
            asked: RefCell::new(Vec::new()),
            trashed: RefCell::new(Vec::new()),
            sent: RefCell::new(Vec::new()),
            found: RefCell::new(Vec::new()),
            pane_bases: RefCell::new(HashMap::new()),
        }
    }

    /// Stand in for the pane open on `note`: it last read or wrote `hash`.
    pub(crate) fn set_pane_base(&self, note: &str, hash: ContentHash) {
        self.pane_bases.borrow_mut().insert(note.into(), hash);
    }

    /// A location with a trash (the default) or without one: the query
    /// says so, and the trash call says "not supported".
    pub(crate) fn set_trash_supported(&self, yes: bool) {
        self.trash_query.set(yes);
        self.trash_supported.set(yes);
    }

    /// What `access::can-trash` says, whatever the trash call does.
    pub(crate) fn set_trash_query(&self, yes: bool) {
        self.trash_query.set(yes);
    }

    /// Permanent deletes fail with `msg` from now on.
    pub(crate) fn fail_deletes(&self, msg: &str) {
        *self.delete_fails.borrow_mut() = Some(msg.to_string());
    }

    /// The user's answer to "Delete “Name” Permanently?" (no, by default).
    pub(crate) fn answer_delete_permanently(&self, yes: bool) {
        self.answer.set(yes);
    }

    /// The names "Delete “Name” Permanently?" was asked about, in order.
    pub(crate) fn asked_delete_permanently(&self) -> Vec<String> {
        self.asked.borrow().clone()
    }

    /// What went to the trash, in order.
    pub(crate) fn trashed(&self) -> Vec<PathBuf> {
        self.trashed.borrow().clone()
    }

    /// How many timers are set and haven't run.
    pub(crate) fn timers_pending(&self) -> usize {
        self.timers.borrow().len()
    }

    /// Move the clock on by `by`, and run the timers that are then due, in
    /// order (a timer that sets another runs it too if it is due by then).
    pub(crate) fn advance(&self, by: Duration) {
        self.elapsed.set(self.elapsed.get() + by);
        let now = self.now();
        loop {
            let next = {
                let mut timers = self.timers.borrow_mut();
                let first = timers
                    .iter()
                    .enumerate()
                    .filter(|(_, (at, _))| *at <= now)
                    .min_by_key(|(_, (at, _))| *at)
                    .map(|(i, _)| i);
                first.map(|i| timers.remove(i).1)
            };
            match next {
                Some(f) => f(),
                None => return,
            }
        }
    }
}

impl FakeEffects {
    /// The file leaves the folder, and what was trashed is recorded.
    fn fake_trash(&self, abs: &Path) -> TrashEnd {
        if !self.trash_supported.get() {
            return TrashEnd::NoTrash;
        }
        let gone = if abs.is_dir() {
            std::fs::remove_dir_all(abs)
        } else {
            std::fs::remove_file(abs)
        };
        match gone {
            Ok(()) => {
                self.trashed.borrow_mut().push(abs.to_path_buf());
                TrashEnd::Done
            }
            Err(e) => TrashEnd::Failed(e.to_string()),
        }
    }
}

/// The `WinMsg`s the tests inspect, with the rest as `Other` (`WinMsg`
/// isn't `Clone`). `Sent::of` names every `WinMsg` variant and every variant
/// of the enums it groups (`Move`, `Trash`, `Side`, `History`), so a new or
/// renamed one fails to compile here instead of going unnoticed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Sent {
    ChangedOnDisk(PathBuf),
    DeletedOnDisk(PathBuf),
    Toast(String),
    Other,
}

impl Sent {
    fn of(msg: &WinMsg) -> Sent {
        match msg {
            WinMsg::ChangedOnDisk(p) => Sent::ChangedOnDisk(p.clone()),
            WinMsg::DeletedOnDisk(p) => Sent::DeletedOnDisk(p.clone()),
            WinMsg::Toast(t) => Sent::Toast(t.clone()),
            WinMsg::Open { .. }
            | WinMsg::OpenAt { .. }
            | WinMsg::Follow { .. }
            | WinMsg::GoToHeading { .. }
            | WinMsg::OpenBacklink { .. }
            | WinMsg::GoTo { .. }
            | WinMsg::ShowBacklinks
            | WinMsg::OpenInNewWindow { .. }
            | WinMsg::NewNote
            | WinMsg::QuickSwitcher
            | WinMsg::QuickChoice { .. }
            | WinMsg::QuickClosed
            | WinMsg::Move(
                MoveMsg::Title(..)
                | MoveMsg::TitleMoved { .. }
                | MoveMsg::RenameRow(_)
                | MoveMsg::RenameItem(_)
                | MoveMsg::RenameFolder(_)
                | MoveMsg::NewFolder(_)
                | MoveMsg::MoveTo(_)
                | MoveMsg::MoveToClosed
                | MoveMsg::Into { .. }
                | MoveMsg::Done { .. }
                | MoveMsg::Slow
                | MoveMsg::Held
                | MoveMsg::PathRenamed { .. }
                | MoveMsg::PathsRenamed(_),
            )
            | WinMsg::DiskRetry { .. }
            | WinMsg::Notice { .. }
            | WinMsg::Sidebar { .. }
            | WinMsg::History(HistoryMsg::Back | HistoryMsg::Forward | HistoryMsg::Removed(_))
            | WinMsg::ToggleSidebar
            | WinMsg::SetRaw { .. }
            | WinMsg::PropertyTypesChanged
            | WinMsg::RenameNote
            | WinMsg::Trash(
                TrashMsg::Request(_)
                | TrashMsg::Counted(..)
                | TrashMsg::Confirmed(..)
                | TrashMsg::DeleteConfirmed(..)
                | TrashMsg::Trashed(_)
                | TrashMsg::Undone { .. },
            )
            | WinMsg::NewNoteIn { .. }
            | WinMsg::ShowInFiles { .. }
            | WinMsg::CopyLink { .. }
            | WinMsg::Autosave
            | WinMsg::Edited
            | WinMsg::RetrySave
            | WinMsg::Close
            | WinMsg::TreeChanged
            | WinMsg::IndexReady
            | WinMsg::CatalogChanged
            | WinMsg::IndexChanged { .. }
            | WinMsg::Side(
                SideMsg::Found(_)
                | SideMsg::Search
                | SideMsg::SearchToggled(_)
                | SideMsg::SearchEvent(_)
                | SideMsg::SearchFor(_)
                | SideMsg::OpenResult(_)
                | SideMsg::Reveal { .. }
                | SideMsg::ForgetReveal { .. }
                | SideMsg::ShowTag(_)
                | SideMsg::TagEvent(_),
            )
            | WinMsg::Find
            | WinMsg::FindFor { .. }
            | WinMsg::FindStep { .. }
            | WinMsg::Insert
            | WinMsg::Layout
            | WinMsg::FocusFallback => Sent::Other,
        }
    }
}

impl Effects for FakeEffects {
    fn can_trash(&self, _: &Path) -> bool {
        self.trash_query.get()
    }

    fn trash_blocking(&self, abs: &Path) -> TrashEnd {
        self.fake_trash(abs)
    }

    fn trash(&self, abs: PathBuf) -> LocalBoxFuture<TrashEnd> {
        Box::pin(std::future::ready(self.fake_trash(&abs)))
    }

    fn delete(&self, abs: PathBuf) -> LocalBoxFuture<TrashEnd> {
        let end = match self.delete_fails.borrow().clone() {
            Some(msg) => TrashEnd::Failed(msg),
            None => match effects::remove_all(&abs) {
                Ok(()) => TrashEnd::Done,
                Err(e) => TrashEnd::Failed(e.to_string()),
            },
        };
        Box::pin(std::future::ready(end))
    }

    fn ask_delete_permanently(
        &self,
        _: Option<adw::ApplicationWindow>,
        name: String,
    ) -> LocalBoxFuture<bool> {
        self.asked.borrow_mut().push(name);
        Box::pin(std::future::ready(self.answer.get()))
    }

    fn spawn(&self, f: LocalBoxFuture<()>) {
        self.ctx.spawn_local(f);
    }

    /// No thread: the job runs now, and its result waits in its channel
    /// for the main context.
    fn spawn_move_worker(&self, job: Box<dyn FnOnce() + Send>) -> io::Result<()> {
        job();
        Ok(())
    }

    /// The tests have no application to hold.
    fn hold_app(&self) -> Option<gio::ApplicationHoldGuard> {
        None
    }

    fn sending(&self, win: WinId, msg: &WinMsg) {
        self.sent.borrow_mut().push((win, Sent::of(msg)));
        if let WinMsg::Side(SideMsg::Found(f)) = msg {
            self.found.borrow_mut().push((win, f.clone()));
        }
    }

    fn pane_base(&self, note: &Path) -> Option<ContentHash> {
        self.pane_bases.borrow().get(note).copied()
    }

    fn after(&self, delay: Duration, f: Box<dyn FnOnce()>) {
        self.timers.borrow_mut().push((self.now() + delay, f));
    }

    fn now(&self) -> Instant {
        self.start + self.elapsed.get()
    }
}

/// Run the vault's futures until `done` holds. Panics if nothing is left to
/// run first: the fakes' futures never wait, so it would never hold.
pub(crate) fn run_until(v: &Vault, mut done: impl FnMut() -> bool) {
    let ctx = v.fake_effects().ctx.clone();
    while !done() {
        assert!(
            ctx.iteration(false),
            "nothing is left to run, and the condition doesn't hold"
        );
    }
}

/// Run the vault's futures until none is left to run.
pub(crate) fn settle(v: &Vault) {
    let ctx = v.fake_effects().ctx.clone();
    while ctx.iteration(false) {}
}

impl Vault {
    /// The `FakeEffects` the vault was opened with (`vault_in`).
    pub(crate) fn fake_effects(&self) -> Rc<FakeEffects> {
        let fx: Rc<dyn Any> = self.fx();
        fx.downcast()
            .unwrap_or_else(|_| panic!("a test vault is opened with FakeEffects"))
    }

    /// `move_item`, run to its end: the worker, then `finish` on the main
    /// context.
    pub(crate) fn move_item_now(&self, from: &Path, to: &Path) -> Result<MoveOutcome, MoveError> {
        let got = Rc::new(RefCell::new(None));
        let g = got.clone();
        self.move_item(from, to, move |r| *g.borrow_mut() = Some(r))?;
        run_until(self, || got.borrow().is_some());
        got.take().expect("the move ended")
    }

    /// `undo_move`, run to its end like `move_item_now`.
    pub(crate) fn undo_move_now(&self, undo: &MoveUndo) -> Result<MoveOutcome, MoveError> {
        let got = Rc::new(RefCell::new(None));
        let g = got.clone();
        self.undo_move(undo, move |r| *g.borrow_mut() = Some(r))?;
        run_until(self, || got.borrow().is_some());
        got.take().expect("the undo ended")
    }

    /// Whether the index is built (VLT-07). The app asks `index_status`,
    /// which also tells a failed build apart.
    pub(crate) fn index_ready(&self) -> bool {
        self.index_status() == Status::Ready
    }

    /// Pretend a move is (or isn't) running.
    pub(crate) fn hold_for_tests(&self, on: bool) {
        self.0
            .borrow_mut()
            .moves
            .set_hold(on.then(|| moving::MoveHold {
                from: PathBuf::new(),
                to: PathBuf::new(),
                open: BTreeSet::new(),
                _app: None,
            }));
    }
}

/// Write `text` to `rel` under `root`, making the folders it needs.
pub(crate) fn write(root: &Path, rel: &str, text: &str) -> PathBuf {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

/// A vault of `files` (relative path, text), opened and not yet indexed.
pub(crate) fn vault_of(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    for (rel, text) in files {
        write(dir.path(), rel, text);
    }
    let v = vault_in(dir.path());
    (dir, v)
}

/// `vault_of`, with the index build finished.
pub(crate) fn built_vault_of(files: &[(&str, &str)]) -> (tempfile::TempDir, Vault) {
    let (dir, v) = vault_of(files);
    finish_build(&v);
    (dir, v)
}

/// Stand in for the worker: the index of what is on disk now, delivered
/// as the build in flight.
pub(crate) fn finish_build(v: &Vault) {
    let files: Vec<PathBuf> = vault::scan(&v.root())
        .unwrap()
        .into_iter()
        .filter(|e| e.kind != EntryKind::Folder)
        .map(|e| e.path)
        .collect();
    finish_build_of(v, &files);
}

/// `finish_build` for a file list taken earlier than the disk is now.
pub(crate) fn finish_build_of(v: &Vault, files: &[PathBuf]) {
    let build = v.0.borrow().hub.index.current();
    let ix = Index::build(&v.root(), files);
    let auto = v.0.borrow().state.auto_titled.clone();
    let fixes = vix::fixed_by_links(&ix, &auto);
    v.index_msg(IndexMsg::Built {
        build,
        result: Some(Box::new((ix, fixes, Duration::ZERO))),
    });
}

pub(crate) fn links_of(v: &Vault, rel: &str) -> Vec<String> {
    v.with_index(|ix| {
        ix.note(Path::new(rel))
            .map(|n| n.links.iter().map(|l| l.target.clone()).collect())
            .unwrap_or_default()
    })
    .unwrap()
}

/// The messages sent since the last call.
pub(crate) fn sent(v: &Vault) -> Vec<(WinId, Sent)> {
    std::mem::take(&mut *v.fake_effects().sent.borrow_mut())
}

pub(crate) fn present(path: &str, is_dir: bool) -> Change {
    Change::Present {
        path: path.into(),
        is_dir,
    }
}

pub(crate) fn note_paths(v: &Vault) -> Vec<String> {
    v.notes()
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

pub(crate) fn backlinked(v: &Vault, rel: &str) -> bool {
    v.with_index(|ix| ix.has_backlinks(Path::new(rel))).unwrap()
}

/// Stands in for the search worker's thread: the jobs wait in `jobs`
/// until `pump` runs them through a real `Worker`.
pub(crate) struct Searcher {
    jobs: std::sync::mpsc::Receiver<Job>,
    worker: crate::app::search_service::Worker,
}

impl Searcher {
    /// Run everything queued as one batch; the replies are not given
    /// to the vault yet.
    pub(crate) fn run(&mut self) -> Vec<Reply> {
        let batch: Vec<Job> = self.jobs.try_iter().collect();
        if batch.is_empty() {
            return Vec::new();
        }
        self.worker.run(batch)
    }

    /// Run everything queued and hand the replies to the vault, until
    /// nothing more is queued (a fill's replies can queue reads).
    pub(crate) fn pump(&mut self, v: &Vault) {
        loop {
            let replies = self.run();
            if replies.is_empty() && self.jobs.try_iter().next().is_none() {
                return;
            }
            for r in replies {
                v.search_reply(r);
            }
        }
    }
}

/// `start_indexing`'s search half, with no thread: the fill is queued.
pub(crate) fn start_search(v: &Vault) -> Searcher {
    let (s, jobs) = SearchService::detached();
    v.0.borrow_mut().hub.search = Some(s);
    v.begin_fill();
    Searcher {
        jobs,
        worker: Default::default(),
    }
}

/// The `Found` messages sent since the last call: `(window, what)`,
/// where what is `"indexing <gen>"`, `"search <gen>: <paths>"` or
/// `"tagged <gen>: <path:title:lines>"`.
pub(crate) fn found(v: &Vault) -> Vec<(u32, String)> {
    let found = std::mem::take(&mut *v.fake_effects().found.borrow_mut());
    found
        .into_iter()
        .map(|(w, f)| {
            let what = match f {
                Found::Indexing { generation } => format!("indexing {generation}"),
                Found::Unavailable { generation } => format!("unavailable {generation}"),
                Found::Search {
                    generation,
                    results,
                    ..
                } => {
                    let paths: Vec<String> = results
                        .notes
                        .iter()
                        .map(|n| n.path.to_string_lossy().into_owned())
                        .collect();
                    format!("search {generation}: {}", paths.join(" "))
                }
                Found::Tagged {
                    generation, notes, ..
                } => {
                    let notes: Vec<String> = notes
                        .iter()
                        .map(|(p, t, lines)| {
                            let lines: Vec<String> =
                                lines.iter().map(|l| l.line.to_string()).collect();
                            format!("{}:{t}:{}", p.display(), lines.join(","))
                        })
                        .collect();
                    format!("tagged {generation}: {}", notes.join(" "))
                }
            };
            (w.0, what)
        })
        .collect()
}
