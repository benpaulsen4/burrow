//! The vault service (VLT-02, VLT-04, WIN-01): one per open vault, main
//! thread only, shared by every note window through a cloned handle.
//!
//! It owns the window registry (a `Controller` per `WinId`), which note each
//! window has (WIN-01), and `.burrow/state.json` (recent notes, windows).
//!
//! Borrow discipline (spike findings §1): a method never holds its borrow
//! across a call that can run window code. `launch` runs a component's
//! `init` at once and `present`/`destroy` can emit signals synchronously, so
//! those calls come after the borrow is dropped. Messages to windows are
//! queued, so sending is always safe, and always `.send(..).ok()`: `emit`
//! panics once the window has shut down.

use super::dialogs::{UnsavedChoice, unsaved_changes};
use super::search_service::{Found, Job, Reply, SearchService};
use super::sidebar::{Sidebar, TreeStore};
use super::vault_index::{self as vix, IndexOp, IndexState, MAIN_THREAD_READS, Status};
use super::window::pane::{Pane, PaneSlot};
use super::window::{NoteWindow, WinInit, WinMsg};
use burrow_core::fs::{ContentHash, content_hash};
use burrow_core::index::Index;
use burrow_core::title::{self, RenameError, TitleError};
use burrow_core::trash::TrashQueue;
use burrow_core::vault::state::{self, VaultSettings, VaultState, WindowState};
use burrow_core::vault::watch::{Change, VaultWatcher};
use burrow_core::vault::{self, Entry, EntryKind};
use relm4::adw;
use relm4::gtk::{gio, glib, prelude::*};
use relm4::prelude::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

mod moving;
mod properties;
mod trashing;
pub use moving::{
    MoveError, MoveOutcome, failure_text, missed_text, move_busy, skipped_text, undo_failure_text,
    updated_text,
};
pub use trashing::{TrashError, UndoError, file_ident};

/// The smallest window Burrow restores (WIN-04's minimum size). A stored
/// size below it (an edited file, a bug) would give an unusable window.
pub const MIN_WINDOW: i32 = 360;

/// How long a burst of catalog changes is gathered before the windows are
/// told to restyle their links (LINK-05).
#[cfg_attr(test, allow(dead_code))] // the tests have no main loop
const RESTYLE_DEBOUNCE: Duration = Duration::from_millis(150);

/// What the index's worker threads send back to the main loop.
enum IndexMsg {
    /// The build finished: the index, the auto-titled notes that are already
    /// linked to (NOTE-03), and the build's own time. `None` is a panic.
    Built {
        build: u64,
        result: Option<Box<(Index, Vec<PathBuf>, Duration)>>,
    },
    /// Notes re-read for an outside change too big for the main thread.
    /// `stamp` is `Clock::stamp` when the batch was sent: what changed since
    /// is newer than what the worker read.
    Texts {
        build: u64,
        stamp: u64,
        ops: Vec<IndexOp>,
    },
}

/// `BURROW_TRACE_INDEX=1` prints the index's build time (PERF-05).
pub fn trace_index() -> bool {
    std::env::var_os("BURROW_TRACE_INDEX").is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WinId(pub u32);

/// Which window has which note (WIN-01): a note is open in one window only.
#[derive(Default)]
struct Claims(HashMap<WinId, PathBuf>);

impl Claims {
    fn owner(&self, note: &Path) -> Option<WinId> {
        self.0
            .iter()
            .find(|(_, n)| n.as_path() == note)
            .map(|(w, _)| *w)
    }

    fn claim(&mut self, win: WinId, note: &Path) -> Result<(), WinId> {
        match self.owner(note) {
            Some(other) if other != win => Err(other),
            _ => {
                self.0.insert(win, note.to_path_buf());
                Ok(())
            }
        }
    }

    fn release(&mut self, win: WinId) {
        self.0.remove(&win);
    }

    /// `from` (a note or a folder) is now `to`: claims at or under it follow.
    fn renamed(&mut self, from: &Path, to: &Path) {
        for n in self.0.values_mut() {
            if let Some(p) = vault::reprefix(n, from, to) {
                *n = p;
            }
        }
    }

    /// The note is gone: nobody has it.
    fn removed(&mut self, note: &Path) {
        self.0.retain(|_, n| n != note);
    }

    /// `path` (a note or a folder) is gone: nobody has it, or anything under
    /// it.
    fn removed_under(&mut self, path: &Path) {
        self.0.retain(|_, n| !n.starts_with(path));
    }
}

/// Why a rename was refused (NOTE-04).
#[derive(Debug)]
pub enum RenameFailure {
    /// `validate_title` said no. The field only reverts, so the reason is
    /// for the tests and the log.
    #[allow(dead_code)]
    Invalid(TitleError),
    /// A note with that name (any case) is in the folder.
    Taken,
    Io(io::Error),
    /// The index is still building, so the links to rewrite aren't known.
    Indexing,
    /// A linking note couldn't be updated; the rename was reverted.
    Links {
        name: String,
        unrestored: bool,
    },
    /// Another move is running.
    Busy,
    /// The index couldn't be read, so no rename without rewriting.
    NoIndex,
    /// The rename failed and its rollback did too.
    Partly {
        name: String,
    },
}

/// Why a New Folder was refused.
#[derive(Debug)]
pub enum FolderError {
    /// Another move is running.
    Busy,
    /// Something with that name (any case) is in the folder.
    Taken,
    /// `validate_title` said no (the popover says why as you type).
    Invalid,
    Io(io::Error),
}

impl From<MoveError> for RenameFailure {
    fn from(e: MoveError) -> Self {
        match e {
            MoveError::Taken => RenameFailure::Taken,
            MoveError::Invalid => RenameFailure::Io(io::ErrorKind::InvalidInput.into()),
            MoveError::Indexing => RenameFailure::Indexing,
            MoveError::Rename(e) => RenameFailure::Io(e),
            MoveError::Links { name, unrestored } => RenameFailure::Links { name, unrestored },
            MoveError::Busy => RenameFailure::Busy,
            MoveError::NoIndex => RenameFailure::NoIndex,
            MoveError::PartlyMoved { name } => RenameFailure::Partly { name },
            MoveError::Changed => RenameFailure::Io(io::ErrorKind::InvalidInput.into()),
        }
    }
}

impl From<RenameError> for RenameFailure {
    fn from(e: RenameError) -> Self {
        match e {
            RenameError::Invalid(e) => RenameFailure::Invalid(e),
            RenameError::Taken => RenameFailure::Taken,
        }
    }
}

/// The stems of the notes in `dir`, except the file called `except`. An
/// unreadable folder is an error: callers refuse rather than guess it is
/// empty.
fn stems_in(dir: &Path, except: Option<&OsStr>) -> io::Result<Vec<String>> {
    let mut stems = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        if Some(e.file_name().as_os_str()) == except {
            continue;
        }
        let p = e.path();
        if vault::is_note_path(&p)
            && let Some(stem) = p.file_stem()
        {
            stems.push(stem.to_string_lossy().into_owned());
        }
    }
    Ok(stems)
}

/// The pane has edits that a changed or deleted file keeps from being saved.
fn pane_is_stuck(slot: &PaneSlot) -> bool {
    slot.borrow().as_ref().is_some_and(Pane::is_stuck)
}

struct WinEntry {
    ctl: Controller<NoteWindow>,
    /// The window's note, shared so `confirm_leave` can save it (FILE-04).
    slot: PaneSlot,
    /// Kept up to date by the window (`set_window_geometry`): read when the
    /// window has gone, and for the sidebar flag, which only the window knows.
    size: (i32, i32),
    sidebar_shown: bool,
}

struct Inner {
    root: PathBuf,
    /// App-wide settings (GSettings), for the windows to read.
    app_settings: gio::Settings,
    settings: VaultSettings,
    state: VaultState,
    /// The scan at open, kept current by the tasks that watch the vault.
    entries: Vec<Entry>,
    /// The sidebar tree, shared by every window (NAV-01).
    tree: TreeStore,
    windows: BTreeMap<WinId, WinEntry>,
    claims: Claims,
    next_id: u32,
    /// Set by `close_all`: windows that go from now on are part of the
    /// session `state.json` restores.
    quitting: bool,
    /// Windows that closed while quitting, or the last one to close: their
    /// state goes into `state.json` with the windows still open.
    departed: Vec<(WinId, WindowState)>,
    /// What each note's file held when Burrow last wrote it (VLT-08: the
    /// watcher ignores events that match).
    written: HashMap<PathBuf, ContentHash>,
    /// A leave confirmation (`confirm_leave`) is running.
    confirming: bool,
    /// Every window's sidebar, so one rename can reach them all (Task 10).
    sidebars: BTreeMap<WinId, Sidebar>,
    /// Dropping it stops the watch (VLT-08).
    watcher: Option<VaultWatcher>,
    /// The vault's stored property types (PROP-03).
    types: burrow_core::frontmatter::types::TypesFile,
    /// Follow the types file, in the dot-folders the watcher skips.
    type_monitors: Vec<gio::FileMonitor>,
    /// The vault index (VLT-07): building until the worker is done.
    index: IndexState,
    /// How the workers reach the main loop; set by `start_indexing`.
    index_tx: Option<relm4::Sender<IndexMsg>>,
    /// When the build in flight began, for the trace.
    index_started: Instant,
    /// NAV-05, NAV-06: the vault's text on its worker; set by
    /// `start_indexing`, dropped (the worker ends) when the vault closes.
    search: Option<SearchService>,
    /// Notes `apply` found new or changed, read at its end.
    index_reads: BTreeSet<PathBuf>,
    /// Orders changes against re-reads in flight on a worker.
    clock: vix::Clock,
    /// Re-read batches on a worker that haven't come back.
    reads_in_flight: usize,
    /// Bumped whenever what links resolve against changes (LINK-05).
    catalog_gen: u64,
    /// NAV-01: the Tags section's list (`Vault::tags`), and each note's
    /// tags when it was made, to tell whether a change touched any.
    tags_list: Option<Rc<Vec<(String, usize)>>>,
    tags_seen: HashMap<PathBuf, Vec<String>>,
    /// A restyle is already scheduled.
    restyle_pending: bool,
    /// An `IndexChanged` is already scheduled (LINK-03).
    index_pending: bool,
    /// The paths the index's changes named since the last `IndexChanged`.
    index_touched: BTreeSet<PathBuf>,
    /// A move runs on its worker: saves of the panes it affects are held
    /// (`moving` module).
    moving: Option<moving::MoveHold>,
    /// Watcher batches that arrived during the move, replayed after it.
    queued: Vec<Vec<Change>>,
    /// NOTE-03 empty notes left during a move: deleted once it is done
    /// (`delete_empty_note`), never while its renames run.
    empty_later: Vec<PathBuf>,
    /// Every path change `move_paths` made, newest last, with a number: a
    /// move's Undo is void if a later one touched its paths.
    rename_gen: u64,
    renames: std::collections::VecDeque<(u64, PathBuf, PathBuf)>,
    /// NOTE-07: items waiting to be trashed. Hidden everywhere (tree, index,
    /// name checks, history) but still on disk (`trashing` module).
    trash: TrashQueue,
    /// What each pending item took out of `state.json`, for Undo.
    trash_meta: Vec<trashing::Meta>,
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
    undo_requested: Vec<trashing::DeferredUndo>,
    /// Tests: what an open note's pane would say it last read or wrote.
    #[cfg(test)]
    test_bases: HashMap<PathBuf, ContentHash>,
    /// Tests: every message `send` was asked to deliver, as `Debug` text.
    #[cfg(test)]
    sent: Vec<(WinId, String)>,
    /// Tests: every `WinMsg::Found` `send` was asked to deliver.
    #[cfg(test)]
    found: Vec<(WinId, Found)>,
}

impl Inner {
    /// NOTE-07: the path is, or is under, an item waiting to be trashed or
    /// on its way to the trash.
    fn is_hidden(&self, rel: &Path) -> bool {
        self.trash.hides(rel) || self.committing.iter().any(|(_, p)| rel.starts_with(p))
    }
}

#[derive(Clone)]
pub struct Vault(Rc<RefCell<Inner>>);

/// A handle that doesn't keep the vault alive, for callbacks an editor holds:
/// the vault owns the windows, which own the editors.
#[derive(Clone)]
pub struct WeakVault(std::rc::Weak<RefCell<Inner>>);

impl WeakVault {
    pub fn upgrade(&self) -> Option<Vault> {
        self.0.upgrade().map(Vault)
    }
}

/// The size to open a stored window at (never below `MIN_WINDOW`).
pub fn restored_size(ws: &WindowState) -> (i32, i32) {
    (ws.width.max(MIN_WINDOW), ws.height.max(MIN_WINDOW))
}

/// A window's size as it is now. GTK keeps the default size current as the
/// user resizes, which is the pattern libadwaita documents for saving it.
fn live_size(w: &adw::ApplicationWindow) -> (i32, i32) {
    w.default_size()
}

impl Vault {
    /// Scan the vault and load `.burrow/`. Starts nothing: no window, no
    /// watcher (`start_watching`).
    pub fn open(root: PathBuf, settings: gio::Settings) -> io::Result<Vault> {
        let entries = vault::scan(&root)?;
        let tree = TreeStore::new(&entries);
        let vault_settings = state::load_settings(&root);
        // ED-18, §20: the attachments folder stays out of the tree while it
        // holds no notes.
        let app_json = std::fs::read_to_string(root.join(".obsidian").join("app.json")).ok();
        tree.set_attachments(burrow_core::attach::shared_folder(
            &vault_settings.attachment_folder,
            app_json.as_deref(),
        ));
        let types = properties::read_types(&root, vault_settings.use_obsidian_property_types);
        Ok(Vault(Rc::new(RefCell::new(Inner {
            settings: vault_settings,
            state: state::load_state(&root),
            root,
            app_settings: settings,
            entries,
            tree,
            windows: BTreeMap::new(),
            claims: Claims::default(),
            next_id: 1,
            quitting: false,
            departed: Vec::new(),
            written: HashMap::new(),
            confirming: false,
            sidebars: BTreeMap::new(),
            watcher: None,
            types,
            type_monitors: Vec::new(),
            index: IndexState::default(),
            index_tx: None,
            index_started: Instant::now(),
            search: None,
            index_reads: BTreeSet::new(),
            clock: vix::Clock::default(),
            reads_in_flight: 0,
            catalog_gen: 0,
            tags_list: None,
            tags_seen: HashMap::new(),
            restyle_pending: false,
            index_pending: false,
            index_touched: BTreeSet::new(),
            moving: None,
            queued: Vec::new(),
            empty_later: Vec::new(),
            rename_gen: 0,
            renames: std::collections::VecDeque::new(),
            trash: TrashQueue::new(),
            trash_meta: Vec::new(),
            committing: Vec::new(),
            commit_seq: 0,
            commit_win: HashMap::new(),
            commit_ids: HashMap::new(),
            undo_requested: Vec::new(),
            #[cfg(test)]
            test_bases: HashMap::new(),
            #[cfg(test)]
            sent: Vec::new(),
            #[cfg(test)]
            found: Vec::new(),
        }))))
    }

    pub fn downgrade(&self) -> WeakVault {
        WeakVault(Rc::downgrade(&self.0))
    }

    pub fn root(&self) -> PathBuf {
        self.0.borrow().root.clone()
    }

    pub fn name(&self) -> String {
        self.0
            .borrow()
            .root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// The vault's own preferences (`.burrow/settings.json`).
    pub fn settings(&self) -> VaultSettings {
        self.0.borrow().settings.clone()
    }

    /// §12: the vault's preferences, changed in Preferences: written
    /// atomically to `.burrow/settings.json` (nothing is written when they
    /// are unchanged, FILE-03) and in force at once. A new attachment
    /// folder is for new attachments only: nothing is moved, and the tree
    /// shows the old folder again; a new property types file re-renders
    /// open notes' properties if a type changed.
    pub fn set_settings(&self, new: VaultSettings) -> io::Result<()> {
        let (root, old) = {
            let b = self.0.borrow();
            (b.root.clone(), b.settings.clone())
        };
        if new == old {
            return Ok(());
        }
        state::save_settings(&root, &new)?;
        self.0.borrow_mut().settings = new.clone();
        if new.attachment_folder != old.attachment_folder {
            let app_json = std::fs::read_to_string(root.join(".obsidian").join("app.json")).ok();
            let tree = self.tree();
            tree.set_attachments(burrow_core::attach::shared_folder(
                &new.attachment_folder,
                app_json.as_deref(),
            ));
        }
        if new.use_obsidian_property_types != old.use_obsidian_property_types {
            self.reload_types();
        }
        Ok(())
    }

    /// App-wide settings, so a window never needs `with_app` (that is
    /// borrowed while `open_vault` launches the first window).
    pub fn app_settings(&self) -> gio::Settings {
        self.0.borrow().app_settings.clone()
    }

    /// The vault's notes at open, vault-relative, in tree order.
    pub fn notes(&self) -> Vec<PathBuf> {
        self.0
            .borrow()
            .entries
            .iter()
            .filter(|e| matches!(e.kind, EntryKind::Note { .. }))
            .map(|e| e.path.clone())
            .collect()
    }

    /// Whether the vault has any note. Reads `entries`, which the tasks that
    /// watch the vault keep current, so it is not just the open-time scan.
    pub fn has_notes(&self) -> bool {
        self.0
            .borrow()
            .entries
            .iter()
            .any(|e| matches!(e.kind, EntryKind::Note { .. }))
    }

    /// The sidebar tree, one for the vault: every window's sidebar is a view
    /// of it.
    pub fn tree(&self) -> TreeStore {
        self.0.borrow().tree.clone()
    }

    /// The folders open in the sidebar (NAV-01): what a new window starts
    /// with.
    pub fn expanded(&self) -> BTreeSet<PathBuf> {
        self.0.borrow().state.expanded.clone()
    }

    /// A window's sidebar opened or closed a folder: its set is now the
    /// vault's, and goes to `state.json` with the next save.
    pub fn set_expanded(&self, expanded: BTreeSet<PathBuf>) {
        self.0.borrow_mut().state.expanded = expanded;
    }

    /// The note (or folder) is on disk and not waiting to be trashed
    /// (NOTE-07): what a window may open or go back to.
    pub fn visible(&self, rel: &Path) -> bool {
        let b = self.0.borrow();
        !b.is_hidden(rel) && b.root.join(rel).exists()
    }

    /// The most recently viewed note that still exists and isn't open in a
    /// window (WIN-01 New Window).
    pub fn recent_unopened(&self) -> Option<PathBuf> {
        let b = self.0.borrow();
        b.state
            .most_recent_except(&|p| {
                b.claims.owner(p).is_some() || b.is_hidden(p) || !b.root.join(p).is_file()
            })
            .map(Path::to_path_buf)
    }

    /// The recently viewed notes, newest first, that can still be opened:
    /// on disk and not waiting to be trashed (NAV-04's empty query).
    pub fn recent(&self) -> Vec<PathBuf> {
        // One borrow for the list, then the disk without it.
        let (root, listed): (PathBuf, Vec<PathBuf>) = {
            let b = self.0.borrow();
            let shown = b.state.recent.iter().filter(|p| !b.is_hidden(p));
            (b.root.clone(), shown.cloned().collect())
        };
        listed
            .into_iter()
            .filter(|p| root.join(p).is_file())
            .collect()
    }

    /// VLT-04: the windows of the last session, from `state.json`; or one
    /// window on the most recent note. A vault never viewed has no recent
    /// list, so its first note stands in.
    pub fn restore_windows(&self) {
        let saved = self.0.borrow().state.windows.clone();
        if saved.is_empty() {
            let note = self
                .recent_unopened()
                .or_else(|| self.notes().into_iter().next());
            self.open_window(note, WindowState::default());
            return;
        }
        for ws in saved {
            // A note that's gone, or already restored in another window (a
            // note is open in one window only), leaves the window empty.
            let note = ws
                .note
                .clone()
                .filter(|n| self.visible(n) && self.0.borrow().claims.owner(n).is_none());
            self.open_window(note, ws);
        }
    }

    /// WIN-01: a window on `note`, or on the empty state. A note already open
    /// is presented instead of opened twice.
    pub fn new_window(&self, note: Option<PathBuf>) -> WinId {
        if let Some(id) = note
            .as_deref()
            .and_then(|n| self.0.borrow().claims.owner(n))
        {
            self.present(id);
            return id;
        }
        self.open_window(note, WindowState::default())
    }

    /// New Window (Ctrl+Shift+N, WIN-01): on the most recently viewed note
    /// that isn't open, or on the empty state.
    pub fn new_window_on_recent(&self) -> WinId {
        self.new_window(self.recent_unopened())
    }

    fn open_window(&self, note: Option<PathBuf>, ws: WindowState) -> WinId {
        let id = {
            let mut b = self.0.borrow_mut();
            let id = WinId(b.next_id);
            b.next_id += 1;
            id
        };
        let state = WindowState { note, ..ws.clone() };
        let slot: PaneSlot = Rc::default();
        let init = WinInit {
            vault: self.clone(),
            id,
            slot: slot.clone(),
            note: state.note.clone(),
            state,
        };
        // No borrow held: `init` runs now and calls back into the vault.
        let ctl = NoteWindow::builder().launch(init).detach();
        let window = ctl.widget().clone();
        relm4::main_application().add_window(&window);
        self.0.borrow_mut().windows.insert(
            id,
            WinEntry {
                ctl,
                slot,
                size: restored_size(&ws),
                sidebar_shown: ws.sidebar_shown,
            },
        );
        window.present();
        id
    }

    /// WIN-01: the window `win` takes `note`. `Err(owner)` if another window
    /// has it; that window should be presented instead.
    pub fn claim(&self, win: WinId, note: &Path) -> Result<(), WinId> {
        self.0.borrow_mut().claims.claim(win, note)
    }

    /// The window that has `note` open, if any.
    pub fn owner_of(&self, note: &Path) -> Option<WinId> {
        self.0.borrow().claims.owner(note)
    }

    /// Whether a window other than `win` has `note` (WIN-01). Unlike `claim`,
    /// it takes nothing.
    pub fn open_elsewhere(&self, win: WinId, note: &Path) -> bool {
        self.0
            .borrow()
            .claims
            .owner(note)
            .is_some_and(|owner| owner != win)
    }

    /// Whether a leave confirmation (FILE-04) is open.
    pub fn is_confirming(&self) -> bool {
        self.0.borrow().confirming
    }

    /// The window's note is no longer open there.
    pub fn release(&self, win: WinId) {
        self.0.borrow_mut().claims.release(win);
    }

    /// Bring a window to the front.
    pub fn present(&self, win: WinId) {
        let w = self
            .0
            .borrow()
            .windows
            .get(&win)
            .map(|e| e.ctl.widget().clone());
        if let Some(w) = w {
            w.present(); // after the borrow is dropped
        }
    }

    /// Message a window.
    pub fn send(&self, win: WinId, msg: WinMsg) {
        #[cfg(test)]
        {
            let mut b = self.0.borrow_mut();
            b.sent.push((win, format!("{msg:?}")));
            if let WinMsg::Found(f) = &msg {
                b.found.push((win, f.clone()));
            }
        }
        if let Some(e) = self.0.borrow().windows.get(&win) {
            e.ctl.sender().send(msg).ok();
        }
    }

    /// A window tells the vault its size and sidebar flag, for `state.json`.
    pub fn set_window_geometry(&self, win: WinId, size: (i32, i32), sidebar_shown: bool) {
        if let Some(e) = self.0.borrow_mut().windows.get_mut(&win) {
            e.size = size;
            e.sidebar_shown = sidebar_shown;
        }
    }

    /// The layout checks (`dev::layout`): window `win`'s widget, and the
    /// sidebar flag it last stored for `state.json`.
    pub fn window_for_checks(&self, win: WinId) -> Option<(adw::ApplicationWindow, bool)> {
        let b = self.0.borrow();
        let e = b.windows.get(&win)?;
        Some((e.ctl.widget().clone(), e.sidebar_shown))
    }

    /// The leak probe: how many search matches window `win`'s note holds
    /// (NAV-05).
    pub fn shown_search_hits(&self, win: WinId) -> usize {
        let slot = self.0.borrow().windows.get(&win).map(|w| w.slot.clone());
        slot.and_then(|s| s.borrow().as_ref().map(Pane::search_hit_count))
            .unwrap_or(0)
    }

    /// The window has been destroyed: forget it. Its controller is dropped
    /// from an idle, because this runs inside that component's own `update`.
    pub fn window_closed(&self, win: WinId) {
        let (entry, sidebar, last) = {
            let mut b = self.0.borrow_mut();
            let note = b.claims.0.get(&win).cloned();
            b.claims.release(win);
            if let Some(s) = b.search.as_mut() {
                s.forget(win);
            }
            let sidebar = b.sidebars.remove(&win);
            let Some(e) = b.windows.remove(&win) else {
                return;
            };
            let last = b.windows.is_empty();
            if b.quitting || last {
                let ws = WindowState {
                    note,
                    width: e.size.0,
                    height: e.size.1,
                    sidebar_shown: e.sidebar_shown,
                };
                b.departed.push((win, ws));
            }
            (e, sidebar, last)
        };
        // NOTE-07: the last window going ends the app; what waits in the
        // queue is trashed now, not left behind.
        if last {
            self.commit_all_now();
        }
        // Quitting writes once, when the last window is gone. Closing one of
        // several writes now, so a crash keeps the others.
        if last || !self.0.borrow().quitting {
            self.save_state();
        }
        glib::idle_add_local_once(move || drop((entry, sidebar)));
    }

    /// Whether any of this vault's windows is still open.
    pub fn has_windows(&self) -> bool {
        !self.0.borrow().windows.is_empty()
    }

    /// Quit or switch vault: every window saves and closes itself. Call
    /// `confirm_leave(None)` first, so a failed save is asked about while
    /// the window can still stay. The state of the whole session goes to
    /// `state.json` when the last one has gone.
    pub fn close_all(&self) {
        // NOTE-07: quitting (or leaving the vault) commits the pending
        // trash, before anything else can go wrong.
        self.commit_all_now();
        let ids: Vec<WinId> = {
            let mut b = self.0.borrow_mut();
            b.quitting = true;
            // This instance is going away (quit, or another vault took
            // over): stop indexing, so it can't write stale state.
            b.index_tx = None;
            b.index.retire();
            // The search worker ends with its queue.
            b.search = None;
            b.windows.keys().copied().collect()
        };
        for id in ids {
            self.send(id, WinMsg::Close);
        }
    }

    /// Bring one of the vault's windows to the front, if it has any.
    pub fn present_any(&self) {
        let win = self.0.borrow().windows.keys().next().copied();
        if let Some(win) = win {
            self.present(win);
        }
    }

    /// Burrow wrote `rel` and the file now hashes to `hash` (VLT-08).
    pub fn note_written(&self, rel: &Path, hash: ContentHash) {
        let mut b = self.0.borrow_mut();
        // NOTE-07: a note waiting for the trash is out of the vault; a save
        // that raced the delete mustn't bring it back (the index, the
        // watcher's own-write record).
        if b.is_hidden(rel) {
            return;
        }
        b.written.insert(rel.to_path_buf(), hash);
    }

    /// The hash of what Burrow last wrote to `rel`, if it has.
    pub fn last_written(&self, rel: &Path) -> Option<ContentHash> {
        self.0.borrow().written.get(rel).copied()
    }

    /// VLT-07: build the index on a worker thread, now. The windows work
    /// meanwhile (links look resolved, the index isn't `Ready`); every change
    /// that arrives is queued and replayed on the built index. Results come
    /// back down a channel to a future on the main loop, which holds only a
    /// `Weak`, like the watcher's.
    pub fn start_indexing(&self) {
        let (tx, rx) = relm4::channel::<IndexMsg>();
        self.0.borrow_mut().index_tx = Some(tx);
        let weak = Rc::downgrade(&self.0);
        relm4::spawn_local(async move {
            while let Some(msg) = rx.recv().await {
                let Some(inner) = weak.upgrade() else { break };
                Vault(inner).index_msg(msg);
            }
        });
        let (tx, rx) = relm4::channel::<Reply>();
        self.0.borrow_mut().search = SearchService::start(tx);
        let weak = Rc::downgrade(&self.0);
        relm4::spawn_local(async move {
            while let Some(reply) = rx.recv().await {
                let Some(inner) = weak.upgrade() else { break };
                Vault(inner).search_reply(reply);
            }
        });
        self.begin_fill();
        self.begin_build();
    }

    /// NAV-05: the search worker reads the vault's notes afresh (at open,
    /// and on a rescan, since events were lost). Changes after this queue
    /// behind the read and apply on top of it.
    fn begin_fill(&self) {
        let mut b = self.0.borrow_mut();
        let notes: Vec<PathBuf> = b
            .entries
            .iter()
            .filter(|e| matches!(e.kind, EntryKind::Note { .. }))
            .map(|e| e.path.clone())
            .collect();
        let root = b.root.clone();
        if let Some(s) = b.search.as_mut() {
            s.fill(root, notes);
        }
    }

    /// NAV-05: run `query` over the vault's text on the search worker
    /// (PERF-05). The answer goes to `win` as `WinMsg::Found(Found::Search)`;
    /// before the text is read, `Found::Indexing` goes at once and the
    /// answer follows. A newer search from the same window makes older
    /// answers stale: they are never sent. A window should use one counter
    /// for `generation` across `search` and `tagged`, so `Indexing { generation }` names
    /// the question it is about.
    /// If the worker couldn't start, an empty answer goes at once; a closed
    /// vault sends nothing.
    #[allow(dead_code)] // Task 5 calls it
    pub fn search(&self, win: WinId, generation: u64, query: &str) {
        let filled = {
            let mut b = self.0.borrow_mut();
            // A closed vault (`close_all`) answers nothing.
            if b.quitting {
                return;
            }
            b.search.as_mut().map(|s| {
                s.ask(Job::Search {
                    win,
                    generation,
                    query: query.to_string(),
                })
            })
        };
        let Some(filled) = filled else {
            // No worker (it couldn't start): nothing is found, said at once
            // so the window doesn't wait.
            let results = Default::default();
            let query = query.to_string();
            let found = Found::Search {
                generation,
                query,
                results,
            };
            self.send(win, WinMsg::Found(found));
            return;
        };
        if !filled {
            self.send(win, WinMsg::Found(Found::Indexing { generation }));
        }
    }

    /// NAV-06: the notes using `tag` (or a tag nested under it), in path
    /// order, with their titles and lines, as `WinMsg::Found(Found::Tagged)`.
    /// Which notes is the index's answer (`Index::notes_with_tag`, here);
    /// their lines are found on the search worker. While the index builds
    /// or the text is being read, `Found::Indexing` goes at once and the
    /// answer follows. Staleness is as `search`'s, per kind.
    #[allow(dead_code)] // Task 6 calls it
    pub fn tagged(&self, win: WinId, generation: u64, tag: &str) {
        let waits = {
            let mut b = self.0.borrow_mut();
            if b.quitting {
                return;
            }
            let building = b.index.status() == Status::Building;
            match b.search.as_mut() {
                Some(s) if building => s.wait_for_index(win, generation, tag),
                Some(_) => {}
                None => {
                    drop(b);
                    // No worker (see `search`): no notes, at once.
                    let found = Found::Tagged {
                        generation,
                        tag: tag.to_string(),
                        notes: Vec::new().into(),
                    };
                    self.send(win, WinMsg::Found(found));
                    return;
                }
            }
            building
        };
        let filled = if waits {
            false
        } else {
            self.ask_tagged(win, generation, tag)
        };
        if !filled {
            self.send(win, WinMsg::Found(Found::Indexing { generation }));
        }
    }

    /// Send a tag question to the worker, with the index's notes for it
    /// (none if the index failed: the worker then reads every note). True if
    /// the text is filled.
    fn ask_tagged(&self, win: WinId, generation: u64, tag: &str) -> bool {
        let mut b = self.0.borrow_mut();
        let notes = b.index.index().map(|ix| {
            ix.notes_with_tag(tag)
                .into_iter()
                .map(|p| {
                    let title = ix.note(&p).map(|n| n.title.clone()).unwrap_or_default();
                    (p, title)
                })
                .collect()
        });
        let Some(s) = b.search.as_mut() else {
            return true;
        };
        s.ask(Job::Tagged {
            win,
            generation,
            tag: tag.to_string(),
            notes,
        })
    }

    /// The index is built (or failed): the tag questions that waited for
    /// it are asked now. Their `Indexing` was already sent.
    fn ask_waiting_tags(&self) {
        let waiting = match self.0.borrow_mut().search.as_mut() {
            Some(s) => s.take_waiting(),
            None => return,
        };
        for (win, generation, tag) in waiting {
            self.ask_tagged(win, generation, &tag);
        }
    }

    /// The search worker's reply, on the main loop. An answer goes to its
    /// window only if it is the newest that window asked of its kind.
    fn search_reply(&self, reply: Reply) {
        if self.0.borrow().quitting {
            return;
        }
        match reply {
            Reply::Filled {
                fill,
                notes,
                bytes,
                took,
                ok,
            } => {
                // A current fill also has the worker read again where
                // renames put notes meanwhile (`SearchService::filled`).
                let Some(since) = self
                    .0
                    .borrow_mut()
                    .search
                    .as_mut()
                    .and_then(|s| s.filled(fill))
                else {
                    return;
                };
                if trace_index() {
                    eprintln!(
                        "burrow: search: {notes} notes read in {:.0} ms, {:.1} MB held (ready {:.0} ms after start{})",
                        took.as_secs_f64() * 1000.0,
                        bytes as f64 / 1e6,
                        since.as_secs_f64() * 1000.0,
                        if ok { "" } else { "; it panicked" },
                    );
                }
            }
            Reply::Found(win, kind, found) => {
                let generation = match &found {
                    Found::Search { generation, .. }
                    | Found::Tagged { generation, .. }
                    | Found::Indexing { generation } => *generation,
                };
                let current = self
                    .0
                    .borrow()
                    .search
                    .as_ref()
                    .is_some_and(|s| s.is_current(win, kind, generation));
                if current {
                    self.send(win, WinMsg::Found(found));
                }
            }
        }
    }

    /// Start a build from the scan in `entries`. A worker that can't start
    /// or panics leaves `Failed`: links stay unflagged, and the app lives.
    fn begin_build(&self) {
        let (build, tx, root, files, auto) = {
            let mut b = self.0.borrow_mut();
            let Some(tx) = b.index_tx.clone() else { return };
            b.index_started = Instant::now();
            let build = b.index.start();
            let files: Vec<PathBuf> = b
                .entries
                .iter()
                .filter(|e| e.kind != EntryKind::Folder)
                .map(|e| e.path.clone())
                .collect();
            (
                build,
                tx,
                b.root.clone(),
                files,
                b.state.auto_titled.clone(),
            )
        };
        let job = {
            let tx = tx.clone();
            move || {
                // Developer check: hold the build back so a test can change
                // the vault while it waits (the file list is already taken).
                if let Some(ms) = std::env::var("BURROW_TRACE_INDEX_DELAY_MS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                {
                    std::thread::sleep(Duration::from_millis(ms));
                }
                let t = Instant::now();
                let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let ix = Index::build(&root, &files);
                    // NOTE-03 for the notes already linked, off the main thread.
                    let fixes = vix::fixed_by_links(&ix, &auto);
                    (ix, fixes, t.elapsed())
                }));
                tx.send(IndexMsg::Built {
                    build,
                    result: built.ok().map(Box::new),
                })
                .ok();
            }
        };
        if let Err(e) = std::thread::Builder::new()
            .name("burrow-index".into())
            .spawn(job)
        {
            eprintln!("burrow: can't start the index worker: {e}");
            tx.send(IndexMsg::Built {
                build,
                result: None,
            })
            .ok();
        }
    }

    /// Tests: whether the index is built (VLT-07). The app asks
    /// `index_status`, which also tells a failed build apart.
    #[cfg(test)]
    pub fn index_ready(&self) -> bool {
        self.index_status() == Status::Ready
    }

    /// `Building`, `Ready`, or `Failed` (the worker panicked: nothing will be
    /// built, so a window shows no spinner and flags no link).
    pub fn index_status(&self) -> Status {
        self.0.borrow().index.status()
    }

    /// Read the index, if it is ready. `f` runs with the vault borrowed: keep
    /// it short and pure. It must not call GTK or any `Vault` method that
    /// writes (that would panic), so collect what you need and return it.
    /// A note waiting to be trashed (NOTE-07) is not in the index: hiding it
    /// removes it, so no result names it and nobody needs to filter.
    /// The index's updates parse on the main thread (see `note_saved`).
    pub fn with_index<R>(&self, f: impl FnOnce(&Index) -> R) -> Option<R> {
        self.0.borrow().index.index().map(f)
    }

    /// NAV-01: the vault's tags with how many notes carry each
    /// (`Index::tags`), or `None` while there is no index. The list is made
    /// again only when a note's tags changed: `changed` names the notes an
    /// index change touched (`None`: anything may have, after a build).
    /// Every window shares it, so an autosave that touches no tag costs a
    /// lookup per changed note, not a walk over the vault's tags.
    pub fn tags(&self, changed: Option<&[PathBuf]>) -> Option<Rc<Vec<(String, usize)>>> {
        let mut b = self.0.borrow_mut();
        let b = &mut *b;
        let Some(ix) = b.index.index() else {
            b.tags_list = None;
            b.tags_seen.clear();
            return None;
        };
        let now = |p: &Path| ix.note(p).map_or(&[][..], |n| &n.tags[..]);
        let stale = match (changed, &b.tags_list) {
            (Some(paths), Some(_)) => paths
                .iter()
                .any(|p| b.tags_seen.get(p).map_or(&[][..], |v| &v[..]) != now(p)),
            _ => true,
        };
        if stale {
            b.tags_seen = ix
                .catalog()
                .notes()
                .filter(|p| !now(p).is_empty())
                .map(|p| (p.to_path_buf(), now(p).to_vec()))
                .collect();
            b.tags_list = Some(Rc::new(ix.tags()));
        }
        b.tags_list.clone()
    }

    /// Bumped whenever what links resolve against changes: a file came, went
    /// or moved, a note's aliases or headings changed, or the index just
    /// became ready (LINK-05).
    pub fn catalog_generation(&self) -> u64 {
        self.0.borrow().catalog_gen
    }

    /// A worker's result, on the main loop. A retired vault (`close_all`)
    /// ignores it: an old instance must not write state any more.
    fn index_msg(&self, msg: IndexMsg) {
        let texts = matches!(msg, IndexMsg::Texts { .. });
        if !self.0.borrow().quitting {
            self.index_msg_inner(msg);
        }
        if texts {
            // The history is only for batches in flight.
            let mut b = self.0.borrow_mut();
            b.reads_in_flight = b.reads_in_flight.saturating_sub(1);
            if b.reads_in_flight == 0 {
                b.clock.settle();
            }
        }
    }

    fn index_msg_inner(&self, msg: IndexMsg) {
        match msg {
            IndexMsg::Built { build, result } => {
                let Some((ix, fixes, took)) = result.map(|r| *r) else {
                    if self.0.borrow_mut().index.fail(build) {
                        eprintln!("burrow: the index worker panicked; links won't be flagged");
                        self.ask_waiting_tags();
                        self.send_all(|| WinMsg::IndexReady);
                    }
                    return;
                };
                let n = ix.catalog().notes().count();
                let (replayed, since) = {
                    let mut b = self.0.borrow_mut();
                    (b.index.finish(build, ix), b.index_started.elapsed())
                };
                let Some(replayed) = replayed else { return };
                if trace_index() {
                    eprintln!(
                        "burrow: index: {n} notes built in {:.0} ms (ready {:.0} ms after start, {} queued changes replayed)",
                        took.as_secs_f64() * 1000.0,
                        since.as_secs_f64() * 1000.0,
                        replayed.len(),
                    );
                }
                self.fix_titles(&fixes);
                let (updated, arrived) = vix::touched(&replayed);
                self.check_fixes(&updated, &arrived);
                // The worker may have read a note under its old name, before
                // or after a replayed rename moved it: read those again.
                self.queue_reads_under(&vix::renamed_to(&replayed));
                if trace_index() && !self.0.borrow().index_reads.is_empty() {
                    eprintln!(
                        "burrow: index: {} notes moved during the build are read again",
                        self.0.borrow().index_reads.len()
                    );
                }
                self.flush_index_reads(&[]);
                self.catalog_changed();
                self.ask_waiting_tags();
                self.send_all(|| WinMsg::IndexReady);
            }
            IndexMsg::Texts { build, stamp, ops } => {
                if build != self.0.borrow().index.current() {
                    return;
                }
                // Text for a note that changed since the batch was sent is
                // older than what the index has. One that moved is read
                // again at its new name.
                let mut keep = Vec::new();
                let mut again = Vec::new();
                {
                    let b = self.0.borrow();
                    for op in ops {
                        let IndexOp::Update(p, _) = &op else { continue };
                        let now = b.clock.current_path(p, stamp);
                        if now != *p {
                            again.push(now);
                        } else if b.entries.iter().any(|e| e.path == *p)
                            && b.clock.is_fresh(p, stamp)
                        {
                            keep.push(op);
                        }
                    }
                }
                self.index_changed(keep);
                self.queue_reads_under(&again);
                self.flush_index_reads(&[]);
            }
        }
    }

    /// The notes at or under `paths` (as `entries` has them now) are read
    /// at the next `flush_index_reads`.
    fn queue_reads_under(&self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        let mut b = self.0.borrow_mut();
        let notes: Vec<PathBuf> = b
            .entries
            .iter()
            .filter(|e| matches!(e.kind, EntryKind::Note { .. }))
            .filter(|e| paths.iter().any(|p| e.path.starts_with(p)))
            .map(|e| e.path.clone())
            .collect();
        b.index_reads.extend(notes);
    }

    /// Apply `ops`: at once if the index is ready, queued if it is building.
    /// Returns true if the catalog changed (the windows are told, debounced).
    fn push_index_ops(&self, ops: &[IndexOp]) -> bool {
        let mut changed = false;
        {
            let mut b = self.0.borrow_mut();
            for op in ops {
                match op {
                    IndexOp::Update(p, _) => b.clock.updated(p),
                    IndexOp::Rename(from, to) => b.clock.renamed(from, to),
                    _ => {}
                }
                // NAV-05: the search worker gets every change too, queued
                // before any later question, so a window that re-runs its
                // query on `IndexChanged` (sent later) sees it.
                if let Some(s) = b.search.as_mut() {
                    s.op(op);
                }
                changed |= b.index.push(op.clone());
            }
        }
        if changed {
            self.catalog_changed();
        }
        if !ops.is_empty() {
            self.index_touched(ops);
        }
        changed
    }

    /// LINK-03: the index took a change (any text, not only what links
    /// resolve against): the backlinks may differ. Windows are told once the
    /// burst is over.
    fn index_touched(&self, ops: &[IndexOp]) {
        let mut b = self.0.borrow_mut();
        for op in ops {
            match op {
                IndexOp::Update(p, _) | IndexOp::AddFile(p) | IndexOp::Remove(p) => {
                    b.index_touched.insert(p.clone());
                }
                IndexOp::Rename(from, to) => {
                    b.index_touched.insert(from.clone());
                    b.index_touched.insert(to.clone());
                }
            }
        }
        if std::mem::replace(&mut b.index_pending, true) {
            return;
        }
        drop(b);
        self.schedule_index_changed();
    }

    /// The unit tests run on many threads and have no main loop.
    #[cfg(test)]
    fn schedule_index_changed(&self) {
        let mut b = self.0.borrow_mut();
        b.index_pending = false;
        b.index_touched.clear();
    }

    #[cfg(not(test))]
    fn schedule_index_changed(&self) {
        let weak = Rc::downgrade(&self.0);
        glib::timeout_add_local_once(RESTYLE_DEBOUNCE, move || {
            let Some(inner) = weak.upgrade() else { return };
            let v = Vault(inner);
            let paths: std::sync::Arc<[PathBuf]> = {
                let mut b = v.0.borrow_mut();
                b.index_pending = false;
                std::mem::take(&mut b.index_touched).into_iter().collect()
            };
            v.send_all(|| WinMsg::IndexChanged(paths.clone()));
        });
    }

    /// `push_index_ops`, then NOTE-03 for what the ops touched.
    fn index_changed(&self, ops: Vec<IndexOp>) {
        self.push_index_ops(&ops);
        let (updated, arrived) = vix::touched(&ops);
        self.check_fixes(&updated, &arrived);
    }

    /// Burrow saved `rel` with this text: the index follows (VLT-08, LINK-05,
    /// NOTE-03). Call it with `note_written`. `Index::update` parses the text
    /// here, on the main thread, and has no panic guard of its own: it relies
    /// on the core parser's depth guards (the same ones the build's workers
    /// rely on), and a panic here would take the app down like any other.
    pub fn note_saved(&self, rel: &Path, text: &str) {
        // NOTE-07: see `note_written`.
        if self.0.borrow().is_hidden(rel) {
            return;
        }
        self.index_changed(vec![IndexOp::Update(rel.to_path_buf(), text.to_string())]);
    }

    /// NOTE-03: auto-titled notes that another note links to become fixed.
    /// `updated` are notes with new text: the auto-titled notes they link to
    /// (not themselves) are fixed, from `Index::link_targets`, which resolves
    /// only those notes' links. `arrived` are notes that are new or moved:
    /// an auto-titled one is checked with `has_backlinks`, since links
    /// elsewhere may now resolve to it. A no-op until the index is ready;
    /// the worker checks every auto-titled note once when it is, and the
    /// queue replay covers the rest.
    fn check_fixes(&self, updated: &[PathBuf], arrived: &[PathBuf]) {
        let fixes = {
            let b = self.0.borrow();
            let Some(ix) = b.index.index() else { return };
            let auto = &b.state.auto_titled;
            let mut v = vix::fixed_by_saved(ix, auto, updated);
            let arr: Vec<PathBuf> = arrived
                .iter()
                .filter(|a| auto.contains(*a) && !v.contains(a))
                .cloned()
                .collect();
            v.extend(vix::linked_among(ix, &arr));
            v
        };
        self.fix_titles(&fixes);
    }

    /// `fix_title` for several notes, with one write of `state.json`.
    fn fix_titles(&self, rels: &[PathBuf]) {
        let changed = {
            let mut b = self.0.borrow_mut();
            let mut changed = false;
            for r in rels {
                changed |= b.state.auto_titled.remove(r);
            }
            changed
        };
        if changed {
            self.save_state();
        }
    }

    /// LINK-05: what links resolve against changed. Windows are told once
    /// the burst is over, so a folder of notes arriving restyles once.
    fn catalog_changed(&self) {
        {
            let mut b = self.0.borrow_mut();
            b.catalog_gen += 1;
            if std::mem::replace(&mut b.restyle_pending, true) {
                return;
            }
        }
        self.schedule_restyle();
    }

    /// The unit tests run on many threads and have no main loop.
    #[cfg(test)]
    fn schedule_restyle(&self) {
        self.0.borrow_mut().restyle_pending = false;
    }

    #[cfg(not(test))]
    fn schedule_restyle(&self) {
        let weak = Rc::downgrade(&self.0);
        glib::timeout_add_local_once(RESTYLE_DEBOUNCE, move || {
            let Some(inner) = weak.upgrade() else { return };
            let v = Vault(inner);
            let generation = {
                let mut b = v.0.borrow_mut();
                b.restyle_pending = false;
                b.catalog_gen
            };
            if trace_index() {
                eprintln!("burrow: index: catalog generation {generation}, windows restyle");
            }
            v.send_all(|| WinMsg::CatalogChanged(generation));
        });
    }

    /// The scan found these entries new and those gone (VLT-08): the index
    /// follows. New notes are read at the end of `apply`.
    fn index_synced(&self, added: &[Entry], removed: &[Entry]) {
        let mut ops: Vec<IndexOp> = removed
            .iter()
            .map(|e| IndexOp::Remove(e.path.clone()))
            .collect();
        let mut reads = Vec::new();
        for e in added.iter().filter(|e| e.kind != EntryKind::Folder) {
            ops.push(IndexOp::AddFile(e.path.clone()));
            if matches!(e.kind, EntryKind::Note { .. }) {
                reads.push(e.path.clone());
            }
        }
        self.push_index_ops(&ops);
        self.0.borrow_mut().index_reads.extend(reads);
    }

    /// The end of `apply`: re-read the notes it found new or changed. A few
    /// are read here; a folder's worth go to a worker (VLT-07), and their
    /// texts come back as `IndexMsg::Texts`. Burrow's own saves are skipped
    /// (`note_saved` did them).
    fn flush_index_reads(&self, present: &[PathBuf]) {
        let mut paths: BTreeSet<PathBuf> = std::mem::take(&mut self.0.borrow_mut().index_reads);
        paths.extend(present.iter().filter(|p| vault::is_note_path(p)).cloned());
        if paths.is_empty() {
            return;
        }
        let (root, tx, build, stamp) = {
            let b = self.0.borrow();
            (
                b.root.clone(),
                b.index_tx.clone(),
                b.index.current(),
                b.clock.stamp(),
            )
        };
        let paths: Vec<PathBuf> = paths.into_iter().collect();
        match tx {
            Some(tx) if paths.len() > MAIN_THREAD_READS => {
                if trace_index() {
                    eprintln!("burrow: index: {} notes re-read on a worker", paths.len());
                }
                let spawned = std::thread::Builder::new()
                    .name("burrow-index-reads".into())
                    .spawn(move || {
                        let ops = vix::read_ops(&root, &paths);
                        tx.send(IndexMsg::Texts { build, stamp, ops }).ok();
                    });
                match spawned {
                    Ok(_) => self.0.borrow_mut().reads_in_flight += 1,
                    Err(e) => eprintln!("burrow: can't start the index worker: {e}"),
                }
            }
            _ => {
                let ops: Vec<IndexOp> = paths
                    .iter()
                    .filter(|p| !self.is_own_write(p))
                    .filter_map(|p| Some(IndexOp::Update(p.clone(), vix::read_text(&root, p)?)))
                    .collect();
                self.index_changed(ops);
            }
        }
    }

    /// The file holds what Burrow last wrote there.
    fn is_own_write(&self, rel: &Path) -> bool {
        let Some(last) = self.last_written(rel) else {
            return false;
        };
        std::fs::read(self.root().join(rel)).is_ok_and(|b| content_hash(&b) == last)
    }

    /// VLT-08: watch the vault. The debouncer's thread sends each batch of
    /// changes down a channel; a future on the main loop applies them. It
    /// holds only a `Weak`, so it ends with the vault (dropping the watcher
    /// drops the sender).
    pub fn start_watching(&self) {
        let (tx, rx) = relm4::channel::<Vec<Change>>();
        let root = self.root();
        match VaultWatcher::start(&root, move |batch| {
            tx.send(batch).ok();
        }) {
            Ok(w) => self.0.borrow_mut().watcher = Some(w),
            Err(e) => eprintln!("burrow: can't watch {}: {e}", root.display()),
        }
        self.watch_types();
        let weak = Rc::downgrade(&self.0);
        relm4::spawn_local(async move {
            while let Some(batch) = rx.recv().await {
                let Some(inner) = weak.upgrade() else { break };
                Vault(inner).watch_batch(batch);
            }
        });
    }

    /// VLT-08: what happened outside Burrow. Judged against the disk as it is
    /// now, so every step is safe to repeat (Burrow's own renames and saves
    /// arrive here too, after they were applied).
    ///
    /// 1. Renames go through `path_renamed`, simultaneously: a lone one
    ///    directly, several as `from -> temporary -> to` so a swap works.
    ///    One whose target is gone again, or that overwrote a note, is
    ///    handled by looking at the disk instead.
    /// 2. Each changed path (and the folder above one the tree doesn't
    ///    know) is diffed against the scan: additions and removals reach
    ///    `entries`, the tree, `state.json` and the windows' histories. A
    ///    `Present` folder is scanned, which finds what `mkdir -p` made
    ///    before its watch existed.
    /// 3. An open note whose file is gone, after a rescan if a rename left
    ///    it missing, gets `DeletedOnDisk`; one reported `Present` whose
    ///    content isn't what Burrow last wrote gets `ChangedOnDisk`.
    fn apply(&self, batch: Vec<Change>) {
        let root = self.root();
        let mut rescan = false;
        let mut renames = Vec::new();
        let mut paths: Vec<PathBuf> = Vec::new();
        let mut present_files: Vec<PathBuf> = Vec::new();
        for c in batch {
            match c {
                Change::Rescan => rescan = true,
                Change::Renamed { from, to } => renames.push((from, to)),
                Change::Present { path, is_dir } => {
                    if !is_dir {
                        present_files.push(path.clone());
                    }
                    paths.push(path);
                }
                Change::Removed(path) => paths.push(path),
            }
        }
        let before = paths.len();
        rescan |= self.apply_renames(&renames, &mut paths);
        // What a rename landed on (a note it replaced) changed content too.
        present_files.extend(paths[before..].iter().cloned());
        // NOTE-07: what waits for the trash is still on disk, and stays out
        // of the vault until it is restored or gone.
        {
            let b = self.0.borrow();
            present_files.retain(|p| !b.is_hidden(p));
        }
        let mut changed = false;
        if rescan {
            changed |= self.sync_subtree(Path::new(""));
        } else {
            let mut done: BTreeSet<PathBuf> = BTreeSet::new();
            for p in paths {
                if done.insert(p.clone()) {
                    changed |= self.sync_subtree(&p);
                }
            }
        }
        // A rename can leave an open note where nothing is (nested renames in
        // one batch have no single answer, watch::remap): look at the whole
        // vault before calling it deleted.
        let claims = self.claimed();
        if !rescan && !renames.is_empty() && claims.iter().any(|(_, n)| !root.join(n).is_file()) {
            changed |= self.sync_subtree(Path::new(""));
        }
        // The index (VLT-07). Events were lost on a rescan, so the index is
        // built again from the fresh scan; otherwise it re-reads the notes
        // that are new or changed.
        if rescan {
            self.0.borrow_mut().index_reads.clear();
            self.begin_fill();
            self.begin_build();
        } else {
            self.flush_index_reads(&present_files);
        }
        for (win, note) in claims {
            if !root.join(&note).is_file() {
                self.send(win, WinMsg::DeletedOnDisk(note));
            } else if (rescan || present_files.contains(&note)) && self.is_outside_write(&note) {
                self.send(win, WinMsg::ChangedOnDisk(note));
            }
        }
        if changed {
            self.tree_changed();
        }
    }

    /// The tree changed: every window re-opens its folders and finds its
    /// note again, and `state.json` follows.
    fn tree_changed(&self) {
        self.send_all(|| WinMsg::TreeChanged);
        self.save_state();
    }

    /// The notes the windows have, by window.
    fn claimed(&self) -> Vec<(WinId, PathBuf)> {
        self.0
            .borrow()
            .claims
            .0
            .iter()
            .map(|(w, n)| (*w, n.clone()))
            .collect()
    }

    /// Whether the vault has an entry at `rel`.
    fn knows(&self, rel: &Path) -> bool {
        self.0.borrow().entries.iter().any(|e| e.path == rel)
    }

    /// VLT-08: the file's content isn't what Burrow last wrote there (or
    /// Burrow hasn't written it). Burrow's own saves compare equal and are
    /// ignored by hash, never by timing. The record is dropped once an
    /// outside change is passed on, so a later change back to the old text
    /// isn't mistaken for Burrow's own write.
    fn is_outside_write(&self, rel: &Path) -> bool {
        let root = self.root();
        let Ok(bytes) = std::fs::read(root.join(rel)) else {
            return false;
        };
        let hash = content_hash(&bytes);
        if self.last_written(rel) == Some(hash) {
            return false;
        }
        self.0.borrow_mut().written.remove(rel);
        true
    }

    /// Step 1 of `apply`. Returns true if a rescan is needed. Paths whose
    /// state should be looked at on the disk go into `look`.
    fn apply_renames(&self, renames: &[(PathBuf, PathBuf)], look: &mut Vec<PathBuf>) -> bool {
        let root = self.root();
        let mut rescan = false;
        let mut live: Vec<(&PathBuf, &PathBuf)> = Vec::new();
        for (from, to) in renames {
            if self.0.borrow().trash.hides(from) {
                // NOTE-07: an item waiting for the trash was renamed from
                // outside: the pending trash follows it, and it stays hidden.
                self.pending_renamed(from, to);
            } else if !self.knows(from) {
                // Burrow's own rename, already applied, or something the
                // vault never saw: just look at where it is now.
                look.push(to.clone());
            } else if vault::entry_at(&root, to).is_none() {
                // Moved again or deleted within the batch.
                rescan = true;
            } else if self.knows(to) && !renames.iter().any(|(f, _)| f == to) {
                // It replaced a note: the old one is gone, the other changed.
                look.push(from.clone());
                look.push(to.clone());
            } else {
                live.push((from, to));
            }
        }
        match live.as_slice() {
            [] => {}
            [(from, to)] => self.path_renamed(from, to),
            _ => {
                let pairs: Vec<(PathBuf, PathBuf)> = live
                    .iter()
                    .map(|(f, t)| ((*f).clone(), (*t).clone()))
                    .collect();
                self.path_renamed_all(&pairs);
            }
        }
        rescan
    }

    /// Step 2 of `apply`: make `entries`, the tree and the rest agree with
    /// the disk at `rel` (everything if it is empty). Returns true if the
    /// tree changed.
    fn sync_subtree(&self, rel: &Path) -> bool {
        let root = self.root();
        // A path under a folder the vault doesn't know (a file made in a
        // folder made a moment before) is found through the folder.
        let top = rel
            .ancestors()
            .filter(|a| !a.as_os_str().is_empty() && !self.knows(a))
            .last()
            .unwrap_or(rel);
        let rel = top;
        let rooted = rel.as_os_str().is_empty();
        let fresh: Vec<Entry> = if rooted {
            match vault::scan(&root) {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("burrow: can't scan {}: {e}", root.display());
                    return false;
                }
            }
        } else {
            let mut v = Vec::new();
            if let Some(e) = vault::entry_at(&root, rel) {
                let folder = e.kind == EntryKind::Folder;
                v.push(e);
                if folder {
                    match vault::scan_folder(&root, rel) {
                        Ok(more) => v.extend(more),
                        Err(e) => {
                            eprintln!("burrow: can't scan {}: {e}", root.join(rel).display());
                            return false;
                        }
                    }
                }
            }
            v
        };
        // NOTE-07: what waits for the trash isn't in the vault.
        let fresh: Vec<Entry> = {
            let b = self.0.borrow();
            fresh
                .into_iter()
                .filter(|e| !b.is_hidden(&e.path))
                .collect()
        };
        let is_folder = |e: &Entry| e.kind == EntryKind::Folder;
        let (added, removed, updated) = {
            let b = self.0.borrow();
            let old: HashMap<&Path, &Entry> = b
                .entries
                .iter()
                .filter(|e| rooted || e.path.starts_with(rel))
                .map(|e| (e.path.as_path(), e))
                .collect();
            let new: HashMap<&Path, &Entry> = fresh.iter().map(|e| (e.path.as_path(), e)).collect();
            let same_shape = |p: &Path| match (old.get(p), new.get(p)) {
                (Some(o), Some(n)) => is_folder(o) == is_folder(n),
                _ => false,
            };
            let removed: Vec<Entry> = old
                .iter()
                .filter(|(p, _)| !same_shape(p))
                .map(|(_, e)| (*e).clone())
                .collect();
            let added: Vec<Entry> = fresh
                .iter()
                .filter(|e| !same_shape(&e.path))
                .cloned()
                .collect();
            let updated: Vec<Entry> = fresh
                .iter()
                .filter(|e| same_shape(&e.path) && old.get(e.path.as_path()) != Some(e))
                .cloned()
                .collect();
            (added, removed, updated)
        };
        if added.is_empty() && removed.is_empty() && updated.is_empty() {
            return false;
        }
        let tree = {
            let mut b = self.0.borrow_mut();
            let gone: BTreeSet<&Path> = removed.iter().map(|e| e.path.as_path()).collect();
            b.entries.retain(|e| !gone.contains(e.path.as_path()));
            // A claimed note stays auto-titled (NOTE-03): a delete and
            // re-create from another editor, or Keep Mine after a delete, is
            // still the same open note. Only a committed title or an incoming
            // link fixes the title. Collected first: a removed folder clears
            // everything under it, in whatever order `removed` comes.
            let kept: Vec<PathBuf> = b
                .state
                .auto_titled
                .iter()
                .filter(|p| b.claims.owner(p).is_some())
                .filter(|p| gone.iter().any(|g| p.starts_with(g)))
                .cloned()
                .collect();
            for e in &removed {
                // The recent list and the rest; a window that still shows
                // the note keeps its claim until it closes the note.
                b.state.remove_path(&e.path);
                b.written.remove(&e.path);
            }
            b.state.auto_titled.extend(kept);
            for u in &updated {
                if let Some(e) = b.entries.iter_mut().find(|e| e.path == u.path) {
                    *e = u.clone();
                }
            }
            if !added.is_empty() {
                b.entries.extend(added.iter().cloned());
                vault::sort_entries(&mut b.entries);
            }
            b.tree.clone()
        };
        self.index_synced(&added, &removed);
        for e in &removed {
            tree.remove(&e.path);
        }
        // A folder is scanned by the tree, so its notes may already be in.
        for e in &added {
            tree.insert(&root, &e.path, is_folder(e));
        }
        let ids: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
        for e in removed
            .iter()
            .filter(|e| matches!(e.kind, EntryKind::Note { .. }))
        {
            for id in &ids {
                self.send(*id, WinMsg::PathRemoved(e.path.clone()));
            }
        }
        if !removed.is_empty() || !added.is_empty() {
            self.reselect_all();
        }
        !removed.is_empty() || !added.is_empty()
    }

    /// FILE-04: save the notes of `wins` (every window if `None`) and, for any
    /// that can't be saved, ask whether to leave anyway. `true` means go
    /// ahead: everything is saved, or the user discarded what couldn't be.
    /// `false` means stay: the user cancelled, or another confirmation is
    /// already open. Nothing is discarded unless every question was answered
    /// without a Cancel (a discard only marks the pane; whoever keeps it
    /// reloads it). It repeats until a whole pass asks nothing new, so edits
    /// made while a dialog was open are asked about too.
    pub async fn confirm_leave(&self, wins: Option<&[WinId]>) -> bool {
        // Quitting, switching vaults and closing the last window end the
        // process or its work: never while a move's batch is running, even
        // with nothing unsaved. (Closing another window is judged by its own
        // pane, below.) Asked again after the dialogs: a move may have
        // started in another window while one was open.
        if self.move_blocks_leaving(wins) {
            return false;
        }
        if std::mem::replace(&mut self.0.borrow_mut().confirming, true) {
            return false;
        }
        let ok = self.confirm_leave_inner(wins).await;
        self.0.borrow_mut().confirming = false;
        ok && !self.move_blocks_leaving(wins)
    }

    /// A running move refuses leaving everything (quit, a vault switch, the
    /// last window), with the busy toast in every window.
    fn move_blocks_leaving(&self, wins: Option<&[WinId]>) -> bool {
        if !self.move_running() {
            return false;
        }
        let all: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
        if wins.is_some() && all.len() > 1 {
            return false;
        }
        for id in all {
            self.send(id, WinMsg::MoveHeld);
        }
        true
    }

    async fn confirm_leave_inner(&self, wins: Option<&[WinId]>) -> bool {
        let targets: Vec<(WinId, PaneSlot, adw::ApplicationWindow)> = self
            .0
            .borrow()
            .windows
            .iter()
            .filter(|(id, _)| wins.is_none_or(|w| w.contains(id)))
            .map(|(id, e)| (*id, e.slot.clone(), e.ctl.widget().clone()))
            .collect();
        let mut discards: Vec<PaneSlot> = Vec::new();
        loop {
            let mut asked = false;
            for (win, slot, window) in &targets {
                if discards.iter().any(|d| Rc::ptr_eq(d, slot)) {
                    continue;
                }
                loop {
                    // No borrow across the await.
                    let name = {
                        let mut s = slot.borrow_mut();
                        let Some(pane) = s.as_mut() else { break };
                        pane.save(self);
                        // A move affects this note (renames it, or rewrites
                        // its links in the buffer): its window can't close
                        // until the move is done, saved or not (§20). Checked
                        // on every pass, so a move that began while a dialog
                        // was open counts too.
                        if pane.is_held() || self.save_held(pane.rel()) {
                            drop(s);
                            self.send(*win, WinMsg::MoveHeld);
                            return false;
                        }
                        if !pane.needs_decision() {
                            break;
                        }
                        pane.name()
                    };
                    asked = true;
                    self.present(*win);
                    match unsaved_changes(window, &name).await {
                        UnsavedChoice::Cancel => return false,
                        UnsavedChoice::Discard => {
                            discards.push(slot.clone());
                            break;
                        }
                        // Edits stuck behind a disk banner (VLT-08) can't be
                        // saved by trying again: the user has to choose
                        // there, so the window stays, with the banner.
                        UnsavedChoice::TryAgain if pane_is_stuck(slot) => return false,
                        UnsavedChoice::TryAgain => {}
                    }
                }
            }
            if !asked {
                break;
            }
        }
        for slot in discards {
            if let Some(pane) = slot.borrow_mut().as_mut() {
                Pane::discard(pane);
            }
        }
        true
    }

    /// A window's sidebar, for `path_renamed` and the deletion of empty
    /// notes to reach. Dropped when the window closes.
    pub fn register_sidebar(&self, win: WinId, sidebar: Sidebar) {
        self.0.borrow_mut().sidebars.insert(win, sidebar);
    }

    /// The stems of the other notes in `rel`'s folder, read from disk
    /// (NOTE-03's collision rule, NOTE-04).
    pub fn siblings(&self, rel: &Path) -> io::Result<Vec<String>> {
        self.stems_in_folder(rel.parent().unwrap_or(Path::new("")), rel.file_name())
    }

    /// `stems_in` for the vault-relative folder `dir`, without what waits
    /// for the trash: that name is free (creating it commits the trash,
    /// `commit_conflicting`).
    fn stems_in_folder(&self, dir: &Path, except: Option<&OsStr>) -> io::Result<Vec<String>> {
        let b = self.0.borrow();
        let mut stems = stems_in(&b.root.join(dir), except)?;
        // `stems_in` lists notes by stem: drop the ones whose file is pending.
        stems.retain(|s| !b.trash.hides(&dir.join(title::file_name(s))));
        Ok(stems)
    }

    /// The names (files and folders, whatever their kind) in `dir`, a
    /// vault-relative folder, read from disk: what a new folder name or a
    /// moved item's name must not match, in any case (NOTE-04, NOTE-06).
    ///
    /// NOTE-07: an item waiting to be trashed is still on disk but isn't
    /// listed: its name is free. Whatever then creates something with that
    /// name calls `commit_conflicting` first (the one rule, in `trashing`).
    pub fn entry_names(&self, dir: &Path) -> io::Result<Vec<String>> {
        let b = self.0.borrow();
        Ok(std::fs::read_dir(b.root.join(dir))?
            .filter_map(Result::ok)
            .map(|e| e.file_name())
            .filter(|n| !b.trash.hides(&dir.join(n)))
            .map(|n| n.to_string_lossy().into_owned())
            .collect())
    }

    /// NAV-02: make the folder `name` in `parent` (vault-relative; empty for
    /// the root). The tree, the scan and every window know it when this
    /// returns. Refused while a move runs (its renames could race this).
    pub fn create_folder(&self, parent: &Path, name: &str) -> Result<PathBuf, FolderError> {
        if self.move_running() {
            return Err(FolderError::Busy);
        }
        let name = name.trim();
        let taken = self.entry_names(parent).map_err(FolderError::Io)?;
        title::check_rename(name, &taken).map_err(|e| match e {
            RenameError::Taken => FolderError::Taken,
            RenameError::Invalid(_) => FolderError::Invalid,
        })?;
        let root = self.root();
        let rel = parent.join(name);
        // NOTE-07: the name is free, but a pending trash of it is still on
        // disk: it commits first.
        self.commit_conflicting(&rel).map_err(FolderError::Io)?;
        // Never `create_dir_all`: a folder made since the check is refused.
        std::fs::create_dir(root.join(&rel)).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                FolderError::Taken
            } else {
                FolderError::Io(e)
            }
        })?;
        let tree = {
            let mut b = self.0.borrow_mut();
            b.entries.push(Entry {
                path: rel.clone(),
                kind: EntryKind::Folder,
                symlink: false,
            });
            b.tree.clone()
        };
        tree.insert(&root, &rel, true);
        Ok(rel)
    }

    /// NOTE-03: the note's title still follows its first line.
    pub fn is_auto_titled(&self, rel: &Path) -> bool {
        self.0.borrow().state.auto_titled.contains(rel)
    }

    /// NOTE-03: the user committed a title, so it is fixed for good.
    pub fn fix_title(&self, rel: &Path) {
        if self.0.borrow_mut().state.auto_titled.remove(rel) {
            self.save_state();
        }
    }

    /// NOTE-02: a new, empty `Untitled.md` (unique, NOTE-03) in `folder`
    /// (vault-relative; empty for the root), auto-titled. The file exists
    /// when this returns.
    pub fn new_note(&self, folder: &Path) -> io::Result<PathBuf> {
        // §20: every mutating operation checks the running move.
        if self.move_running() {
            return Err(move_busy());
        }
        let root = self.root();
        let mut taken = self.stems_in_folder(folder, None)?;
        let rel = loop {
            let name = title::unique_name(title::UNTITLED, |n| {
                taken.iter().any(|t| t.to_lowercase() == n.to_lowercase())
            });
            let rel = folder.join(title::file_name(&name));
            // NOTE-07: creating what waits for the trash commits it first.
            self.commit_conflicting(&rel)?;
            // `create_new`: never clobbers a note made since the listing.
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(root.join(&rel))
            {
                Ok(_) => break rel,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => taken.push(name),
                Err(e) => return Err(e),
            }
        };
        self.note_created(&root, &rel, true);
        Ok(rel)
    }

    /// ED-10: a new, empty note called `title` in `folder`, which is made if
    /// it is missing (an unresolved wikilink's note), fixed from the start (NOTE-03). The title is the
    /// link's text, so it is never made unique: if the file is there
    /// already, that is `AlreadyExists` and the caller opens it. The title
    /// must be valid (`title::validate_title`).
    pub fn new_named_note(&self, folder: &Path, title: &str) -> io::Result<PathBuf> {
        // §20: every mutating operation checks the running move (its renames
        // could pass under the folders this makes).
        if self.move_running() {
            return Err(move_busy());
        }
        if title::validate_title(title).is_err() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a valid note title",
            ));
        }
        let root = self.root();
        // Folders the link's path names that aren't there yet, outermost
        // first (a link like `[[Projects/2026/Plan]]` makes both).
        let mut missing: Vec<PathBuf> = folder
            .ancestors()
            .filter(|a| !a.as_os_str().is_empty() && !root.join(a).is_dir())
            .map(Path::to_path_buf)
            .collect();
        missing.reverse();
        // §20: never in a hidden folder (`.git`, `.burrow`), which the tree
        // doesn't show (VLT-02), and a folder made follows NOTE-04's rules.
        let hidden = folder.components().any(|c| {
            !matches!(c, std::path::Component::Normal(_))
                || c.as_os_str().to_string_lossy().starts_with('.')
        });
        let bad_new = missing.iter().any(|m| {
            m.file_name()
                .and_then(OsStr::to_str)
                .is_none_or(|n| title::validate_title(n).is_err())
        });
        if hidden || bad_new {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a folder a note can be made in",
            ));
        }
        let rel = folder.join(title::file_name(title));
        // NOTE-07: creating what waits for the trash commits it first.
        self.commit_conflicting(&rel)?;
        std::fs::create_dir_all(root.join(folder))?;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(&rel))?;
        if !missing.is_empty() {
            let tree = {
                let mut b = self.0.borrow_mut();
                for f in &missing {
                    b.entries.push(Entry {
                        path: f.clone(),
                        kind: EntryKind::Folder,
                        symlink: false,
                    });
                }
                b.tree.clone()
            };
            // The first scan picks up everything below it, the note too.
            tree.insert(&root, &missing[0], true);
        }
        self.note_created(&root, &rel, false);
        Ok(rel)
    }

    /// The empty notes left during a move, now that it is done: each is
    /// deleted if it is still empty and no window has it open again.
    pub(super) fn delete_empty_later(&self) {
        let later = std::mem::take(&mut self.0.borrow_mut().empty_later);
        for rel in later {
            let open = self.0.borrow().claims.owner(&rel).is_some();
            if !open && self.is_auto_titled(&rel) {
                self.delete_empty_note(&rel);
            }
        }
    }

    /// A refusal shown in the window that has `note` open: a move is
    /// running ("Still updating links").
    pub fn say_move_held(&self, note: &Path) {
        let owner = self.0.borrow().claims.owner(note);
        if let Some(w) = owner {
            self.send(w, WinMsg::MoveHeld);
        }
    }

    /// The file `rel` was just created: the tree, the index and the state
    /// know it. `auto_titled` notes follow their first line (NOTE-03).
    fn note_created(&self, root: &Path, rel: &Path, auto_titled: bool) {
        let tree = {
            let mut b = self.0.borrow_mut();
            if auto_titled {
                b.state.auto_titled.insert(rel.to_path_buf());
            }
            b.entries.push(Entry {
                path: rel.to_path_buf(),
                kind: EntryKind::Note { large: false },
                symlink: false,
            });
            b.tree.clone()
        };
        tree.insert(root, rel, false);
        // A note that a link already names (`[[Untitled]]`) is linked to
        // from the start, so it is fixed at once (NOTE-03).
        self.index_changed(vec![IndexOp::AddFile(rel.to_path_buf())]);
        self.save_state();
    }

    /// NOTE-04: rename `from` to `new_title` in its folder. On success the
    /// whole vault knows (`path_renamed`); the note stays auto-titled unless
    /// the caller `fix_title`s it. No links are rewritten: this is the
    /// auto-title path (NOTE-03). A title the user commits goes through
    /// `rename_note_rewriting`.
    pub fn rename_note(&self, from: &Path, new_title: &str) -> Result<PathBuf, RenameFailure> {
        // §20: every mutating operation checks the running move.
        if self.move_running() {
            return Err(RenameFailure::Busy);
        }
        title::check_rename(new_title, &self.siblings(from).map_err(RenameFailure::Io)?)?;
        let ext = from.extension().map_or("md".into(), OsStr::to_string_lossy);
        let to = from.with_file_name(format!("{new_title}.{ext}"));
        if to == from {
            return Ok(to);
        }
        self.commit_conflicting(&to).map_err(RenameFailure::Io)?;
        let root = self.root();
        // Never replaces: a note made since the sibling check is refused.
        burrow_core::fs::rename_no_replace(&root.join(from), &root.join(&to)).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                RenameFailure::Taken
            } else {
                RenameFailure::Io(e)
            }
        })?;
        self.path_renamed(from, &to);
        Ok(to)
    }

    /// NOTE-04, NOTE-05: the user committed a new title: rename `from` and
    /// rewrite the links to it, as one operation (`move_item`). Auto-title
    /// renames never come here (NOTE-03): they use `rename_note`. A refusal
    /// comes back at once; otherwise `done` gets the new path and the
    /// outcome once the worker is finished.
    pub fn rename_note_rewriting(
        &self,
        from: &Path,
        new_title: &str,
        done: impl FnOnce(Result<(PathBuf, MoveOutcome), RenameFailure>) + 'static,
    ) -> Result<(), RenameFailure> {
        title::check_rename(new_title, &self.siblings(from).map_err(RenameFailure::Io)?)?;
        let ext = from.extension().map_or("md".into(), OsStr::to_string_lossy);
        let to = from.with_file_name(format!("{new_title}.{ext}"));
        if to == from {
            let none = MoveOutcome {
                updated: 0,
                skipped: 0,
                missed: 0,
                undo: None,
            };
            done(Ok((to, none)));
            return Ok(());
        }
        let target = to.clone();
        self.move_item(from, &to, move |r| {
            done(r.map(|o| (target, o)).map_err(RenameFailure::from))
        })?;
        Ok(())
    }

    /// The one place a path change goes through (a rename here, an outside
    /// one in Task 11): `from` (a note or a folder) is now `to`, and the file
    /// is already there. The tree is renamed once; every sidebar's open
    /// folders follow it (G15), as do `state.json`, the claims and the
    /// scan; every window is told, to move its note and its history.
    pub fn path_renamed(&self, from: &Path, to: &Path) {
        self.move_paths(from, to);
        // A link that now resolves to a moved auto-titled note fixes it.
        self.check_fixes(&[], &[to.to_path_buf()]);
        self.send_all(|| WinMsg::PathRenamed {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
        });
        self.save_state();
    }

    /// Several renames that happened at once (a swap, a chain): every `from`
    /// leaves first, through a temporary name, so none steps on another. The
    /// windows get the final mapping once, to apply simultaneously
    /// (`watch::remap`), so none ever sees a temporary name.
    fn path_renamed_all(&self, pairs: &[(PathBuf, PathBuf)]) {
        let tmp = |i: usize| PathBuf::from(format!(".burrow-moving-{i}"));
        for (i, (from, _)) in pairs.iter().enumerate() {
            self.move_paths(from, &tmp(i));
        }
        for (i, (_, to)) in pairs.iter().enumerate() {
            self.move_paths(&tmp(i), to);
        }
        let arrived: Vec<PathBuf> = pairs.iter().map(|(_, t)| t.clone()).collect();
        self.check_fixes(&[], &arrived);
        self.send_all(|| WinMsg::PathsRenamed(pairs.to_vec()));
        self.save_state();
    }

    fn send_all(&self, msg: impl Fn() -> WinMsg) {
        let ids: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
        for id in ids {
            self.send(id, msg());
        }
    }

    /// `path_renamed` without telling the windows or writing `state.json`.
    fn move_paths(&self, from: &Path, to: &Path) {
        let (tree, sidebars) = {
            let b = self.0.borrow();
            (
                b.tree.clone(),
                b.sidebars.values().cloned().collect::<Vec<_>>(),
            )
        };
        {
            let mut b = self.0.borrow_mut();
            b.rename_gen += 1;
            let gen_ = b.rename_gen;
            b.renames
                .push_back((gen_, from.to_path_buf(), to.to_path_buf()));
            if b.renames.len() > 256 {
                b.renames.pop_front();
            }
        }
        // Before the tree moves: collapsing rows must not forget these.
        for s in &sidebars {
            s.remap_expanded(from, to);
        }
        tree.rename(from, to);
        self.push_index_ops(&[IndexOp::Rename(from.to_path_buf(), to.to_path_buf())]);
        {
            let mut b = self.0.borrow_mut();
            b.state.rename_path(from, to);
            for e in &mut b.entries {
                if let Some(p) = vault::reprefix(&e.path, from, to) {
                    e.path = p;
                }
            }
            vault::sort_entries(&mut b.entries);
            b.claims.renamed(from, to);
            // NOTE-07: a pending trash under a renamed folder follows it.
            b.trash.remap(from, to);
            for p in &mut b.empty_later {
                if let Some(n) = vault::reprefix(p, from, to) {
                    *p = n;
                }
            }
            for m in &mut b.trash_meta {
                m.remap(from, to);
            }
            let written = std::mem::take(&mut b.written);
            b.written = written
                .into_iter()
                .map(|(p, h)| (vault::reprefix(&p, from, to).unwrap_or(p), h))
                .collect();
        }
        for s in &sidebars {
            s.reapply_expanded();
        }
        self.reselect_all();
    }

    /// Every sidebar selects its window's note again (a row moved or went).
    fn reselect_all(&self) {
        let sel: Vec<(Sidebar, Option<PathBuf>)> = {
            let b = self.0.borrow();
            b.sidebars
                .iter()
                .map(|(id, s)| (s.clone(), b.claims.0.get(id).cloned()))
                .collect()
        };
        for (s, note) in sel {
            s.select(note.as_deref());
        }
    }

    /// NOTE-03 empty notes: delete `rel` outright (`remove_file`, never the
    /// trash) if the file holds nothing, and forget it: tree, scan, recent
    /// list, claims, every window's history. A file that holds anything (a
    /// save failed and it isn't what the pane shows) is left alone. True if
    /// it was deleted.
    pub fn delete_empty_note(&self, rel: &Path) -> bool {
        // §20: never while a move's renames run. It waits for the move
        // (`release_move`), and follows it if the move renames it.
        if self.move_running() {
            self.0.borrow_mut().empty_later.push(rel.to_path_buf());
            return false;
        }
        let root = self.root();
        let full = root.join(rel);
        // Read and remove back to back. A write between the two (another
        // program, since Burrow's own save is on this thread) could still
        // be lost; the window is microseconds, and the file was empty a
        // moment ago.
        match std::fs::read(&full) {
            Ok(bytes) => {
                if !String::from_utf8(bytes).is_ok_and(|t| title::is_empty_note(&t)) {
                    return false;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return false,
        }
        if let Err(e) = std::fs::remove_file(&full)
            && e.kind() != io::ErrorKind::NotFound
        {
            eprintln!("burrow: can't delete {}: {e}", full.display());
            return false;
        }
        let tree = {
            let mut b = self.0.borrow_mut();
            b.state.remove_path(rel);
            b.entries.retain(|e| e.path != rel);
            b.claims.removed(rel);
            b.written.remove(rel);
            b.tree.clone()
        };
        tree.remove(rel);
        self.push_index_ops(&[IndexOp::Remove(rel.to_path_buf())]);
        self.reselect_all();
        let ids: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
        for id in ids {
            self.send(id, WinMsg::PathRemoved(rel.to_path_buf()));
        }
        self.save_state();
        true
    }

    /// A note was shown in a window (the recent list, VLT-04's "most recent
    /// note").
    pub fn note_viewed(&self, note: &Path) {
        self.0.borrow_mut().state.touch_recent(note);
    }

    /// Write `.burrow/state.json` now: the windows open and the ones that
    /// closed during this quit.
    pub fn save_state(&self) {
        // Widgets first, with no borrow held.
        let live: Vec<(WinId, adw::ApplicationWindow)> = self
            .0
            .borrow()
            .windows
            .iter()
            .map(|(id, e)| (*id, e.ctl.widget().clone()))
            .collect();
        let sizes: HashMap<WinId, (i32, i32)> =
            live.iter().map(|(id, w)| (*id, live_size(w))).collect();
        let mut b = self.0.borrow_mut();
        let mut windows: Vec<(WinId, WindowState)> = b
            .windows
            .iter()
            .map(|(id, e)| {
                let size = sizes.get(id).copied().unwrap_or(e.size);
                let ws = WindowState {
                    note: b.claims.0.get(id).cloned(),
                    width: size.0,
                    height: size.1,
                    sidebar_shown: e.sidebar_shown,
                };
                (*id, ws)
            })
            .collect();
        windows.extend(b.departed.iter().cloned());
        windows.sort_by_key(|(id, _)| *id);
        b.state.windows = windows.into_iter().map(|(_, ws)| ws).collect();
        if let Err(e) = state::save_state(&b.root, &b.state) {
            eprintln!(
                "burrow: can't write {}/.burrow/state.json: {e}",
                b.root.display()
            );
        }
    }
}

#[cfg(test)]
mod tests_support {
    use super::*;

    pub(super) fn vault_in(dir: &Path) -> Vault {
        Vault::open(dir.to_path_buf(), crate::settings::in_memory()).unwrap()
    }

    pub(super) fn write(dir: &Path, rel: &str, text: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    /// Stand in for the worker: the index of what is on disk now, delivered
    /// as the build in flight.
    pub(super) fn finish_build(v: &Vault) {
        let files: Vec<PathBuf> = vault::scan(&v.root())
            .unwrap()
            .into_iter()
            .filter(|e| e.kind != EntryKind::Folder)
            .map(|e| e.path)
            .collect();
        finish_build_of(v, &files);
    }

    /// `finish_build` for a file list taken earlier than the disk is now.
    pub(super) fn finish_build_of(v: &Vault, files: &[PathBuf]) {
        let build = v.0.borrow().index.current();
        let ix = Index::build(&v.root(), files);
        let auto = v.0.borrow().state.auto_titled.clone();
        let fixes = vix::fixed_by_links(&ix, &auto);
        v.index_msg(IndexMsg::Built {
            build,
            result: Some(Box::new((ix, fixes, Duration::ZERO))),
        });
    }

    pub(super) fn links_of(v: &Vault, rel: &str) -> Vec<String> {
        v.with_index(|ix| {
            ix.note(Path::new(rel))
                .map(|n| n.links.iter().map(|l| l.target.clone()).collect())
                .unwrap_or_default()
        })
        .unwrap()
    }

    pub(super) fn sent(v: &Vault) -> Vec<(WinId, String)> {
        std::mem::take(&mut v.0.borrow_mut().sent)
    }

    pub(super) fn present(path: &str, is_dir: bool) -> Change {
        Change::Present {
            path: path.into(),
            is_dir,
        }
    }

    pub(super) fn note_paths(v: &Vault) -> Vec<String> {
        v.notes()
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    }

    pub(super) fn backlinked(v: &Vault, rel: &str) -> bool {
        v.with_index(|ix| ix.has_backlinks(Path::new(rel))).unwrap()
    }

    /// Stands in for the search worker's thread: the jobs wait in `jobs`
    /// until `pump` runs them through a real `Worker`.
    pub(super) struct Searcher {
        jobs: std::sync::mpsc::Receiver<Job>,
        worker: crate::app::search_service::Worker,
    }

    impl Searcher {
        /// Run everything queued as one batch; the replies are not given
        /// to the vault yet.
        pub(super) fn run(&mut self) -> Vec<Reply> {
            let batch: Vec<Job> = self.jobs.try_iter().collect();
            if batch.is_empty() {
                return Vec::new();
            }
            self.worker.run(batch)
        }

        /// Run everything queued and hand the replies to the vault, until
        /// nothing more is queued (a fill's replies can queue reads).
        pub(super) fn pump(&mut self, v: &Vault) {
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
    pub(super) fn start_search(v: &Vault) -> Searcher {
        let (s, jobs) = SearchService::detached();
        v.0.borrow_mut().search = Some(s);
        v.begin_fill();
        Searcher {
            jobs,
            worker: Default::default(),
        }
    }

    /// The `Found` messages sent since the last call: `(window, what)`,
    /// where what is `"indexing <gen>"`, `"search <gen>: <paths>"` or
    /// `"tagged <gen>: <path:title:lines>"`.
    pub(super) fn found(v: &Vault) -> Vec<(u32, String)> {
        let found = std::mem::take(&mut v.0.borrow_mut().found);
        found
            .into_iter()
            .map(|(w, f)| {
                let what = match f {
                    Found::Indexing { generation } => format!("indexing {generation}"),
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
}

#[cfg(test)]
mod tests {
    use super::tests_support::*;
    use super::*;

    /// The tree's top-level names (the sidebar's first level).
    use burrow_core::frontmatter::PropType;

    fn top_names(v: &Vault) -> Vec<String> {
        let root = v.tree().root().clone();
        (0..root.n_items())
            .map(|i| {
                root.item(i)
                    .and_downcast::<crate::app::sidebar::SidebarItem>()
                    .unwrap()
                    .name()
            })
            .collect()
    }

    #[test]
    fn unchanged_vault_settings_write_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        v.set_settings(v.settings()).unwrap();
        assert!(!dir.path().join(".burrow/settings.json").exists());
    }

    #[test]
    fn vault_settings_are_saved_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        let mut s = v.settings();
        s.new_notes_in = state::NewNotesIn::VaultRoot;
        s.attachment_folder = "Media/img".into();
        s.use_obsidian_property_types = false;
        v.set_settings(s.clone()).unwrap();
        assert_eq!(v.settings(), s);
        assert_eq!(state::load_settings(dir.path()), s);
        assert_eq!(vault_in(dir.path()).settings(), s);
    }

    #[test]
    fn a_new_attachment_folder_moves_nothing_and_shows_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "attachments/pic.png", "png");
        write(dir.path(), "Media/x.png", "png");
        write(dir.path(), "a.md", "a");
        let v = vault_in(dir.path());
        assert_eq!(top_names(&v), ["Media", "a"]);
        let mut s = v.settings();
        s.attachment_folder = "Media".into();
        v.set_settings(s).unwrap();
        // The old folder is an ordinary folder now; the new one is left out.
        assert_eq!(top_names(&v), ["attachments", "a"]);
        assert!(dir.path().join("attachments/pic.png").is_file());
    }

    #[test]
    fn obsidian_property_types_follow_the_setting() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            ".obsidian/types.json",
            r#"{"types": {"due": "date"}}"#,
        );
        write(
            dir.path(),
            ".burrow/types.json",
            r#"{"types": {"due": "text"}}"#,
        );
        let v = vault_in(dir.path());
        assert_eq!(v.property_type("due"), Some(PropType::Date));
        let mut s = v.settings();
        s.use_obsidian_property_types = false;
        v.set_settings(s.clone()).unwrap();
        assert_eq!(v.property_type("due"), Some(PropType::Text));
        // Stored types go to Burrow's own file now.
        v.set_property_type("size", PropType::Number).unwrap();
        let burrow = std::fs::read_to_string(dir.path().join(".burrow/types.json")).unwrap();
        assert!(burrow.contains("\"size\""), "{burrow}");
        let obsidian = std::fs::read_to_string(dir.path().join(".obsidian/types.json")).unwrap();
        assert!(!obsidian.contains("size"), "{obsidian}");
        // Reopened, the vault reads the file the setting names.
        assert_eq!(
            vault_in(dir.path()).property_type("due"),
            Some(PropType::Text)
        );
        s.use_obsidian_property_types = true;
        v.set_settings(s).unwrap();
        assert_eq!(v.property_type("due"), Some(PropType::Date));
    }

    #[test]
    fn claims_are_one_per_note() {
        let mut c = Claims::default();
        let (a, b) = (WinId(1), WinId(2));
        assert_eq!(c.claim(a, Path::new("x.md")), Ok(()));
        // The owner can claim again; another window is told who has it.
        assert_eq!(c.claim(a, Path::new("x.md")), Ok(()));
        assert_eq!(c.claim(b, Path::new("x.md")), Err(a));
        assert_eq!(c.claim(b, Path::new("y.md")), Ok(()));
        // A window holds one note: claiming another gives up the first.
        assert_eq!(c.claim(a, Path::new("z.md")), Ok(()));
        assert_eq!(c.owner(Path::new("x.md")), None);
        c.release(a);
        assert_eq!(c.owner(Path::new("z.md")), None);
        assert_eq!(c.claim(b, Path::new("z.md")), Ok(()));
    }

    #[test]
    fn stored_sizes_are_clamped() {
        let small = WindowState {
            width: 10,
            height: -5,
            ..WindowState::default()
        };
        assert_eq!(restored_size(&small), (360, 360));
        let ok = WindowState {
            width: 1000,
            height: 400,
            ..WindowState::default()
        };
        assert_eq!(restored_size(&ok), (1000, 400));
    }

    #[test]
    fn opens_and_names_a_vault() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("Sub")).unwrap();
        std::fs::write(dir.path().join("Sub/b.md"), "b").unwrap();
        std::fs::write(dir.path().join("a.md"), "a").unwrap();
        std::fs::write(dir.path().join("pic.png"), "x").unwrap();
        let v = vault_in(dir.path());
        assert_eq!(v.root(), dir.path());
        assert_eq!(v.name(), dir.path().file_name().unwrap().to_string_lossy());
        let mut notes = v.notes();
        notes.sort();
        assert_eq!(notes, [PathBuf::from("Sub/b.md"), PathBuf::from("a.md")]);
        assert!(Vault::open(dir.path().join("missing"), crate::settings::in_memory()).is_err());
    }

    #[test]
    fn new_window_note_is_the_latest_viewed_one_that_isnt_open() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["a.md", "b.md", "c.md"] {
            std::fs::write(dir.path().join(n), n).unwrap();
        }
        let v = vault_in(dir.path());
        assert_eq!(v.recent_unopened(), None);
        for n in ["a.md", "b.md", "c.md", "gone.md"] {
            v.note_viewed(Path::new(n));
        }
        // gone.md is newest but missing from disk.
        assert_eq!(v.recent_unopened(), Some(PathBuf::from("c.md")));
        v.claim(WinId(1), Path::new("c.md")).unwrap();
        assert_eq!(v.recent_unopened(), Some(PathBuf::from("b.md")));
        v.claim(WinId(2), Path::new("b.md")).unwrap();
        v.claim(WinId(3), Path::new("a.md")).unwrap();
        assert_eq!(v.recent_unopened(), None);
        v.release(WinId(1));
        assert_eq!(v.recent_unopened(), Some(PathBuf::from("c.md")));
    }

    #[test]
    fn recent_lists_the_viewed_notes_that_still_exist() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["a.md", "b.md", "c.md"] {
            std::fs::write(dir.path().join(n), n).unwrap();
        }
        let v = vault_in(dir.path());
        assert!(v.recent().is_empty());
        for n in ["a.md", "gone.md", "b.md", "c.md", "a.md"] {
            v.note_viewed(Path::new(n));
        }
        // Newest first; a note open in a window still counts (the switcher
        // leaves out only its own window's note).
        v.claim(WinId(1), Path::new("c.md")).unwrap();
        assert_eq!(
            v.recent(),
            [PathBuf::from("a.md"), "c.md".into(), "b.md".into()]
        );
    }

    #[test]
    fn written_hashes_are_remembered_per_note() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        let h = burrow_core::fs::content_hash(b"x");
        assert_eq!(v.last_written(Path::new("a.md")), None);
        v.note_written(Path::new("a.md"), h);
        assert_eq!(v.last_written(Path::new("a.md")), Some(h));
        assert_eq!(v.last_written(Path::new("b.md")), None);
        let h2 = burrow_core::fs::content_hash(b"y");
        v.note_written(Path::new("a.md"), h2);
        assert_eq!(v.last_written(Path::new("a.md")), Some(h2));
    }

    #[test]
    fn state_json_holds_open_and_departed_windows_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        v.note_viewed(Path::new("a.md"));
        {
            let mut b = v.0.borrow_mut();
            let ws = |n: &str, w| WindowState {
                note: Some(PathBuf::from(n)),
                width: w,
                height: 500,
                sidebar_shown: w != 700,
            };
            b.departed.push((WinId(2), ws("b.md", 700)));
            b.departed.push((WinId(1), ws("a.md", 900)));
        }
        v.save_state();
        let s = state::load_state(dir.path());
        assert_eq!(s.windows.len(), 2);
        assert_eq!(s.windows[0].note, Some(PathBuf::from("a.md")));
        assert_eq!(s.windows[1].width, 700);
        assert!(!s.windows[1].sidebar_shown);
        assert_eq!(s.recent, [PathBuf::from("a.md")]);
    }

    #[test]
    fn claims_and_moves_follow_a_rename() {
        let mut c = Claims::default();
        c.claim(WinId(1), Path::new("A/x.md")).unwrap();
        c.claim(WinId(2), Path::new("AB/y.md")).unwrap();
        c.renamed(Path::new("A"), Path::new("Z/Q"));
        assert_eq!(c.owner(Path::new("Z/Q/x.md")), Some(WinId(1)));
        assert_eq!(c.owner(Path::new("AB/y.md")), Some(WinId(2)));
        c.removed(Path::new("AB/y.md"));
        assert_eq!(c.owner(Path::new("AB/y.md")), None);
        assert_eq!(
            vault::reprefix(Path::new("a/b.md"), Path::new("a"), Path::new("c")),
            Some(PathBuf::from("c/b.md"))
        );
    }

    #[test]
    fn a_new_note_is_untitled_unique_and_auto_titled() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Sub/Untitled.md", "x");
        let v = vault_in(dir.path());
        let a = v.new_note(Path::new("")).unwrap();
        assert_eq!(a, Path::new("Untitled.md"));
        assert_eq!(std::fs::read(dir.path().join(&a)).unwrap(), b"");
        assert!(v.is_auto_titled(&a));
        // Case-insensitive collision, in the folder asked for.
        write(dir.path(), "untitled 2.md", "");
        let b = v.new_note(Path::new("")).unwrap();
        assert_eq!(b, Path::new("Untitled 3.md"));
        let c = v.new_note(Path::new("Sub")).unwrap();
        assert_eq!(c, Path::new("Sub/Untitled 2.md"));
        assert!(v.tree().contains(&c));
        assert!(v.notes().contains(&c));
        // It is in state.json.
        assert!(state::load_state(dir.path()).auto_titled.contains(&c));
        // A folder that isn't there: an error, nothing made.
        assert!(v.new_note(Path::new("Nope")).is_err());
    }

    #[test]
    fn a_named_note_is_fixed_exact_and_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Sub/Taken.md", "mine");
        let v = vault_in(dir.path());
        let n = v.new_named_note(Path::new("Sub"), "Router manual").unwrap();
        assert_eq!(n, Path::new("Sub/Router manual.md"));
        assert_eq!(std::fs::read(dir.path().join(&n)).unwrap(), b"");
        // Fixed from the start (NOTE-03), and known to the tree and state.
        assert!(!v.is_auto_titled(&n));
        assert!(!state::load_state(dir.path()).auto_titled.contains(&n));
        assert!(v.tree().contains(&n));
        assert!(v.notes().contains(&n));
        // The title is the link's text: never made unique, never overwritten.
        let e = v.new_named_note(Path::new("Sub"), "Taken").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(
            std::fs::read(dir.path().join("Sub/Taken.md")).unwrap(),
            b"mine"
        );
        // A title that can't be a file name makes nothing.
        for bad in ["", "a:b", ".hidden", "x."] {
            assert!(v.new_named_note(Path::new(""), bad).is_err(), "{bad:?}");
        }
        assert_eq!(v.notes().len(), 2);
    }

    #[test]
    fn a_named_note_makes_the_folders_its_path_names() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Projects/Old.md", "x");
        let v = vault_in(dir.path());
        let n = v
            .new_named_note(Path::new("Projects/2026/Q1"), "Plan")
            .unwrap();
        assert_eq!(n, Path::new("Projects/2026/Q1/Plan.md"));
        assert!(dir.path().join(&n).is_file());
        assert!(v.tree().contains(&n));
        assert!(v.tree().contains(Path::new("Projects/2026")));
        assert!(v.tree().contains(Path::new("Projects/2026/Q1")));
        assert!(v.notes().contains(&n));
        // A bad title makes no folders.
        assert!(v.new_named_note(Path::new("Z/Y"), "a:b").is_err());
        // Nor does a hidden folder, there or not (§20), or a bad new one.
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        for f in [".git", ".burrow", "Projects/.hidden", "Bad:/X", "../Out"] {
            let e = v.new_named_note(Path::new(f), "Plan").unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{f}");
        }
        assert!(!dir.path().join(".git/Plan.md").exists());
        assert!(!dir.path().join(".burrow/Plan.md").exists());
        assert!(!dir.path().join("Projects/.hidden").exists());
        assert!(!dir.path().join("Bad:").exists());
        assert!(!dir.path().join("Z").exists());
    }

    #[test]
    fn rename_moves_the_file_and_everything_that_names_it() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "body");
        write(dir.path(), "Plan.md", "p");
        let v = vault_in(dir.path());
        v.note_viewed(Path::new("a.md"));
        v.claim(WinId(1), Path::new("a.md")).unwrap();
        v.0.borrow_mut().state.auto_titled.insert("a.md".into());
        // Refused: invalid, taken (any case), and nothing moved.
        assert!(matches!(
            v.rename_note(Path::new("a.md"), "a/b"),
            Err(RenameFailure::Invalid(_))
        ));
        assert!(matches!(
            v.rename_note(Path::new("a.md"), "plan"),
            Err(RenameFailure::Taken)
        ));
        assert!(dir.path().join("a.md").exists());
        // Renamed.
        let to = v.rename_note(Path::new("a.md"), "Fresh").unwrap();
        assert_eq!(to, Path::new("Fresh.md"));
        assert_eq!(std::fs::read(dir.path().join("Fresh.md")).unwrap(), b"body");
        assert!(!dir.path().join("a.md").exists());
        assert!(v.tree().contains(&to) && !v.tree().contains(Path::new("a.md")));
        assert!(v.notes().contains(&to));
        assert_eq!(v.0.borrow().claims.owner(&to), Some(WinId(1)));
        let st = state::load_state(dir.path());
        assert_eq!(st.recent, [PathBuf::from("Fresh.md")]);
        assert!(st.auto_titled.contains(Path::new("Fresh.md")));
        // A case-only rename of itself is fine.
        assert_eq!(v.rename_note(&to, "fresh").unwrap(), Path::new("fresh.md"));
        // Same name: nothing to do.
        assert_eq!(
            v.rename_note(Path::new("fresh.md"), "fresh").unwrap(),
            Path::new("fresh.md")
        );
    }

    #[test]
    fn a_committed_title_is_fixed() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        let n = v.new_note(Path::new("")).unwrap();
        v.fix_title(&n);
        assert!(!v.is_auto_titled(&n));
        assert!(state::load_state(dir.path()).auto_titled.is_empty());
    }

    #[test]
    fn only_an_empty_file_is_deleted_and_it_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "full.md", "text");
        write(dir.path(), "front.md", "---\na: 1\n---\n");
        let v = vault_in(dir.path());
        let n = v.new_note(Path::new("")).unwrap();
        v.note_viewed(&n);
        v.claim(WinId(1), &n).unwrap();
        assert!(v.delete_empty_note(&n));
        assert!(!dir.path().join(&n).exists());
        assert!(!v.tree().contains(&n));
        assert!(!v.notes().contains(&n));
        assert_eq!(v.0.borrow().claims.owner(&n), None);
        let st = state::load_state(dir.path());
        assert!(st.recent.is_empty() && st.auto_titled.is_empty());
        // Whitespace only counts as empty; anything else stays.
        write(dir.path(), "blank.md", " \n\n");
        assert!(v.delete_empty_note(Path::new("blank.md")));
        assert!(!v.delete_empty_note(Path::new("full.md")));
        assert!(!v.delete_empty_note(Path::new("front.md")));
        assert!(dir.path().join("full.md").exists() && dir.path().join("front.md").exists());
    }

    #[test]
    fn a_folder_rename_moves_every_set_that_names_it() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "A/B/n.md", "n");
        write(dir.path(), "A/m.md", "m");
        write(dir.path(), "AB/k.md", "k");
        let v = vault_in(dir.path());
        {
            let mut b = v.0.borrow_mut();
            b.state.expanded = ["A".into(), "A/B".into(), "AB".into()].into();
            b.state.auto_titled = ["A/m.md".into(), "AB/k.md".into()].into();
        }
        v.note_viewed(Path::new("A/B/n.md"));
        v.claim(WinId(1), Path::new("A/B/n.md")).unwrap();
        std::fs::rename(dir.path().join("A"), dir.path().join("Z")).unwrap();
        v.path_renamed(Path::new("A"), Path::new("Z"));
        let st = state::load_state(dir.path());
        let want = |l: &[&str]| l.iter().map(PathBuf::from).collect::<BTreeSet<_>>();
        assert_eq!(st.expanded, want(&["Z", "Z/B", "AB"]));
        assert_eq!(st.auto_titled, want(&["Z/m.md", "AB/k.md"]));
        assert_eq!(st.recent, [PathBuf::from("Z/B/n.md")]);
        assert_eq!(
            v.0.borrow().claims.owner(Path::new("Z/B/n.md")),
            Some(WinId(1))
        );
        assert!(v.tree().contains(Path::new("Z/B/n.md")));
        assert!(!v.tree().contains(Path::new("A/m.md")));
        assert!(v.notes().contains(&PathBuf::from("Z/m.md")));
    }

    #[test]
    fn an_unreadable_folder_refuses_instead_of_guessing() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        assert!(v.siblings(Path::new("Gone/x.md")).is_err());
        assert!(matches!(
            v.rename_note(Path::new("Gone/x.md"), "y"),
            Err(RenameFailure::Io(_))
        ));
    }

    // VLT-08: `apply`, driven with the changes the watcher would report.

    #[test]
    fn outside_additions_reach_the_tree_and_has_notes() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        assert!(!v.has_notes());
        write(dir.path(), "new.md", "x");
        write(dir.path(), "pic.png", "x");
        v.apply(vec![present("new.md", false), present("pic.png", false)]);
        assert!(v.has_notes());
        assert_eq!(note_paths(&v), ["new.md"]);
        assert!(v.tree().contains(Path::new("new.md")));
        // Images are known to the index, not the tree.
        assert!(!v.tree().contains(Path::new("pic.png")));
        assert!(v.knows(Path::new("pic.png")));
        // The same event again changes nothing.
        v.apply(vec![present("new.md", false)]);
        assert_eq!(note_paths(&v), ["new.md"]);
    }

    #[test]
    fn mkdir_p_with_a_file_is_found_through_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        // The watcher reports only `a` (a Present folder), never the file.
        write(dir.path(), "a/b/c/d.md", "x");
        v.apply(vec![present("a", true)]);
        assert_eq!(note_paths(&v), ["a/b/c/d.md"]);
        assert!(v.tree().contains(Path::new("a/b/c/d.md")));
        // A file reported under a folder the vault doesn't know yet.
        write(dir.path(), "p/q/e.md", "x");
        v.apply(vec![present("p/q/e.md", false)]);
        assert!(v.tree().contains(Path::new("p/q/e.md")));
    }

    #[test]
    fn outside_removals_leave_everything() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "x");
        write(dir.path(), "F/b.md", "x");
        let v = vault_in(dir.path());
        v.note_viewed(Path::new("a.md"));
        v.note_viewed(Path::new("F/b.md"));
        v.note_written(Path::new("a.md"), content_hash(b"x"));
        std::fs::remove_file(dir.path().join("a.md")).unwrap();
        std::fs::remove_dir_all(dir.path().join("F")).unwrap();
        v.apply(vec![
            Change::Removed("a.md".into()),
            Change::Removed("F".into()),
        ]);
        assert!(!v.has_notes());
        assert!(!v.tree().contains(Path::new("a.md")));
        assert!(!v.tree().contains(Path::new("F/b.md")));
        assert!(v.0.borrow().state.recent.is_empty());
        assert_eq!(v.last_written(Path::new("a.md")), None);
        // Gone and back in one batch: it is there.
        write(dir.path(), "a.md", "y");
        v.apply(vec![Change::Removed("a.md".into()), present("a.md", false)]);
        assert_eq!(note_paths(&v), ["a.md"]);
    }

    #[test]
    fn an_outside_delete_keeps_a_claimed_note_auto_titled() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "x");
        write(dir.path(), "b.md", "x");
        let v = vault_in(dir.path());
        v.claim(WinId(1), Path::new("a.md")).unwrap();
        for n in ["a.md", "b.md"] {
            v.0.borrow_mut().state.auto_titled.insert(n.into());
        }
        std::fs::remove_file(dir.path().join("a.md")).unwrap();
        std::fs::remove_file(dir.path().join("b.md")).unwrap();
        v.apply(vec![
            Change::Removed("a.md".into()),
            Change::Removed("b.md".into()),
        ]);
        assert!(v.is_auto_titled(Path::new("a.md")));
        assert!(!v.is_auto_titled(Path::new("b.md")));
    }

    #[test]
    fn an_outside_folder_delete_keeps_a_claimed_note_auto_titled() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("F")).unwrap();
        write(dir.path(), "F/a.md", "x");
        let v = vault_in(dir.path());
        v.claim(WinId(1), Path::new("F/a.md")).unwrap();
        v.0.borrow_mut().state.auto_titled.insert("F/a.md".into());
        std::fs::remove_dir_all(dir.path().join("F")).unwrap();
        // Either order: the folder's removal must not undo the note's.
        v.apply(vec![
            Change::Removed("F/a.md".into()),
            Change::Removed("F".into()),
        ]);
        assert!(v.is_auto_titled(Path::new("F/a.md")));
    }

    #[test]
    fn outside_renames_follow_and_never_repeat_burrows_own() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "x");
        write(dir.path(), "F/n.md", "x");
        let v = vault_in(dir.path());
        v.claim(WinId(1), Path::new("a.md")).unwrap();
        std::fs::rename(dir.path().join("a.md"), dir.path().join("b.md")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "a.md".into(),
            to: "b.md".into(),
        }]);
        assert_eq!(v.0.borrow().claims.owner(Path::new("b.md")), Some(WinId(1)));
        assert!(v.tree().contains(Path::new("b.md")));
        assert!(!v.tree().contains(Path::new("a.md")));
        // A folder, with what is in it.
        std::fs::rename(dir.path().join("F"), dir.path().join("G")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "F".into(),
            to: "G".into(),
        }]);
        assert!(v.tree().contains(Path::new("G/n.md")));
        assert_eq!(note_paths(&v), ["G/n.md", "b.md"]);
        // Burrow's own rename was applied when it was made; the watcher's
        // report of it afterwards changes nothing.
        let to = v.rename_note(Path::new("b.md"), "c").unwrap();
        assert_eq!(to, Path::new("c.md"));
        v.apply(vec![Change::Renamed {
            from: "b.md".into(),
            to: "c.md".into(),
        }]);
        assert_eq!(note_paths(&v), ["G/n.md", "c.md"]);
        assert_eq!(v.0.borrow().claims.owner(Path::new("c.md")), Some(WinId(1)));
    }

    #[test]
    fn a_swap_in_one_batch_is_simultaneous() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "A");
        write(dir.path(), "b.md", "B");
        let v = vault_in(dir.path());
        v.claim(WinId(1), Path::new("a.md")).unwrap();
        v.claim(WinId(2), Path::new("b.md")).unwrap();
        v.note_viewed(Path::new("a.md"));
        let (a, b, t) = (
            dir.path().join("a.md"),
            dir.path().join("b.md"),
            dir.path().join("t"),
        );
        std::fs::rename(&a, &t).unwrap();
        std::fs::rename(&b, &a).unwrap();
        std::fs::rename(&t, &b).unwrap();
        v.apply(vec![
            Change::Renamed {
                from: "a.md".into(),
                to: "b.md".into(),
            },
            Change::Renamed {
                from: "b.md".into(),
                to: "a.md".into(),
            },
        ]);
        let c = v.0.borrow();
        assert_eq!(c.claims.owner(Path::new("b.md")), Some(WinId(1)));
        assert_eq!(c.claims.owner(Path::new("a.md")), Some(WinId(2)));
        assert_eq!(c.state.recent, [PathBuf::from("b.md")]);
        drop(c);
        assert_eq!(note_paths(&v), ["a.md", "b.md"]);
        assert!(v.tree().contains(Path::new("a.md")) && v.tree().contains(Path::new("b.md")));
    }

    #[test]
    fn a_rename_over_a_note_is_a_removal_and_a_change() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "A");
        write(dir.path(), "b.md", "B");
        let v = vault_in(dir.path());
        std::fs::rename(dir.path().join("a.md"), dir.path().join("b.md")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "a.md".into(),
            to: "b.md".into(),
        }]);
        assert_eq!(note_paths(&v), ["b.md"]);
        assert_eq!(v.0.borrow().entries.len(), 1);
    }

    #[test]
    fn a_rename_that_left_its_target_rescans() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "A");
        let v = vault_in(dir.path());
        // Moved on again before the batch ended: only c.md is there.
        std::fs::rename(dir.path().join("a.md"), dir.path().join("c.md")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "a.md".into(),
            to: "b.md".into(),
        }]);
        assert_eq!(note_paths(&v), ["c.md"]);
    }

    #[test]
    fn own_writes_are_told_from_outside_ones_by_hash() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "mine");
        let v = vault_in(dir.path());
        let a = Path::new("a.md");
        assert!(v.is_outside_write(a), "never written by Burrow");
        v.note_written(a, content_hash(b"mine"));
        assert!(!v.is_outside_write(a), "the file is what Burrow wrote");
        assert!(!v.is_outside_write(a), "and still is, however often asked");
        write(dir.path(), "a.md", "theirs");
        assert!(v.is_outside_write(a));
        // The record went with it: the old text coming back is outside too.
        write(dir.path(), "a.md", "mine");
        assert!(v.is_outside_write(a));
        // Gone is not a change of content.
        std::fs::remove_file(dir.path().join(a)).unwrap();
        assert!(!v.is_outside_write(a));
    }

    #[test]
    fn a_rename_onto_an_open_note_tells_its_window() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "open.md", "mine");
        write(dir.path(), "other.md", "theirs");
        let v = vault_in(dir.path());
        v.claim(WinId(1), Path::new("open.md")).unwrap();
        v.claim(WinId(2), Path::new("other.md")).unwrap();
        std::fs::rename(dir.path().join("other.md"), dir.path().join("open.md")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "other.md".into(),
            to: "open.md".into(),
        }]);
        let sent = sent(&v);
        assert!(
            sent.contains(&(WinId(1), "ChangedOnDisk(\"open.md\")".into())),
            "{sent:?}"
        );
        assert!(
            sent.contains(&(WinId(2), "DeletedOnDisk(\"other.md\")".into())),
            "{sent:?}"
        );
    }

    #[test]
    fn a_deleted_open_note_tells_its_window_and_a_change_does_too() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "x");
        write(dir.path(), "b.md", "x");
        let v = vault_in(dir.path());
        v.claim(WinId(1), Path::new("a.md")).unwrap();
        v.claim(WinId(2), Path::new("b.md")).unwrap();
        std::fs::remove_file(dir.path().join("a.md")).unwrap();
        write(dir.path(), "b.md", "y");
        v.apply(vec![Change::Removed("a.md".into()), present("b.md", false)]);
        let sent = sent(&v);
        assert!(sent.contains(&(WinId(1), "DeletedOnDisk(\"a.md\")".into())));
        assert!(sent.contains(&(WinId(2), "ChangedOnDisk(\"b.md\")".into())));
        // Burrow's own write of b.md is not reported.
        v.note_written(Path::new("b.md"), content_hash(b"y"));
        v.apply(vec![present("b.md", false)]);
        assert!(!sent_has(&v, "ChangedOnDisk"));
    }

    fn sent_has(v: &Vault, what: &str) -> bool {
        sent(v).iter().any(|(_, m)| m.contains(what))
    }

    #[test]
    fn a_deleted_note_on_show_doesnt_rescan_every_batch() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "x");
        let v = vault_in(dir.path());
        v.claim(WinId(1), Path::new("a.md")).unwrap();
        std::fs::remove_file(dir.path().join("a.md")).unwrap();
        v.apply(vec![Change::Removed("a.md".into())]);
        // Made but never reported: only a rescan would find it.
        write(dir.path(), "unreported.md", "x");
        write(dir.path(), "seen.md", "x");
        v.apply(vec![present("seen.md", false)]);
        assert_eq!(note_paths(&v), ["seen.md"]);
        // A batch with a rename does look at the whole vault.
        write(dir.path(), "c.md", "x");
        std::fs::rename(dir.path().join("c.md"), dir.path().join("d.md")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "c.md".into(),
            to: "d.md".into(),
        }]);
        assert!(note_paths(&v).contains(&"unreported.md".to_string()));
    }

    #[test]
    fn changes_during_the_build_are_replayed_on_top_of_it() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "old text");
        let v = vault_in(dir.path());
        let n = v.new_note(Path::new("")).unwrap();
        assert!(!v.index_ready());
        assert!(v.with_index(|_| ()).is_none());
        // Saved while the worker was still reading the old text.
        v.note_saved(Path::new("a.md"), "see [[Untitled]]");
        assert!(v.is_auto_titled(&n), "not checked before the index exists");
        finish_build(&v);
        assert!(v.index_ready());
        assert!(backlinked(&v, "Untitled.md"));
        assert!(!v.is_auto_titled(&n), "fixed when the queue was replayed");
    }

    #[test]
    fn a_note_already_linked_when_the_build_ends_is_fixed() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "see [[Untitled]]");
        let v = vault_in(dir.path());
        let n = v.new_note(Path::new("")).unwrap();
        assert!(v.is_auto_titled(&n));
        finish_build(&v);
        assert!(!v.is_auto_titled(&n));
        let saved = state::load_state(dir.path());
        assert!(!saved.auto_titled.contains(&n));
    }

    #[test]
    fn a_note_linking_to_itself_stays_auto_titled() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        let n = v.new_note(Path::new("")).unwrap();
        finish_build(&v);
        v.note_saved(&n, "me: [[Untitled]]");
        assert!(v.is_auto_titled(&n));
        write(dir.path(), "b.md", "x");
        v.note_saved(Path::new("b.md"), "[[Untitled]]");
        assert!(!v.is_auto_titled(&n));
    }

    #[test]
    fn a_new_note_that_is_already_linked_is_fixed_at_once() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "[[Untitled]]");
        let v = vault_in(dir.path());
        finish_build(&v);
        let n = v.new_note(Path::new("")).unwrap();
        assert!(!v.is_auto_titled(&n));
    }

    #[test]
    fn an_outside_link_fixes_an_auto_titled_note_and_new_files_bump_the_catalog() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "x");
        let v = vault_in(dir.path());
        let n = v.new_note(Path::new("")).unwrap();
        finish_build(&v);
        let before = v.catalog_generation();
        write(dir.path(), "a.md", "[[Untitled]]");
        v.apply(vec![present("a.md", false)]);
        assert!(!v.is_auto_titled(&n));
        // A note that a link was waiting for (LINK-05).
        write(dir.path(), "a.md", "[[Later]]");
        v.apply(vec![present("a.md", false)]);
        assert_eq!(v.with_index(|ix| ix.unresolved().len()), Some(1));
        let mid = v.catalog_generation();
        write(dir.path(), "Later.md", "x");
        v.apply(vec![present("Later.md", false)]);
        assert!(v.catalog_generation() > mid);
        // Text with no new alias or heading changes nothing links resolve to.
        assert_eq!(mid, before);
        assert_eq!(v.with_index(|ix| ix.unresolved().len()), Some(0));
        assert!(backlinked(&v, "Later.md"));
    }

    #[test]
    fn the_index_follows_removals_and_renames() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "[[B]]");
        write(dir.path(), "B.md", "x");
        let v = vault_in(dir.path());
        finish_build(&v);
        let to = v.rename_note(Path::new("B.md"), "C").unwrap();
        assert_eq!(to, Path::new("C.md"));
        let has = |p: &str| {
            v.with_index(|ix| ix.catalog().contains(Path::new(p)))
                .unwrap()
        };
        assert!(has("C.md") && !has("B.md"));
        std::fs::remove_file(dir.path().join("C.md")).unwrap();
        v.apply(vec![Change::Removed("C.md".into())]);
        assert!(!has("C.md"));
        let blank = v.new_note(Path::new("")).unwrap();
        assert!(has(&blank.to_string_lossy()));
        assert!(v.delete_empty_note(&blank));
        assert!(!has(&blank.to_string_lossy()));
    }

    #[test]
    fn a_panicked_worker_leaves_the_app_without_an_index() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        let build = v.0.borrow_mut().index.start();
        v.index_msg(IndexMsg::Built {
            build,
            result: None,
        });
        assert_eq!(v.index_status(), Status::Failed);
        assert!(!v.index_ready());
        assert!(v.with_index(|_| ()).is_none());
        // Changes are dropped, nothing panics.
        v.note_saved(Path::new("a.md"), "x");
    }

    #[test]
    fn a_stale_build_result_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        let first = v.0.borrow_mut().index.start();
        let second = v.0.borrow_mut().index.start();
        v.index_msg(IndexMsg::Built {
            build: first,
            result: Some(Box::new((Index::default(), vec![], Duration::ZERO))),
        });
        assert!(!v.index_ready());
        v.index_msg(IndexMsg::Built {
            build: second,
            result: Some(Box::new((Index::default(), vec![], Duration::ZERO))),
        });
        assert!(v.index_ready());
    }

    #[test]
    fn a_bulk_reread_never_overwrites_newer_text() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "x");
        let v = vault_in(dir.path());
        finish_build(&v);
        let (build, stamp) = {
            let b = v.0.borrow();
            (b.index.current(), b.clock.stamp())
        };
        // Saved after the batch was sent, before its result came back.
        v.note_saved(Path::new("a.md"), "[[Newer]]");
        v.index_msg(IndexMsg::Texts {
            build,
            stamp,
            ops: vec![IndexOp::Update("a.md".into(), "[[Older]]".into())],
        });
        assert_eq!(links_of(&v, "a.md"), ["Newer"]);
        // A batch sent after the save is the newest.
        let stamp = v.0.borrow().clock.stamp();
        v.index_msg(IndexMsg::Texts {
            build,
            stamp,
            ops: vec![IndexOp::Update("a.md".into(), "[[Later]]".into())],
        });
        assert_eq!(links_of(&v, "a.md"), ["Later"]);
    }

    #[test]
    fn a_bulk_reread_arriving_during_the_build_doesnt_overwrite_either() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "x");
        let v = vault_in(dir.path());
        let (build, stamp) = {
            let b = v.0.borrow();
            (b.index.current(), b.clock.stamp())
        };
        v.note_saved(Path::new("a.md"), "[[Newer]]");
        v.index_msg(IndexMsg::Texts {
            build,
            stamp,
            ops: vec![IndexOp::Update("a.md".into(), "[[Older]]".into())],
        });
        finish_build(&v);
        assert_eq!(links_of(&v, "a.md"), ["Newer"]);
    }

    #[test]
    fn a_rename_during_the_build_keeps_the_moved_notes_links() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "[[B]]");
        write(dir.path(), "B.md", "x");
        let v = vault_in(dir.path());
        // The worker's file list had a.md; the rename came before it read it.
        std::fs::rename(dir.path().join("a.md"), dir.path().join("c.md")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "a.md".into(),
            to: "c.md".into(),
        }]);
        finish_build_of(&v, &["a.md".into(), "B.md".into()]);
        assert_eq!(links_of(&v, "c.md"), ["B"]);
        assert!(backlinked(&v, "B.md"));
    }

    #[test]
    fn a_folder_move_during_the_build_keeps_the_moved_notes_links() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Old/a.md", "[[B]]");
        write(dir.path(), "B.md", "x");
        let v = vault_in(dir.path());
        std::fs::rename(dir.path().join("Old"), dir.path().join("New")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "Old".into(),
            to: "New".into(),
        }]);
        finish_build_of(&v, &["Old/a.md".into(), "B.md".into()]);
        assert!(backlinked(&v, "B.md"));
    }

    #[test]
    fn a_reread_for_a_note_that_moved_is_read_again_at_its_new_name() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "x");
        write(dir.path(), "B.md", "x");
        let v = vault_in(dir.path());
        finish_build(&v);
        let (build, stamp) = {
            let b = v.0.borrow();
            (b.index.current(), b.clock.stamp())
        };
        // Outside: the note gains a link and moves, while the batch is out.
        write(dir.path(), "a.md", "[[B]]");
        std::fs::rename(dir.path().join("a.md"), dir.path().join("c.md")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "a.md".into(),
            to: "c.md".into(),
        }]);
        v.index_msg(IndexMsg::Texts {
            build,
            stamp,
            ops: vec![IndexOp::Update("a.md".into(), "[[B]]".into())],
        });
        assert_eq!(links_of(&v, "c.md"), ["B"]);
        assert!(backlinked(&v, "B.md"));
    }

    #[test]
    fn a_rescan_during_the_build_doesnt_replay_the_old_queue() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "x");
        let v = vault_in(dir.path());
        v.note_saved(Path::new("gone.md"), "[[a]]");
        // The rescan's build starts: what was queued for the old snapshot goes.
        v.0.borrow_mut().index.start();
        finish_build(&v);
        assert!(
            v.with_index(|ix| ix.note(Path::new("gone.md")).is_none())
                .unwrap()
        );
    }

    #[test]
    fn a_retired_vault_stops_indexing() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "x");
        let v = vault_in(dir.path());
        v.close_all();
        assert_eq!(v.index_status(), Status::Failed);
        finish_build(&v);
        assert!(!v.index_ready());
        v.note_saved(Path::new("a.md"), "x");
        assert!(v.with_index(|_| ()).is_none());
    }

    #[test]
    fn many_fixes_write_state_once_and_all_stick() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "[[Untitled]] [[Untitled 2]]");
        let v = vault_in(dir.path());
        let one = v.new_note(Path::new("")).unwrap();
        let two = v.new_note(Path::new("")).unwrap();
        finish_build(&v);
        assert!(!v.is_auto_titled(&one) && !v.is_auto_titled(&two));
        let saved = state::load_state(dir.path());
        assert!(saved.auto_titled.is_empty());
    }

    #[test]
    fn create_folder_makes_it_everywhere_and_refuses_what_clashes() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Notes/a.md", "x");
        write(dir.path(), "b.md", "x");
        let v = vault_in(dir.path());
        let rel = v.create_folder(Path::new(""), " Ideas ").unwrap();
        assert_eq!(rel, Path::new("Ideas"));
        assert!(dir.path().join("Ideas").is_dir());
        assert!(v.tree().contains(Path::new("Ideas")));
        // Inside a folder.
        let inner = v.create_folder(Path::new("Notes"), "Deep").unwrap();
        assert!(v.tree().contains(&inner));
        // Any case, files and folders alike.
        assert!(matches!(
            v.create_folder(Path::new(""), "ideas"),
            Err(FolderError::Taken)
        ));
        assert!(matches!(
            v.create_folder(Path::new(""), "B.md"),
            Err(FolderError::Taken)
        ));
        assert!(matches!(
            v.create_folder(Path::new(""), "a/b"),
            Err(FolderError::Invalid)
        ));
        assert!(matches!(
            v.create_folder(Path::new(""), "  "),
            Err(FolderError::Invalid)
        ));
        // The watcher reporting it again changes nothing.
        v.apply(vec![Change::Present {
            path: "Ideas".into(),
            is_dir: true,
        }]);
        assert_eq!(v.tree().root().n_items(), 3); // Notes, Ideas, b
    }

    #[test]
    fn entry_names_lists_files_and_folders() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "F/a.md", "x");
        write(dir.path(), "F/pic.png", "x");
        std::fs::create_dir(dir.path().join("F/Sub")).unwrap();
        let v = vault_in(dir.path());
        let mut names = v.entry_names(Path::new("F")).unwrap();
        names.sort();
        assert_eq!(names, ["Sub", "a.md", "pic.png"]);
    }

    fn found_one(v: &Vault, win: u32, what: &str) {
        assert_eq!(found(v), [(win, what.to_string())]);
    }

    #[test]
    fn a_search_after_the_fill_is_answered_from_the_vaults_text() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "an apple a day");
        write(dir.path(), "F/b.md", "pear");
        write(dir.path(), "pic.png", "apple");
        let v = vault_in(dir.path());
        let mut s = start_search(&v);
        s.pump(&v);
        v.search(WinId(1), 1, "apple");
        assert!(found(&v).is_empty(), "nothing until the worker answers");
        s.pump(&v);
        found_one(&v, 1, "search 1: a.md");
        v.search(WinId(1), 2, "PEAR");
        s.pump(&v);
        found_one(&v, 1, "search 2: F/b.md");
        // FILE-01: search never writes.
        assert!(!dir.path().join(".burrow/state.json").exists());
    }

    #[test]
    fn a_search_before_the_fill_says_indexing_then_answers() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "apple");
        let v = vault_in(dir.path());
        let mut s = start_search(&v);
        v.search(WinId(1), 1, "apple");
        v.search(WinId(2), 1, "apple");
        v.search(WinId(1), 2, "apple");
        assert_eq!(
            found(&v),
            [
                (1, "indexing 1".to_string()),
                (2, "indexing 1".to_string()),
                (1, "indexing 2".to_string())
            ]
        );
        s.pump(&v);
        // Window 1's first question is stale: only its newest is answered.
        let mut answers = found(&v);
        answers.sort();
        assert_eq!(
            answers,
            [
                (1, "search 2: a.md".to_string()),
                (2, "search 1: a.md".to_string())
            ]
        );
        v.search(WinId(1), 3, "apple");
        s.pump(&v);
        found_one(&v, 1, "search 3: a.md");
    }

    #[test]
    fn a_stale_answer_is_never_sent() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "apple");
        let v = vault_in(dir.path());
        let mut s = start_search(&v);
        s.pump(&v);
        v.search(WinId(1), 1, "apple");
        let replies = s.run();
        // The window asked again before the first answer reached it.
        v.search(WinId(1), 2, "apple pie");
        for r in replies {
            v.search_reply(r);
        }
        assert!(found(&v).is_empty());
        s.pump(&v);
        found_one(&v, 1, "search 2: ");
    }

    #[test]
    fn saves_and_outside_changes_reach_the_search_before_the_next_question() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "apple");
        write(dir.path(), "b.md", "pear");
        let v = vault_in(dir.path());
        finish_build(&v);
        let mut s = start_search(&v);
        s.pump(&v);
        v.note_saved(Path::new("b.md"), "apple too");
        v.search(WinId(1), 1, "apple");
        s.pump(&v);
        found_one(&v, 1, "search 1: a.md b.md");
        // An outside edit and a new note.
        write(dir.path(), "a.md", "plum");
        write(dir.path(), "c.md", "apple");
        v.apply(vec![present("a.md", false), present("c.md", false)]);
        v.search(WinId(1), 2, "apple");
        s.pump(&v);
        found_one(&v, 1, "search 2: b.md c.md");
    }

    #[test]
    fn the_search_follows_a_rename_and_a_folder_move() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "apple");
        write(dir.path(), "F/n.md", "apple");
        let v = vault_in(dir.path());
        finish_build(&v);
        let mut s = start_search(&v);
        s.pump(&v);
        v.rename_note(Path::new("a.md"), "Kiwi").unwrap();
        v.search(WinId(1), 1, "kiwi");
        s.pump(&v);
        found_one(&v, 1, "search 1: Kiwi.md");
        std::fs::rename(dir.path().join("F"), dir.path().join("G")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "F".into(),
            to: "G".into(),
        }]);
        v.search(WinId(1), 2, "apple");
        s.pump(&v);
        found_one(&v, 1, "search 2: G/n.md Kiwi.md");
    }

    #[test]
    fn a_rename_during_the_fill_is_read_again_at_its_new_name() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "apple");
        write(dir.path(), "F/n.md", "apple");
        let v = vault_in(dir.path());
        finish_build(&v);
        // The fill's list is taken; both move before the worker reads them.
        let mut s = start_search(&v);
        v.rename_note(Path::new("a.md"), "b").unwrap();
        std::fs::rename(dir.path().join("F"), dir.path().join("G")).unwrap();
        v.apply(vec![Change::Renamed {
            from: "F".into(),
            to: "G".into(),
        }]);
        s.pump(&v);
        v.search(WinId(1), 1, "apple");
        s.pump(&v);
        found_one(&v, 1, "search 1: G/n.md b.md");
    }

    #[test]
    fn a_rescan_rereads_a_renamed_note_burrow_saved_itself() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "apple");
        let v = vault_in(dir.path());
        finish_build(&v);
        let mut s = start_search(&v);
        s.pump(&v);
        // Burrow saved it earlier in the session: an own write.
        write(dir.path(), "a.md", "kiwi apple");
        v.note_written(Path::new("a.md"), content_hash(b"kiwi apple"));
        v.note_saved(Path::new("a.md"), "kiwi apple");
        s.pump(&v);
        // A rescan's fill, and a rename before the worker reads the note.
        v.begin_fill();
        v.rename_note(Path::new("a.md"), "b").unwrap();
        s.pump(&v);
        v.search(WinId(1), 1, "kiwi");
        s.pump(&v);
        found_one(&v, 1, "search 1: b.md");
    }

    #[test]
    fn without_a_worker_a_question_is_answered_with_nothing_at_once() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "apple #proj");
        let v = vault_in(dir.path());
        finish_build(&v);
        // No `start_search`: the service never started.
        v.search(WinId(1), 1, "apple");
        v.tagged(WinId(1), 2, "proj");
        assert_eq!(
            found(&v),
            [(1, "search 1: ".to_string()), (1, "tagged 2: ".to_string())]
        );
    }

    #[test]
    fn a_note_waiting_for_the_trash_is_never_found_and_comes_back_on_undo() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "apple");
        write(dir.path(), "F/b.md", "apple");
        let v = vault_in(dir.path());
        finish_build(&v);
        let mut s = start_search(&v);
        s.pump(&v);
        // One at a time: a second deletion would commit the first.
        let note = v.trash_item(WinId(1), Path::new("a.md")).unwrap();
        v.search(WinId(1), 1, "apple");
        s.pump(&v);
        found_one(&v, 1, "search 1: F/b.md");
        // A save that raced the delete doesn't bring it back.
        v.note_saved(Path::new("a.md"), "apple");
        v.search(WinId(1), 2, "apple");
        s.pump(&v);
        found_one(&v, 1, "search 2: F/b.md");
        v.undo_trash(note).unwrap();
        v.search(WinId(1), 3, "apple");
        s.pump(&v);
        found_one(&v, 1, "search 3: F/b.md a.md");
        // A folder goes with what is in it, and comes back whole.
        let folder = v.trash_item(WinId(1), Path::new("F")).unwrap();
        v.search(WinId(1), 4, "apple");
        s.pump(&v);
        found_one(&v, 1, "search 4: a.md");
        v.undo_trash(folder).unwrap();
        v.search(WinId(1), 5, "apple");
        s.pump(&v);
        found_one(&v, 1, "search 5: F/b.md a.md");
    }

    #[test]
    fn tagged_lists_the_index_notes_with_their_lines_and_waits_for_the_index() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "---\ntags: [proj]\n---\nbody #proj/x\n");
        write(dir.path(), "b.md", "no tags\n#projects is another tag");
        write(dir.path(), "c.md", "#proj");
        let v = vault_in(dir.path());
        let mut s = start_search(&v);
        s.pump(&v);
        // The index is still building: the question waits for it.
        v.tagged(WinId(1), 1, "#proj");
        found_one(&v, 1, "indexing 1");
        s.pump(&v);
        assert!(found(&v).is_empty());
        finish_build(&v);
        s.pump(&v);
        found_one(&v, 1, "tagged 1: a.md:a:1,3 c.md:c:0");
        // A search doesn't make a tag question stale, nor the reverse.
        v.tagged(WinId(1), 2, "proj/x");
        v.search(WinId(1), 3, "body");
        s.pump(&v);
        let mut answers = found(&v);
        answers.sort();
        assert_eq!(
            answers,
            [
                (1, "search 3: a.md".to_string()),
                (1, "tagged 2: a.md:a:3".to_string())
            ]
        );
    }

    #[test]
    fn the_tag_list_is_made_again_only_when_a_change_touched_tags() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "#proj");
        write(dir.path(), "b.md", "plain");
        let v = vault_in(dir.path());
        // No index yet: no list.
        assert!(v.tags(None).is_none());
        finish_build(&v);
        let first = v.tags(None).unwrap();
        assert_eq!(*first, [("proj".to_string(), 1)]);
        // A save that touched no tag: the same list, not made again.
        v.note_saved(Path::new("b.md"), "still plain");
        let same = v.tags(Some(&[PathBuf::from("b.md")])).unwrap();
        assert!(Rc::ptr_eq(&first, &same));
        // A save that added one: a new list.
        v.note_saved(Path::new("b.md"), "now #proj and #new");
        let next = v.tags(Some(&[PathBuf::from("b.md")])).unwrap();
        assert_eq!(*next, [("new".to_string(), 1), ("proj".to_string(), 2)]);
        // Another window asking about the same change shares it.
        let shared = v.tags(Some(&[PathBuf::from("b.md")])).unwrap();
        assert!(Rc::ptr_eq(&next, &shared));
    }

    #[test]
    fn a_rescan_reads_the_text_again_and_a_closed_vault_answers_nothing() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.md", "apple");
        let v = vault_in(dir.path());
        finish_build(&v);
        let mut s = start_search(&v);
        s.pump(&v);
        // Events were lost: an outside edit the watcher never reported.
        write(dir.path(), "a.md", "plum");
        v.begin_fill();
        v.search(WinId(1), 1, "plum");
        found_one(&v, 1, "indexing 1");
        s.pump(&v);
        found_one(&v, 1, "search 1: a.md");
        v.search(WinId(1), 2, "plum");
        let replies = s.run();
        v.close_all();
        for r in replies {
            v.search_reply(r);
        }
        v.search(WinId(1), 3, "plum");
        v.tagged(WinId(1), 4, "plum");
        assert!(found(&v).is_empty());
    }
}
