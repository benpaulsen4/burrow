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
use super::sidebar::{Sidebar, TreeStore};
use super::window::pane::{Pane, PaneSlot};
use super::window::{NoteWindow, WinInit, WinMsg};
use burrow_core::fs::ContentHash;
use burrow_core::title::{self, RenameError, TitleError};
use burrow_core::vault::state::{self, VaultSettings, VaultState, WindowState};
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

/// The smallest window Burrow restores (WIN-04's minimum size). A stored
/// size below it (an edited file, a bug) would give an unusable window.
pub const MIN_WINDOW: i32 = 360;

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
}

#[derive(Clone)]
pub struct Vault(Rc<RefCell<Inner>>);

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
    /// watcher (Task 11).
    pub fn open(root: PathBuf, settings: gio::Settings) -> io::Result<Vault> {
        let entries = vault::scan(&root)?;
        let tree = TreeStore::new(&entries);
        Ok(Vault(Rc::new(RefCell::new(Inner {
            settings: state::load_settings(&root),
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
        }))))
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

    fn note_exists(&self, rel: &Path) -> bool {
        self.0.borrow().root.join(rel).is_file()
    }

    /// The most recently viewed note that still exists and isn't open in a
    /// window (WIN-01 New Window).
    fn recent_unopened(&self) -> Option<PathBuf> {
        let b = self.0.borrow();
        b.state
            .most_recent_except(&|p| b.claims.owner(p).is_some() || !b.root.join(p).is_file())
            .map(Path::to_path_buf)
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
                .filter(|n| self.note_exists(n) && self.0.borrow().claims.owner(n).is_none());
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

    /// The window has been destroyed: forget it. Its controller is dropped
    /// from an idle, because this runs inside that component's own `update`.
    pub fn window_closed(&self, win: WinId) {
        let (entry, sidebar, last) = {
            let mut b = self.0.borrow_mut();
            let note = b.claims.0.get(&win).cloned();
            b.claims.release(win);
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
        // Quitting writes once, when the last window is gone. Closing one of
        // several writes now, so a crash keeps the others.
        if last || !self.0.borrow().quitting {
            self.save_state();
        }
        glib::idle_add_local_once(move || drop((entry, sidebar)));
    }

    /// Quit or switch vault: every window saves and closes itself. Call
    /// `confirm_leave(None)` first, so a failed save is asked about while
    /// the window can still stay. The state of the whole session goes to
    /// `state.json` when the last one has gone.
    pub fn close_all(&self) {
        let ids: Vec<WinId> = {
            let mut b = self.0.borrow_mut();
            b.quitting = true;
            b.windows.keys().copied().collect()
        };
        for id in ids {
            self.send(id, WinMsg::Close);
        }
    }

    /// Burrow wrote `rel` and the file now hashes to `hash` (VLT-08).
    pub fn note_written(&self, rel: &Path, hash: ContentHash) {
        self.0.borrow_mut().written.insert(rel.to_path_buf(), hash);
    }

    /// The hash of what Burrow last wrote to `rel`, if it has.
    #[allow(dead_code)] // Task 11's watcher
    pub fn last_written(&self, rel: &Path) -> Option<ContentHash> {
        self.0.borrow().written.get(rel).copied()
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
        if std::mem::replace(&mut self.0.borrow_mut().confirming, true) {
            return false;
        }
        let ok = self.confirm_leave_inner(wins).await;
        self.0.borrow_mut().confirming = false;
        ok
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
        let dir = self
            .0
            .borrow()
            .root
            .join(rel.parent().unwrap_or(Path::new("")));
        stems_in(&dir, rel.file_name())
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
        let root = self.root();
        let mut taken = stems_in(&root.join(folder), None)?;
        let rel = loop {
            let name = title::unique_name(title::UNTITLED, |n| {
                taken.iter().any(|t| t.to_lowercase() == n.to_lowercase())
            });
            let rel = folder.join(title::file_name(&name));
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
        let tree = {
            let mut b = self.0.borrow_mut();
            b.state.auto_titled.insert(rel.clone());
            b.entries.push(Entry {
                path: rel.clone(),
                kind: EntryKind::Note { large: false },
                symlink: false,
            });
            b.tree.clone()
        };
        tree.insert(&root, &rel, false);
        self.save_state();
        Ok(rel)
    }

    /// NOTE-04: rename `from` to `new_title` in its folder. On success the
    /// whole vault knows (`path_renamed`); the note stays auto-titled unless
    /// the caller `fix_title`s it. No links are rewritten (M4).
    pub fn rename_note(&self, from: &Path, new_title: &str) -> Result<PathBuf, RenameFailure> {
        title::check_rename(new_title, &self.siblings(from).map_err(RenameFailure::Io)?)?;
        let ext = from.extension().map_or("md".into(), OsStr::to_string_lossy);
        let to = from.with_file_name(format!("{new_title}.{ext}"));
        if to == from {
            return Ok(to);
        }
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

    /// The one place a path change goes through (a rename here, an outside
    /// one in Task 11): `from` (a note or a folder) is now `to`, and the file
    /// is already there. The tree is renamed once; every sidebar's open
    /// folders follow it (G15), as do `state.json`, the claims and the
    /// scan; every window is told, to move its note and its history.
    pub fn path_renamed(&self, from: &Path, to: &Path) {
        let (tree, sidebars) = {
            let b = self.0.borrow();
            (
                b.tree.clone(),
                b.sidebars.values().cloned().collect::<Vec<_>>(),
            )
        };
        // Before the tree moves: collapsing rows must not forget these.
        for s in &sidebars {
            s.remap_expanded(from, to);
        }
        tree.rename(from, to);
        {
            let mut b = self.0.borrow_mut();
            b.state.rename_path(from, to);
            for e in &mut b.entries {
                if let Some(p) = vault::reprefix(&e.path, from, to) {
                    e.path = p;
                }
            }
            b.claims.renamed(from, to);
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
        let ids: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
        for id in ids {
            self.send(
                id,
                WinMsg::PathRenamed {
                    from: from.to_path_buf(),
                    to: to.to_path_buf(),
                },
            );
        }
        self.save_state();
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
mod tests {
    use super::*;

    fn vault_in(dir: &Path) -> Vault {
        Vault::open(dir.to_path_buf(), crate::settings::in_memory()).unwrap()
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

    fn write(dir: &Path, rel: &str, text: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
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
}
