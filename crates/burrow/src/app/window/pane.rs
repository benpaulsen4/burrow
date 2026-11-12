//! One note in a window (FILE-01 to FILE-04, VLT-01): its document state, a
//! fresh editor, the title header and the banner above them. A window makes a
//! new `Pane` for every note it shows and drops the old one, which gives a
//! clean undo history (ED-17) and frees everything (spike findings §6).
//!
//! The note's text is loaded after the pane's first frame has painted
//! (§6.1 G17): a fresh `GtkTextView` that already holds a long text takes
//! about 200 ms to lay out for 1 MB, and an empty one that is then filled
//! takes a few. Until the load, the pane is "not loaded": it holds no text
//! of the note's, so it never saves.

use crate::app::probe;
use crate::app::vault::Vault;
use crate::editor::LiveEditor;
use crate::i18n::gettext;
use crate::note_header::{NoteHeader, TitleEvent};
use burrow_core::doc::{NoteDoc, Opened, ReadOnly, SaveStep, open_note};
use burrow_core::fs::{ContentHash, LineEnding, content_hash, write_note};
use burrow_core::title::is_empty_note;
use relm4::adw;
use relm4::gtk::{self, gdk, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

/// What a save did (FILE-02).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    /// Written to disk.
    Saved,
    /// Nothing to write: unchanged, read-only, or not loaded yet (FILE-03).
    Clean,
    /// The write failed; the note stays dirty (FILE-04).
    Failed,
    /// The file changed on disk: not written. Task 11 shows the banner (E1).
    Conflict,
    /// The file is gone from disk: not written. Task 11 shows the banner.
    Deleted,
}

/// The pane a window shows, shared with the vault so it can save every
/// window before a quit or a vault switch (FILE-04) without going through
/// the window's message queue.
pub type PaneSlot = Rc<RefCell<Option<Pane>>>;

/// The note's text area: the live editor, or for a note over 10 MB (VLT-01)
/// a plain, read-only text view.
enum Body {
    Live(LiveEditor),
    Plain(gtk::TextView),
}

/// The frame-clock and map handlers that start the deferred load. They are
/// disconnected when the pane drops, so a pane replaced before its first
/// frame leaves nothing behind.
#[derive(Default)]
struct LoadHooks {
    map: Option<(glib::WeakRef<gtk::Widget>, glib::SignalHandlerId)>,
    clock: Option<(glib::WeakRef<gdk::FrameClock>, glib::SignalHandlerId)>,
}

impl LoadHooks {
    fn disconnect(&mut self) {
        if let Some((w, id)) = self.map.take()
            && let Some(w) = w.upgrade()
        {
            w.disconnect(id);
        }
        if let Some((c, id)) = self.clock.take()
            && let Some(c) = c.upgrade()
        {
            c.disconnect(id);
        }
    }
}

pub struct Pane {
    rel: PathBuf,
    full: PathBuf,
    doc: Rc<RefCell<NoteDoc>>,
    body: Body,
    header: NoteHeader,
    banner: adw::Banner,
    root: gtk::Box,
    loaded: Rc<Cell<bool>>,
    /// Show Markdown Syntax for this window (ED-06), applied at the load.
    raw: Rc<Cell<bool>>,
    /// The last save was a `Conflict` or `Deleted`: the edits aren't on disk
    /// and nothing has decided what to do about it yet (Task 11).
    stuck: bool,
    /// The user chose Discard (FILE-04): the pane still holds the text that
    /// couldn't be saved, but it won't be written. Cleared when the pane is
    /// replaced (it drops) or reloaded from disk.
    discarded: bool,
    /// The text of the last save that wrote the file, until the window has
    /// looked at the auto-title (NOTE-03): the title follows what is on disk,
    /// never a buffer that failed to save.
    retitle: Option<String>,
    hooks: Rc<RefCell<LoadHooks>>,
}

impl Drop for Pane {
    fn drop(&mut self) {
        self.hooks.borrow_mut().disconnect();
    }
}

/// The pane's start, for the developer trace (`BURROW_TRACE_OPEN=1`).
fn trace_open() -> bool {
    std::env::var_os("BURROW_TRACE_OPEN").is_some()
}

/// The hash of the file as it is now: `None` if it is gone, an error for any
/// other failure to read it.
fn disk_hash(path: &Path) -> io::Result<Option<ContentHash>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(content_hash(&bytes))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Pane {
    /// Read the note and build its pane, without loading the text yet (G17).
    /// `Err` if the file can't be read; the caller keeps what it had.
    /// `on_edit` runs after every edit the user makes (the autosave timer);
    /// `on_title` gets what the title field asks for (NOTE-01).
    pub fn open(
        vault: &Vault,
        rel: &Path,
        raw: bool,
        on_edit: impl Fn() + 'static,
        on_title: impl Fn(TitleEvent) + 'static,
    ) -> io::Result<Pane> {
        let t0 = Instant::now();
        let full = vault.root().join(rel);
        let opened = open_note(&full)?;
        let doc = Rc::new(RefCell::new(NoteDoc::new(full.clone(), &opened)));
        let loaded = Rc::new(Cell::new(false));
        let raw = Rc::new(Cell::new(raw));

        // The text area. A fresh editor, empty until the first paint.
        let (body, view): (Body, gtk::TextView) = match opened.read_only {
            Some(ReadOnly::TooLarge) => {
                let view = gtk::TextView::builder()
                    .editable(false)
                    .cursor_visible(false)
                    .monospace(true)
                    .wrap_mode(gtk::WrapMode::WordChar)
                    .left_margin(24)
                    .right_margin(24)
                    .build();
                (Body::Plain(view.clone()), view)
            }
            read_only => {
                let editor = LiveEditor::new(full.parent().map(PathBuf::from).unwrap_or_default());
                let view: gtk::TextView = editor.view().clone().upcast();
                if read_only.is_some() {
                    view.set_editable(false);
                }
                let (d, l) = (doc.clone(), loaded.clone());
                editor.buffer().connect_changed(move |_| {
                    // The load's own `set_text` is not an edit.
                    if l.get() {
                        d.borrow_mut().edited();
                        on_edit();
                    }
                });
                (Body::Live(editor), view)
            }
        };
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&view)
            .build();
        let header = NoteHeader::new(&scroller, &view);
        header.set_title(&stem(rel), vault.is_auto_titled(rel));
        header.connect_title(on_title);
        if probe::requested().is_some() {
            // The leak probe (BURROW_LEAK_PROBE): weak handles on what must die.
            let (b, v, s, h) = (
                view.buffer().downgrade(),
                view.downgrade(),
                scroller.downgrade(),
                header.widget().downgrade(),
            );
            let mut items: Vec<probe::Tracked> = vec![
                ("buffer", Box::new(move || b.upgrade().is_some())),
                ("view", Box::new(move || v.upgrade().is_some())),
                ("scroller", Box::new(move || s.upgrade().is_some())),
                ("header", Box::new(move || h.upgrade().is_some())),
            ];
            if let Body::Live(e) = &body {
                let w = e.downgrade();
                items.push(("editor", Box::new(move || w.upgrade().is_some())));
            }
            probe::track(items);
        }

        let banner = adw::Banner::builder().revealed(false).build();
        match opened.read_only {
            Some(ReadOnly::NotUtf8) => {
                banner.set_title(&gettext(
                    "This note isn't valid UTF-8 text, so Burrow won't edit it.",
                ));
                banner.add_css_class("error");
                banner.set_revealed(true);
            }
            Some(ReadOnly::TooLarge) => {
                banner.set_title(&gettext("This note is too large to edit in Burrow."));
                banner.set_revealed(true);
            }
            None => {}
        }
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .build();
        root.append(&banner);
        root.append(header.widget());

        let pane = Pane {
            rel: rel.to_path_buf(),
            full,
            doc,
            body,
            header,
            banner,
            root,
            loaded,
            raw,
            stuck: false,
            discarded: false,
            retitle: None,
            hooks: Rc::new(RefCell::new(LoadHooks::default())),
        };
        pane.defer_load(opened, t0);
        Ok(pane)
    }

    /// G17: load once the empty view has been laid out and painted. The pane
    /// isn't in a window yet, so this waits for it to be mapped, then for the
    /// frame clock's next paint.
    fn defer_load(&self, opened: Opened, t0: Instant) {
        let job = Rc::new(RefCell::new(Some(LoadJob {
            text: opened.text,
            ending: opened.ending,
            body: match &self.body {
                Body::Live(e) => WeakBody::Live(e.downgrade()),
                Body::Plain(v) => WeakBody::Plain(v.downgrade()),
            },
            loaded: self.loaded.clone(),
            raw: self.raw.clone(),
            rel: self.rel.clone(),
            t0,
        })));
        let hooks = self.hooks.clone();
        let arm = {
            let hooks = hooks.clone();
            move |w: &gtk::Widget| {
                let Some(clock) = w.frame_clock() else { return };
                let (job, hooks2) = (job.clone(), hooks.clone());
                let id = clock.connect_after_paint(move |c| {
                    // Once: the first frame with the empty pane in it.
                    hooks2.borrow_mut().disconnect();
                    if let Some(job) = job.borrow_mut().take() {
                        job.run(c);
                    }
                });
                hooks.borrow_mut().clock = Some((clock.downgrade(), id));
            }
        };
        if self.root.is_mapped() {
            arm(self.root.upcast_ref());
        } else {
            let hooks2 = hooks.clone();
            let id = self.root.connect_map(move |w| {
                if let Some((mw, id)) = hooks2.borrow_mut().map.take()
                    && let Some(mw) = mw.upgrade()
                {
                    mw.disconnect(id);
                }
                arm(w.upcast_ref());
            });
            hooks.borrow_mut().map = Some((self.root.upcast_ref::<gtk::Widget>().downgrade(), id));
        }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.root.upcast_ref()
    }

    pub fn rel(&self) -> &Path {
        &self.rel
    }

    /// The note's name: its file name without `.md`.
    pub fn name(&self) -> String {
        stem(&self.rel)
    }

    pub fn header(&self) -> &NoteHeader {
        &self.header
    }

    /// The banner above the note. Task 11 shows the conflict and deleted
    /// banners (E1) here.
    #[allow(dead_code)] // Task 11
    pub fn banner(&self) -> &adw::Banner {
        &self.banner
    }

    pub fn grab_focus(&self) {
        match &self.body {
            Body::Live(e) => {
                e.view().grab_focus();
            }
            Body::Plain(v) => {
                v.grab_focus();
            }
        }
    }

    /// The note was renamed or moved (Task 10, Task 11).
    pub fn set_rel(&mut self, vault: &Vault, rel: &Path) {
        self.rel = rel.to_path_buf();
        self.full = vault.root().join(rel);
        self.doc.borrow_mut().set_path(self.full.clone());
        self.header.set_title(&stem(rel), vault.is_auto_titled(rel));
    }

    /// The buffer's text, once it has loaded (a plain, too-large note has
    /// none).
    pub fn text(&self) -> Option<String> {
        match &self.body {
            Body::Live(e) if self.loaded.get() => Some(e.text()),
            _ => None,
        }
    }

    /// What a save wrote since this was last asked (NOTE-03).
    pub fn take_retitle(&mut self) -> Option<String> {
        self.retitle.take()
    }

    /// NOTE-03: the buffer holds nothing (whitespace, no front matter), the
    /// pane loaded it, and the user hasn't given its text up.
    pub fn is_blank(&self) -> bool {
        !self.discarded && self.text().is_some_and(|t| is_empty_note(&t))
    }

    /// ED-06 for this window.
    pub fn set_raw(&self, raw: bool) {
        self.raw.set(raw);
        if self.loaded.get()
            && let Body::Live(e) = &self.body
        {
            e.set_raw(raw);
        }
    }

    /// Whether leaving needs the user to decide: a write failed (FILE-04), or
    /// the note can't be written because the file changed or went (Task 11
    /// replaces that with the banners).
    pub fn needs_decision(&self) -> bool {
        let d = self.doc.borrow();
        !self.discarded && d.is_dirty() && (d.save_failed() || self.stuck)
    }

    /// The user gave up the unsaved changes (FILE-04 Discard). The pane isn't
    /// made clean, because it may stay on show (the open that follows can
    /// fail): it just won't write. Whoever keeps the pane calls
    /// `reload_from_disk`.
    pub fn discard(&mut self) {
        self.discarded = true;
    }

    pub fn is_discarded(&self) -> bool {
        self.discarded
    }

    /// Replace the text with what is on disk, for a pane that stays on show
    /// after a Discard. If the file can't be read the discard is withdrawn,
    /// so the unsaved changes are asked about again.
    pub fn reload_from_disk(&mut self) {
        match open_note(&self.full) {
            Ok(opened) => self.reload(opened),
            Err(e) => {
                eprintln!("burrow: can't reload {}: {e}", self.full.display());
                self.discarded = false;
            }
        }
    }

    /// Put `opened` (the file, re-read) in the editor. It isn't an edit: the
    /// document takes the new hash and ending and is clean (Task 11's
    /// Reload uses this too).
    pub fn reload(&mut self, opened: Opened) {
        self.loaded.set(false);
        match &self.body {
            Body::Live(e) => {
                e.load(&opened.text);
                e.set_newline(opened.ending.newline());
                if self.raw.get() {
                    e.set_raw(true);
                }
            }
            Body::Plain(v) => v.buffer().set_text(&opened.text),
        }
        self.doc.borrow_mut().reloaded(&opened);
        self.stuck = false;
        self.discarded = false;
        self.loaded.set(true);
    }

    /// FILE-02: save if the note changed. Checks the file against the last
    /// version this pane read or wrote immediately before writing, and never
    /// writes an unchanged note (FILE-03).
    pub fn save(&mut self, vault: &Vault) -> SaveOutcome {
        if self.discarded {
            return SaveOutcome::Clean;
        }
        let Some(text) = self.text_to_save() else {
            return SaveOutcome::Clean;
        };
        let disk = match disk_hash(&self.full) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("burrow: can't read {}: {e}", self.full.display());
                self.doc.borrow_mut().write_failed();
                return SaveOutcome::Failed;
            }
        };
        let step = self.doc.borrow().prepare_save(&text, disk);
        match step {
            SaveStep::Clean | SaveStep::ReadOnly => {
                // An edit that was undone: nothing is unsaved.
                self.doc.borrow_mut().mark_clean();
                self.stuck = false;
                SaveOutcome::Clean
            }
            SaveStep::Write { text, hash } => self.write(vault, &text, hash),
            SaveStep::Conflict => {
                eprintln!(
                    "burrow: {} changed on disk; not saved (Task 11 shows the banner)",
                    self.rel.display()
                );
                self.stuck = true;
                SaveOutcome::Conflict
            }
            SaveStep::Deleted => {
                eprintln!(
                    "burrow: {} is gone from disk; not saved (Task 11 shows the banner)",
                    self.rel.display()
                );
                self.stuck = true;
                SaveOutcome::Deleted
            }
        }
    }

    /// Keep Mine (E1) and re-creating a deleted note: write the buffer
    /// without the disk checks. Task 11 calls this from the banners' buttons,
    /// after `save` returned `Conflict` or `Deleted`.
    #[allow(dead_code)] // Task 11
    pub fn save_forced(&mut self, vault: &Vault) -> SaveOutcome {
        let Some(text) = self.text_to_save() else {
            return SaveOutcome::Clean;
        };
        let step = self.doc.borrow().prepare_forced_save(&text);
        match step {
            SaveStep::Write { text, hash } => self.write(vault, &text, hash),
            _ => SaveOutcome::Clean,
        }
    }

    /// The buffer's text if there is something that may need saving.
    fn text_to_save(&self) -> Option<String> {
        if !self.loaded.get() || !self.doc.borrow().is_dirty() {
            return None;
        }
        match &self.body {
            Body::Live(e) => Some(e.text()),
            Body::Plain(_) => None,
        }
    }

    fn write(&mut self, vault: &Vault, text: &str, hash: ContentHash) -> SaveOutcome {
        match write_note(&self.full, text) {
            Ok(()) => {
                self.doc.borrow_mut().wrote(hash);
                // Before the watcher can see the write (VLT-08).
                vault.note_written(&self.rel, hash);
                self.stuck = false;
                self.retitle = Some(text.to_string());
                SaveOutcome::Saved
            }
            Err(e) => {
                eprintln!("burrow: can't save {}: {e}", self.full.display());
                self.doc.borrow_mut().write_failed();
                SaveOutcome::Failed
            }
        }
    }
}

/// The note's name: its file name without `.md`.
fn stem(rel: &Path) -> String {
    rel.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

enum WeakBody {
    Live(crate::editor::WeakEditor),
    Plain(glib::WeakRef<gtk::TextView>),
}

/// What the first paint does: load the text.
struct LoadJob {
    text: String,
    ending: LineEnding,
    body: WeakBody,
    loaded: Rc<Cell<bool>>,
    raw: Rc<Cell<bool>>,
    rel: PathBuf,
    t0: Instant,
}

impl LoadJob {
    fn run(self, clock: &gdk::FrameClock) {
        let t_load = Instant::now();
        match &self.body {
            WeakBody::Live(e) => {
                let Some(e) = e.upgrade() else { return };
                e.load(&self.text);
                // After the load, which must keep the file's text exactly
                // (FILE-01).
                e.set_newline(self.ending.newline());
                if self.raw.get() {
                    e.set_raw(true);
                }
            }
            WeakBody::Plain(v) => {
                let Some(v) = v.upgrade() else { return };
                v.buffer().set_text(&self.text);
            }
        }
        self.loaded.set(true);
        if trace_open() {
            // PERF-03: the text is on screen at the next frame's paint.
            let (t0, rel) = (self.t0, self.rel);
            let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;
            let id = Rc::new(Cell::new(None::<glib::SignalHandlerId>));
            let id2 = id.clone();
            let h = clock.connect_after_paint(move |c| {
                if let Some(h) = id2.take() {
                    c.disconnect(h);
                }
                eprintln!(
                    "burrow: open {}: load {load_ms:.1} ms, content frame {:.1} ms after the pane was built",
                    rel.display(),
                    t0.elapsed().as_secs_f64() * 1000.0
                );
            });
            id.set(Some(h));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_hash_tells_changed_from_gone() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("n.md");
        assert_eq!(disk_hash(&f).unwrap(), None);
        std::fs::write(&f, "a").unwrap();
        let a = disk_hash(&f).unwrap();
        assert_eq!(a, Some(content_hash(b"a")));
        std::fs::write(&f, "b").unwrap();
        assert_ne!(disk_hash(&f).unwrap(), a);
        // A folder where a file should be is an error, not "gone".
        assert!(disk_hash(dir.path()).is_err());
    }

    #[test]
    fn names_are_stems() {
        assert_eq!(stem(Path::new("Sub/My note.md")), "My note");
    }
}
