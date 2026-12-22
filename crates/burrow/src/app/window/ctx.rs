//! What the window's controllers (`history`, `trash`, `moves`, `side`)
//! need from it, and the window's side of those traits.

use super::*;

/// What the window's controllers (`trash`, `moves`, `side`) need from it.
/// Each is taken out of the window for its call (`trash_update`), so none
/// of these reaches back into the controller being run.
pub(super) trait WinCtx: history::Nav {
    fn vault(&self) -> &Vault;
    fn id(&self) -> WinId;
    /// This window's input, for workers, timers and dialogs to answer.
    fn tx(&self) -> &relm4::Sender<WinMsg>;
    fn toasts(&self) -> &adw::ToastOverlay;
    fn sidebar(&self) -> &Sidebar;
    /// Open `rel` here, as a step in the history (NAV-07); false if it
    /// didn't open.
    fn open(&mut self, rel: PathBuf) -> bool;
    /// The shown note's pane.
    fn shown(&self) -> &PaneSlot;
    /// The shown pane's serial: messages from an older pane are ignored.
    fn serial(&self) -> u32;
    /// The other notes' names in the shown note's folder, read when the
    /// title field takes focus and used while it is typed in.
    fn siblings(&mut self) -> &mut Option<(PathBuf, Vec<String>)>;
    /// WIN-01: where opening `path` goes.
    fn route(&self, path: &Path, new_window: bool) -> Route;
    /// F2 and Rename Note…: the title field takes focus, selected.
    fn focus_title(&mut self);
    /// Focus to give once the widgets have caught up.
    fn set_focus(&mut self, focus: PendingFocus);
    /// `from` is now `to`: this window's note and history follow.
    fn apply_renamed(&mut self, renames: &[(PathBuf, PathBuf)]);
    /// The side panel's handle.
    fn side(&self) -> &Side;
    /// Whether the quick switcher or a dialog is up over this window.
    fn behind_dialog(&self, root: &adw::ApplicationWindow) -> bool;
    /// The search or the tag filter opens: the sidebar shows.
    fn reveal_sidebar(&mut self, root: &adw::ApplicationWindow);
    /// The content stack shows a note (not an empty state).
    fn note_on_page(&self) -> bool;
    /// WIN-04: a narrow window shows the note page.
    fn show_note_page(&mut self);
    /// `open`, then scroll to `to` once the note has loaded.
    fn open_at(&mut self, rel: PathBuf, to: Option<Goto>) -> bool;

    fn toast(&self, title: String) {
        add_toast(self.toasts(), title);
    }

    /// "Still updating links": what every mutating operation says while a
    /// move runs (§20).
    fn toast_busy(&self) {
        self.toast(failure_text(&MoveError::Busy, "", false));
    }
}

impl WinCtx for NoteWindow {
    fn vault(&self) -> &Vault {
        &self.vault
    }

    fn id(&self) -> WinId {
        self.id
    }

    fn tx(&self) -> &relm4::Sender<WinMsg> {
        &self.tx
    }

    fn toasts(&self) -> &adw::ToastOverlay {
        &self.toasts
    }

    fn sidebar(&self) -> &Sidebar {
        &self.sidebar
    }

    fn open(&mut self, rel: PathBuf) -> bool {
        NoteWindow::open(self, rel)
    }

    fn shown(&self) -> &PaneSlot {
        &self.shown
    }

    fn serial(&self) -> u32 {
        self.serial
    }

    fn siblings(&mut self) -> &mut Option<(PathBuf, Vec<String>)> {
        &mut self.siblings
    }

    fn route(&self, path: &Path, new_window: bool) -> Route {
        NoteWindow::route(self, path, new_window)
    }

    fn focus_title(&mut self) {
        NoteWindow::focus_title(self);
    }

    fn set_focus(&mut self, focus: PendingFocus) {
        self.focus = focus;
    }

    fn apply_renamed(&mut self, renames: &[(PathBuf, PathBuf)]) {
        NoteWindow::apply_renamed(self, renames);
    }

    fn side(&self) -> &Side {
        &self.side
    }

    fn behind_dialog(&self, root: &adw::ApplicationWindow) -> bool {
        NoteWindow::behind_dialog(self, root)
    }

    fn reveal_sidebar(&mut self, root: &adw::ApplicationWindow) {
        NoteWindow::reveal_sidebar(self, root);
    }

    fn note_on_page(&self) -> bool {
        self.page == Page::Note
    }

    fn show_note_page(&mut self) {
        NoteWindow::show_note_page(self);
    }

    fn open_at(&mut self, rel: PathBuf, to: Option<Goto>) -> bool {
        NoteWindow::open_at(self, rel, to)
    }
}

impl history::Nav for NoteWindow {
    fn history(&mut self) -> &mut History {
        &mut self.history
    }

    fn shown_rel(&self) -> Option<PathBuf> {
        NoteWindow::shown_rel(self)
    }

    fn confirming(&self) -> bool {
        self.vault.is_confirming()
    }

    fn visible(&self, rel: &Path) -> bool {
        self.vault.visible(rel)
    }

    fn open_elsewhere(&self, rel: &Path) -> bool {
        self.vault.open_elsewhere(self.id, rel)
    }

    fn show(&mut self, rel: &Path) -> bool {
        NoteWindow::show(self, rel.to_path_buf())
    }

    fn leave_ok(&mut self, redo: WinMsg) -> bool {
        NoteWindow::leave_ok(self, || redo)
    }

    fn narrow(&self) -> bool {
        NoteWindow::narrow(self)
    }

    fn note_page_shows(&self) -> bool {
        self.split.shows_content()
    }

    fn want_content(&mut self, content: bool) {
        self.want_content = Some(content);
    }

    fn discard_shown(&mut self) {
        if let Some(id) = self.autosave.take() {
            id.remove();
        }
        self.clear_save_toast();
        if let Some(p) = self.shown.borrow_mut().as_mut() {
            p.discard();
        }
    }

    fn recent_unopened(&self) -> Option<PathBuf> {
        self.vault.recent_unopened()
    }

    fn show_empty(&mut self) {
        NoteWindow::show_empty(self);
    }
}
