//! WIN-01, WIN-04, FILE-04: the vault's windows. Which windows are open,
//! which note each has (a note is open in one window only), their sidebars,
//! and what goes to `state.json` when they close.

use super::*;

/// The smallest window Burrow restores (WIN-04's minimum size). A stored
/// size below it (an edited file, a bug) would give an unusable window.
pub const MIN_WINDOW: i32 = 360;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WinId(pub u32);

/// Which window has which note (WIN-01): a note is open in one window only.
#[derive(Default)]
pub(super) struct Claims(HashMap<WinId, PathBuf>);

impl Claims {
    pub(super) fn owner(&self, note: &Path) -> Option<WinId> {
        self.0
            .iter()
            .find(|(_, n)| n.as_path() == note)
            .map(|(w, _)| *w)
    }

    pub(super) fn claim(&mut self, win: WinId, note: &Path) -> Result<(), WinId> {
        match self.owner(note) {
            Some(other) if other != win => Err(other),
            _ => {
                self.0.insert(win, note.to_path_buf());
                Ok(())
            }
        }
    }

    pub(super) fn release(&mut self, win: WinId) {
        self.0.remove(&win);
    }

    /// The note `win` has, if any.
    fn note(&self, win: WinId) -> Option<PathBuf> {
        self.0.get(&win).cloned()
    }

    /// Every window's note, by window.
    pub(super) fn all(&self) -> Vec<(WinId, PathBuf)> {
        self.0.iter().map(|(w, n)| (*w, n.clone())).collect()
    }

    /// `from` (a note or a folder) is now `to`: claims at or under it follow.
    pub(super) fn renamed(&mut self, from: &Path, to: &Path) {
        for n in self.0.values_mut() {
            if let Some(p) = vault::reprefix(n, from, to) {
                *n = p;
            }
        }
    }

    /// The note is gone: nobody has it.
    pub(super) fn removed(&mut self, note: &Path) {
        self.0.retain(|_, n| n != note);
    }

    /// `path` (a note or a folder) is gone: nobody has it, or anything under
    /// it.
    pub(super) fn removed_under(&mut self, path: &Path) {
        self.0.retain(|_, n| !n.starts_with(path));
    }
}

/// The pane has edits that a changed or deleted file keeps from being saved.
pub(super) fn pane_is_stuck(slot: &PaneSlot) -> bool {
    slot.borrow().as_ref().is_some_and(Pane::is_stuck)
}

/// The windows (WIN-01): a controller per `WinId`, which note each has,
/// and each one's sidebar.
pub(super) struct WindowRegistry {
    pub(super) windows: BTreeMap<WinId, WinEntry>,
    pub(super) claims: Claims,
    next_id: u32,
    /// Set by `close_all`: windows that go from now on are part of the
    /// session `state.json` restores.
    pub(super) quitting: bool,
    /// Windows that closed while quitting, or the last one to close: their
    /// state goes into `state.json` with the windows still open.
    departed: Vec<(WinId, WindowState)>,
    /// Every window's sidebar, so one rename can reach them all.
    sidebars: BTreeMap<WinId, Sidebar>,
}

impl Default for WindowRegistry {
    fn default() -> Self {
        WindowRegistry {
            windows: BTreeMap::new(),
            claims: Claims::default(),
            next_id: 1,
            quitting: false,
            departed: Vec::new(),
            sidebars: BTreeMap::new(),
        }
    }
}

impl WindowRegistry {
    pub(super) fn next_id(&mut self) -> WinId {
        let id = WinId(self.next_id);
        self.next_id += 1;
        id
    }

    /// Every window's sidebar.
    pub(super) fn sidebars(&self) -> Vec<Sidebar> {
        self.sidebars.values().cloned().collect()
    }

    /// Each sidebar, with the note its window has.
    fn selections(&self) -> Vec<(Sidebar, Option<PathBuf>)> {
        self.sidebars
            .iter()
            .map(|(id, s)| (s.clone(), self.claims.note(*id)))
            .collect()
    }

    /// The window `win` has gone: its claim and sidebar go, and its entry,
    /// sidebar and whether it was the last come back for the caller to drop
    /// (`None` if it wasn't registered). Its state is kept for `state.json`
    /// while quitting, or if it was the last.
    fn close(&mut self, win: WinId) -> Option<(WinEntry, Option<Sidebar>, bool)> {
        let note = self.claims.note(win);
        self.claims.release(win);
        let sidebar = self.sidebars.remove(&win);
        let e = self.windows.remove(&win)?;
        let last = self.windows.is_empty();
        if self.quitting || last {
            let ws = WindowState {
                note,
                width: e.size.0,
                height: e.size.1,
                sidebar_shown: e.sidebar_shown,
            };
            self.departed.push((win, ws));
        }
        Some((e, sidebar, last))
    }

    /// What `state.json` stores of the windows: the open ones, at `sizes`
    /// (their live size) or the size each last reported, and the ones that
    /// departed, in the order they were opened.
    pub(super) fn session(&self, sizes: &HashMap<WinId, (i32, i32)>) -> Vec<WindowState> {
        let mut windows: Vec<(WinId, WindowState)> = self
            .windows
            .iter()
            .map(|(id, e)| {
                let size = sizes.get(id).copied().unwrap_or(e.size);
                let ws = WindowState {
                    note: self.claims.note(*id),
                    width: size.0,
                    height: size.1,
                    sidebar_shown: e.sidebar_shown,
                };
                (*id, ws)
            })
            .collect();
        windows.extend(self.departed.iter().cloned());
        windows.sort_by_key(|(id, _)| *id);
        windows.into_iter().map(|(_, ws)| ws).collect()
    }

    /// Each open window's widget, so its live size is read with no borrow
    /// held.
    pub(super) fn widgets(&self) -> Vec<(WinId, adw::ApplicationWindow)> {
        self.windows
            .iter()
            .map(|(id, e)| (*id, e.ctl.widget().clone()))
            .collect()
    }

    #[cfg(test)]
    pub(super) fn depart(&mut self, win: WinId, ws: WindowState) {
        self.departed.push((win, ws));
    }
}

pub(super) struct WinEntry {
    pub(super) ctl: Controller<NoteWindow>,
    /// The window's note, shared so `confirm_leave` can save it (FILE-04).
    pub(super) slot: PaneSlot,
    /// Kept up to date by the window (`set_window_geometry`): read when the
    /// window has gone, and for the sidebar flag, which only the window knows.
    pub(super) size: (i32, i32),
    pub(super) sidebar_shown: bool,
}

/// The size to open a stored window at (never below `MIN_WINDOW`).
pub fn restored_size(ws: &WindowState) -> (i32, i32) {
    (ws.width.max(MIN_WINDOW), ws.height.max(MIN_WINDOW))
}

/// A window's size as it is now. GTK keeps the default size current as the
/// user resizes, which is the pattern libadwaita documents for saving it.
pub(super) fn live_size(w: &adw::ApplicationWindow) -> (i32, i32) {
    w.default_size()
}

impl Vault {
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
                .filter(|n| self.visible(n) && self.0.borrow().wins.claims.owner(n).is_none());
            self.open_window(note, ws);
        }
    }

    /// WIN-01: a window on `note`, or on the empty state. A note already open
    /// is presented instead of opened twice.
    pub fn new_window(&self, note: Option<PathBuf>) -> WinId {
        if let Some(id) = note
            .as_deref()
            .and_then(|n| self.0.borrow().wins.claims.owner(n))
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

    pub(super) fn open_window(&self, note: Option<PathBuf>, ws: WindowState) -> WinId {
        let id = self.0.borrow_mut().wins.next_id();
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
        self.0.borrow_mut().wins.windows.insert(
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
        self.0.borrow_mut().wins.claims.claim(win, note)
    }

    /// The window that has `note` open, if any.
    pub fn owner_of(&self, note: &Path) -> Option<WinId> {
        self.0.borrow().wins.claims.owner(note)
    }

    /// Whether a window other than `win` has `note` (WIN-01). Unlike `claim`,
    /// it takes nothing.
    pub fn open_elsewhere(&self, win: WinId, note: &Path) -> bool {
        self.0
            .borrow()
            .wins
            .claims
            .owner(note)
            .is_some_and(|owner| owner != win)
    }

    /// The window's note is no longer open there.
    pub fn release(&self, win: WinId) {
        self.0.borrow_mut().wins.claims.release(win);
    }

    /// Bring a window to the front.
    pub fn present(&self, win: WinId) {
        let w = self
            .0
            .borrow()
            .wins
            .windows
            .get(&win)
            .map(|e| e.ctl.widget().clone());
        if let Some(w) = w {
            w.present(); // after the borrow is dropped
        }
    }

    /// Message a window.
    pub fn send(&self, win: WinId, msg: WinMsg) {
        self.fx().sending(win, &msg);
        if let Some(e) = self.0.borrow().wins.windows.get(&win) {
            e.ctl.sender().send(msg).ok();
        }
    }

    pub(super) fn send_all(&self, msg: impl Fn() -> WinMsg) {
        let ids: Vec<WinId> = self.0.borrow().wins.windows.keys().copied().collect();
        for id in ids {
            self.send(id, msg());
        }
    }

    /// A window tells the vault its size and sidebar flag, for `state.json`.
    pub fn set_window_geometry(&self, win: WinId, size: (i32, i32), sidebar_shown: bool) {
        if let Some(e) = self.0.borrow_mut().wins.windows.get_mut(&win) {
            e.size = size;
            e.sidebar_shown = sidebar_shown;
        }
    }

    /// The layout checks (`dev::layout`): window `win`'s widget, and the
    /// sidebar flag it last stored for `state.json`.
    #[cfg(feature = "dev")]
    pub fn window_for_checks(&self, win: WinId) -> Option<(adw::ApplicationWindow, bool)> {
        let b = self.0.borrow();
        let e = b.wins.windows.get(&win)?;
        Some((e.ctl.widget().clone(), e.sidebar_shown))
    }

    /// The leak probe: how many search matches window `win`'s note holds
    /// (NAV-05).
    #[cfg(feature = "dev")]
    pub fn shown_search_hits(&self, win: WinId) -> usize {
        let slot = self
            .0
            .borrow()
            .wins
            .windows
            .get(&win)
            .map(|w| w.slot.clone());
        slot.and_then(|s| s.borrow().as_ref().map(Pane::search_hit_count))
            .unwrap_or(0)
    }

    /// The window has been destroyed: forget it. Its controller is dropped
    /// from an idle, because this runs inside that component's own `update`.
    pub fn window_closed(&self, win: WinId) {
        let (entry, sidebar, last) = {
            let mut b = self.0.borrow_mut();
            b.hub.forget(win);
            let Some(closed) = b.wins.close(win) else {
                return;
            };
            closed
        };
        // NOTE-07: the last window going ends the app; what waits in the
        // queue is trashed now, not left behind.
        if last {
            self.commit_all_now();
        }
        // Quitting writes once, when the last window is gone. Closing one of
        // several writes now, so a crash keeps the others.
        if last || !self.0.borrow().wins.quitting {
            self.save_state();
        }
        glib::idle_add_local_once(move || drop((entry, sidebar)));
    }

    /// Whether any of this vault's windows is still open.
    pub fn has_windows(&self) -> bool {
        !self.0.borrow().wins.windows.is_empty()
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
            b.wins.quitting = true;
            // This instance is going away (quit, or another vault took
            // over): stop indexing, so it can't write stale state.
            b.hub.retire();
            b.wins.windows.keys().copied().collect()
        };
        for id in ids {
            self.send(id, WinMsg::Close);
        }
    }

    /// Bring one of the vault's windows to the front, if it has any.
    pub fn present_any(&self) {
        let win = self.0.borrow().wins.windows.keys().next().copied();
        if let Some(win) = win {
            self.present(win);
        }
    }

    /// The notes the windows have, by window.
    pub(super) fn claimed(&self) -> Vec<(WinId, PathBuf)> {
        self.0.borrow().wins.claims.all()
    }

    /// A window's sidebar, for `path_renamed` and the deletion of empty
    /// notes to reach. Dropped when the window closes.
    pub fn register_sidebar(&self, win: WinId, sidebar: Sidebar) {
        self.0.borrow_mut().wins.sidebars.insert(win, sidebar);
    }

    /// Every sidebar selects its window's note again (a row moved or went).
    pub(super) fn reselect_all(&self) {
        let sel: Vec<(Sidebar, Option<PathBuf>)> = { self.0.borrow().wins.selections() };
        for (s, note) in sel {
            s.select(note.as_deref());
        }
    }

    /// Whether a leave confirmation (FILE-04) is open.
    pub fn is_confirming(&self) -> bool {
        self.0.borrow().confirming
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
    pub(super) fn move_blocks_leaving(&self, wins: Option<&[WinId]>) -> bool {
        if !self.move_running() {
            return false;
        }
        let all: Vec<WinId> = self.0.borrow().wins.windows.keys().copied().collect();
        if wins.is_some() && all.len() > 1 {
            return false;
        }
        for id in all {
            self.send(id, WinMsg::Move(MoveMsg::Held));
        }
        true
    }

    pub(super) async fn confirm_leave_inner(&self, wins: Option<&[WinId]>) -> bool {
        let targets: Vec<(WinId, PaneSlot, adw::ApplicationWindow)> = self
            .0
            .borrow()
            .wins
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
                        if pane.is_held() || self.save_held(&pane.rel()) {
                            drop(s);
                            self.send(*win, WinMsg::Move(MoveMsg::Held));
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
}
