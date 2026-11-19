//! A note open in a window: open checks, change detection by content hash,
//! and the decisions about saving and disk changes (spec FILE-01 to FILE-04,
//! VLT-01, VLT-08). Pure logic; the caller does the I/O.

use std::io;
use std::path::{Path, PathBuf};

use crate::fs::{
    ContentHash, LineEnding, content_hash, detect_line_ending, normalize_line_endings,
};

/// Notes larger than this open read-only.
pub use crate::vault::LARGE_NOTE_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOnly {
    NotUtf8,
    TooLarge,
}

#[derive(Clone, Debug)]
pub struct Opened {
    pub text: String,
    pub read_only: Option<ReadOnly>,
    /// Hash of the file's bytes as read.
    pub hash: ContentHash,
    pub ending: LineEnding,
}

/// Read a note and decide whether it may be edited. Invalid UTF-8 or a NUL
/// byte gives `NotUtf8` (text is lossy, a NUL shown as U+FFFD); a valid file over
/// `LARGE_NOTE_BYTES` gives `TooLarge` (FILE-01).
pub fn open_note(path: &Path) -> io::Result<Opened> {
    let bytes = std::fs::read(path)?;
    let hash = content_hash(&bytes);
    let (text, read_only) = match String::from_utf8(bytes) {
        // GTK can't hold a NUL; the note is read-only, so it's never saved.
        Ok(text) if text.contains('\0') => {
            (text.replace('\0', "\u{FFFD}"), Some(ReadOnly::NotUtf8))
        }
        Ok(text) if text.len() as u64 > LARGE_NOTE_BYTES => (text, Some(ReadOnly::TooLarge)),
        Ok(text) => (text, None),
        Err(e) => (
            String::from_utf8_lossy(e.as_bytes()).into_owned(),
            Some(ReadOnly::NotUtf8),
        ),
    };
    let ending = detect_line_ending(&text);
    Ok(Opened {
        text,
        read_only,
        hash,
        ending,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum SaveStep {
    /// Nothing to write: the text equals what was last saved (FILE-03).
    Clean,
    ReadOnly,
    /// Write `text`, then call `NoteDoc::wrote(hash)`.
    Write {
        text: String,
        hash: ContentHash,
    },
    /// The file changed on disk since it was loaded or saved.
    Conflict,
    /// The file is gone from disk.
    Deleted,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DiskStep {
    Ignore,
    Reload,
    Conflict,
    Deleted,
}

pub struct NoteDoc {
    path: PathBuf,
    ending: LineEnding,
    saved: ContentHash,
    dirty: bool,
    failed: bool,
    read_only: Option<ReadOnly>,
}

impl NoteDoc {
    pub fn new(path: PathBuf, opened: &Opened) -> Self {
        Self {
            path,
            ending: opened.ending,
            saved: opened.hash,
            dirty: false,
            failed: false,
            read_only: opened.read_only,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn set_path(&mut self, p: PathBuf) {
        self.path = p;
    }

    pub fn ending(&self) -> LineEnding {
        self.ending
    }

    pub fn read_only(&self) -> Option<ReadOnly> {
        self.read_only
    }

    /// The hash of the bytes this document last read or wrote.
    pub fn saved_hash(&self) -> ContentHash {
        self.saved
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn save_failed(&self) -> bool {
        self.failed
    }

    /// The buffer changed.
    pub fn edited(&mut self) {
        if self.read_only.is_none() {
            self.dirty = true;
        }
    }

    /// Decide what saving `buffer_text` should do. `disk` is the hash of the
    /// file as it is now, or `None` if it no longer exists. Text equal to the
    /// last saved content is always `Clean`, even when the disk differs: an
    /// unchanged note is never written (FILE-03).
    pub fn prepare_save(&self, buffer_text: &str, disk: Option<ContentHash>) -> SaveStep {
        if self.read_only.is_some() {
            return SaveStep::ReadOnly;
        }
        // An unedited buffer is never "changed", even if normalising its
        // line endings (mixed CRLF/LF) would alter the bytes (FILE-03).
        if content_hash(buffer_text.as_bytes()) == self.saved {
            return SaveStep::Clean;
        }
        let text = normalize_line_endings(buffer_text, self.ending).into_owned();
        let hash = content_hash(text.as_bytes());
        if hash == self.saved {
            return SaveStep::Clean;
        }
        match disk {
            None => SaveStep::Deleted,
            Some(d) if d != self.saved => SaveStep::Conflict,
            Some(_) => SaveStep::Write { text, hash },
        }
    }

    /// The write for "Keep Mine" (E1) and for re-creating a deleted file:
    /// skips the conflict, deleted and clean checks. Always `Write`, except
    /// `ReadOnly` for a read-only note. Call it only after `prepare_save`
    /// returned a real `Conflict` or `Deleted`.
    pub fn prepare_forced_save(&self, buffer_text: &str) -> SaveStep {
        if self.read_only.is_some() {
            return SaveStep::ReadOnly;
        }
        let text = normalize_line_endings(buffer_text, self.ending).into_owned();
        let hash = content_hash(text.as_bytes());
        SaveStep::Write { text, hash }
    }

    /// The write succeeded.
    pub fn wrote(&mut self, hash: ContentHash) {
        self.saved = hash;
        self.dirty = false;
        self.failed = false;
    }

    /// The write failed; the note stays dirty (FILE-04).
    pub fn write_failed(&mut self) {
        self.dirty = true;
        self.failed = true;
    }

    /// Call this when `prepare_save` returns `Clean` on a dirty document (an
    /// edit was undone): nothing is unsaved, and any earlier failure is moot.
    pub fn mark_clean(&mut self) {
        self.dirty = false;
        self.failed = false;
    }

    /// What to do about the file's current state on disk (`None` = gone).
    pub fn on_disk(&self, disk: Option<ContentHash>) -> DiskStep {
        match disk {
            None => DiskStep::Deleted,
            Some(d) if d == self.saved => DiskStep::Ignore,
            Some(_) if self.dirty => DiskStep::Conflict,
            Some(_) => DiskStep::Reload,
        }
    }

    /// The file was re-read: adopt its hash, ending and read-only state.
    pub fn reloaded(&mut self, opened: &Opened) {
        self.saved = opened.hash;
        self.ending = opened.ending;
        self.read_only = opened.read_only;
        self.dirty = false;
        self.failed = false;
    }
}
