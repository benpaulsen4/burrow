//! FILE-02, FILE-04, VLT-08: saving the shown note, its failed-save toast,
//! the disk banner's buttons, and NOTE-03's retitle.

use super::*;

impl NoteWindow {
    /// FILE-02: opening another note saves this one first. True when the
    /// pane can be replaced: it's saved, clean, or absent. False when it has
    /// changes that couldn't be written (a failed save, FILE-04): the
    /// Unsaved Changes dialog is then up, and `redo()` is sent when the user
    /// has settled it with Discard or a successful Try Again.
    pub(super) fn leave_ok(&mut self, redo: impl FnOnce() -> WinMsg) -> bool {
        self.save_current();
        // A running move affects this note (it is renaming it, or rewriting
        // its links in the buffer): it can't be left until the move is done,
        // saved or not, or the move's edits to it would be lost (§20).
        if self.move_holds_shown() {
            self.toast_busy();
            return false;
        }
        let stuck = self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(Pane::needs_decision);
        if !stuck {
            return true;
        }
        let (vault, id, msg) = (self.vault.clone(), self.id, redo());
        let s = self.tx.clone();
        glib::spawn_future_local(async move {
            // `false` is Cancel, or another confirmation is already open.
            if vault.confirm_leave(Some(&[id])).await {
                s.send(msg).ok();
            }
        });
        false
    }

    /// FILE-02: save the shown note now, and show or clear the failed-save
    /// toast (FILE-04).
    pub(super) fn save_current(&mut self) {
        self.save_shown(Pane::save);
    }

    /// Save the shown note with `save`, and settle the failed-save toast.
    pub(super) fn save_shown(&mut self, save: fn(&mut Pane, &Vault) -> SaveOutcome) {
        // The timer is spent or no longer needed.
        if let Some(id) = self.autosave.take() {
            id.remove();
        }
        let outcome = self
            .shown
            .borrow_mut()
            .as_mut()
            .map(|p| (p.name(), save(p, &self.vault)));
        match outcome {
            Some((name, SaveOutcome::Failed)) => self.show_save_failed(&name),
            Some((_, SaveOutcome::Saved | SaveOutcome::Clean)) => self.clear_save_toast(),
            // Held by a move: silent; the autosave is re-armed when it ends.
            // The pane has put up its disk banner (VLT-08).
            _ => {}
        }
        self.retitle();
    }

    /// Dismiss the failed-save toast, if it is up.
    pub(super) fn clear_save_toast(&self) {
        // Taken first: `dismiss` runs the toast's own handler, which borrows
        // the slot too.
        let toast = self.save_toast.borrow_mut().take();
        if let Some(t) = toast {
            t.dismiss();
        }
    }

    /// VLT-08: the shown note's file changed. With no unsaved edits the
    /// pane reloads silently; with edits it puts up the conflict banner.
    pub(super) fn disk_changed(&mut self, rel: PathBuf, tries: u32) {
        if self.shown_rel().as_ref() != Some(&rel) {
            return;
        }
        let outcome = self.shown.borrow_mut().as_mut().map(Pane::disk_changed);
        // At most 50 tries (5 s): a pane that never loads isn't chased for ever.
        if outcome == Some(DiskOutcome::NotReady) && tries < 50 {
            let s = self.tx.clone();
            glib::timeout_add_local_once(Duration::from_millis(100), move || {
                s.send(WinMsg::DiskRetry(rel, tries + 1)).ok();
            });
        }
    }

    /// VLT-08: the shown note's file is gone.
    pub(super) fn disk_deleted(&mut self, rel: PathBuf) {
        if self.shown_rel().as_ref() != Some(&rel) {
            return;
        }
        if let Some(p) = self.shown.borrow_mut().as_mut()
            && p.notice_kind() != Some(NoticeKind::Deleted)
        {
            p.disk_deleted();
        }
    }

    /// VLT-08: a button of the disk banner.
    pub(super) fn notice_action(&mut self, action: NoticeAction) {
        match action {
            NoticeAction::KeepMine => self.keep_mine(),
            NoticeAction::Reload => {
                // The buffer is replaced as one undo step (E1).
                let ok = self
                    .shown
                    .borrow_mut()
                    .as_mut()
                    .is_some_and(Pane::reload_undoable);
                if ok {
                    self.focus = PendingFocus::Body;
                }
            }
            NoticeAction::CloseNote => self.close_note(),
        }
    }

    /// Keep Mine (both banners): the buffer goes to disk now, over whatever
    /// is there or re-creating the file.
    pub(super) fn keep_mine(&mut self) {
        if let Some(id) = self.autosave.take() {
            id.remove();
        }
        let outcome = self
            .shown
            .borrow_mut()
            .as_mut()
            .map(|p| (p.name(), p.rel(), p.save_forced(&self.vault)));
        match outcome {
            Some((_, rel, SaveOutcome::Saved)) => {
                self.clear_save_toast();
                // A deleted note left the recent list.
                self.vault.note_viewed(&rel);
                self.retitle();
                if self.shown.borrow().is_some() {
                    self.focus = PendingFocus::Body;
                }
            }
            Some((name, _, SaveOutcome::Failed)) => self.show_save_failed(&name),
            _ => {}
        }
    }

    /// Close Note on the deleted banner: the most recent note that isn't open
    /// elsewhere, or the empty state. The buffer's text is given up.
    pub(super) fn close_note(&mut self) {
        if let Some(id) = self.autosave.take() {
            id.remove();
        }
        self.clear_save_toast();
        history::show_next_or_empty(self);
    }

    /// NOTE-03: the note was written, so an auto-titled note's name follows
    /// its first line. Silent: no toast, no links to rewrite. Never touches
    /// a fixed note, and does nothing unless a save wrote the file.
    pub(super) fn retitle(&mut self) {
        // §20: no rename while a move runs. The text stays pending, so the
        // autosave that follows the move (`release_move`) retitles.
        if self.vault.move_running() {
            return;
        }
        // From the text the save wrote, never the buffer: a later save that
        // failed leaves text on screen that isn't on disk.
        let (rel, text) = {
            let mut shown = self.shown.borrow_mut();
            let Some(p) = shown.as_mut() else { return };
            let Some(text) = p.take_retitle() else { return };
            (p.rel(), text)
        };
        if !self.vault.is_auto_titled(&rel) {
            return;
        }
        let Ok(siblings) = self.vault.siblings(&rel) else {
            return;
        };
        let want = title::auto_title(&text, &siblings);
        if want == of_path(&rel) {
            return;
        }
        match self.vault.rename_note(&rel, &want) {
            Ok(to) => self.apply_renamed(&[(rel, to)]),
            Err(e) => eprintln!("burrow: can't retitle {}: {e:?}", rel.display()),
        }
    }

    /// Whether a running move affects the shown note: it holds its saves,
    /// and the pane can't be left or closed meanwhile (§20).
    pub(super) fn move_holds_shown(&self) -> bool {
        self.shown_rel().is_some_and(|r| self.vault.save_held(&r))
    }

    /// The shown note when it is an auto-titled one with nothing in it
    /// (NOTE-03): the one to delete when it goes.
    pub(super) fn blank_current(&self) -> Option<PathBuf> {
        let shown = self.shown.borrow();
        let p = shown.as_ref()?;
        (p.is_blank() && self.vault.is_auto_titled(&p.rel())).then(|| p.rel())
    }

    /// FILE-04: a persistent toast with Retry. One at a time.
    pub(super) fn show_save_failed(&self, name: &str) {
        if self.save_toast.borrow().is_some() {
            return;
        }
        let toast = adw::Toast::builder()
            .title(gettext_f("Couldn’t save “{name}”", &[("name", name)]))
            .use_markup(false)
            .button_label(gettext("Retry"))
            .action_name("win.retry-save")
            .timeout(0)
            .build();
        let slot = self.save_toast.clone();
        toast.connect_dismissed(move |_| {
            slot.borrow_mut().take();
        });
        self.toasts.add_toast(toast.clone());
        *self.save_toast.borrow_mut() = Some(toast);
    }

    /// FILE-02: one second after the last edit.
    pub(super) fn restart_autosave(&mut self) {
        if let Some(id) = self.autosave.take() {
            id.remove();
        }
        let (slot, s) = (self.autosave.clone(), self.tx.clone());
        let id = glib::timeout_add_local_once(Duration::from_secs(1), move || {
            // Gone from the slot before the message is handled, so no later
            // restart removes a source that has already run.
            slot.take();
            s.send(WinMsg::Autosave).ok();
        });
        self.autosave.set(Some(id));
    }

    /// The open that followed a Discard didn't happen: the pane stays, so it
    /// goes back to what is on disk instead of holding text that was given up
    /// (the next keystroke would save it).
    pub(super) fn keep_current(&self) {
        if let Some(p) = self.shown.borrow_mut().as_mut()
            && p.is_discarded()
        {
            p.reload_from_disk();
        }
    }

    /// FILE-04: the failed-save toast's Retry.
    pub(super) fn retry_save(&mut self) {
        // The toast is being dismissed by its own button: drop it here, so a
        // second failure always shows a fresh one.
        let toast = self.save_toast.borrow_mut().take();
        if let Some(t) = toast {
            t.dismiss();
        }
        self.save_current();
    }

    /// The close request, Ctrl+W, or the vault closing every window.
    pub(super) fn close(&mut self, root: &adw::ApplicationWindow) {
        // Everything was settled before this message (the close request and
        // `Vault::confirm_leave` ask about failed saves), so this save is
        // the last, quiet one.
        if let Some(id) = self.autosave.take() {
            id.remove();
        }
        let unsaved = self.shown.borrow_mut().as_mut().is_some_and(|p| {
            p.save(&self.vault);
            p.needs_decision()
        });
        // A move that began after the close was settled: the window stays
        // until it is done (§20), and closes when asked again.
        if self.move_holds_shown() {
            self.toast_busy();
            return;
        }
        if !unsaved {
            // NOTE-03: the title follows the last edit.
            self.retitle();
        }
        if unsaved {
            // The final save failed (after the question, or with none
            // asked): never close silently. Ask again; the window closes
            // when that is settled.
            let (vault, id) = (self.vault.clone(), self.id);
            let s = self.tx.clone();
            glib::spawn_future_local(async move {
                // `false` is Cancel, or another confirmation is open.
                if vault.confirm_leave(Some(&[id])).await {
                    s.send(WinMsg::Close).ok();
                }
            });
            return;
        }
        self.closed = true;
        // NAV-05: this window's search closes with it, so the matches it put
        // in other windows go: a generation past every one they were put at.
        side::window_closed(self);
        // NOTE-03: an empty note doesn't outlive its window.
        let blank = self.blank_current();
        *self.shown.borrow_mut() = None;
        if let Some(rel) = blank {
            self.vault.delete_empty_note(&rel);
        }
        self.vault
            .set_window_geometry(self.id, root.default_size(), self.sidebar_shown);
        root.destroy();
        self.vault.window_closed(self.id);
    }
}
