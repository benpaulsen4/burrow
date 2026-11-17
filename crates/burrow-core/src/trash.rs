//! NOTE-07's pending-trash queue. Pure state: no timers and no GIO. The app
//! drives it with timestamps and does the actual trashing itself.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Each component lower-cased, as NOTE-04 compares names.
fn fold(path: &Path) -> PathBuf {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub id: u64,
    /// Vault-relative.
    pub path: PathBuf,
    pub due: Instant,
}

#[derive(Debug, Default)]
pub struct TrashQueue {
    items: Vec<Pending>,
    next_id: u64,
}

impl TrashQueue {
    pub const DELAY: Duration = Duration::from_secs(6);

    pub fn new() -> Self {
        Self::default()
    }

    /// Queue `path` for trashing at `now + DELAY`. Every item already queued
    /// commits now (a new deletion replaces the toast). Returns the new id
    /// and the items to commit now.
    pub fn push(&mut self, path: PathBuf, now: Instant) -> (u64, Vec<Pending>) {
        let committed = std::mem::take(&mut self.items);
        self.next_id += 1;
        let id = self.next_id;
        self.items.push(Pending {
            id,
            path,
            due: now + Self::DELAY,
        });
        (id, committed)
    }

    /// Cancel a pending trash. `None` if it already committed.
    pub fn undo(&mut self, id: u64) -> Option<Pending> {
        let i = self.items.iter().position(|p| p.id == id)?;
        Some(self.items.remove(i))
    }

    /// Items whose time has come.
    pub fn due(&mut self, now: Instant) -> Vec<Pending> {
        self.take_where(|p| p.due <= now)
    }

    /// Creating `path` commits a pending trash of the same path, or of a
    /// folder containing it, first. Names are compared case-insensitively,
    /// like NOTE-04's taken-name check (`title.rs` folds with `to_lowercase`).
    ///
    /// The app must call this for every path it is about to create: new
    /// notes and folders, and the destination of every rename and move.
    pub fn take_conflicting(&mut self, path: &Path) -> Vec<Pending> {
        let path = fold(path);
        self.take_where(|p| path.starts_with(fold(&p.path)))
    }

    /// On quit, everything commits.
    pub fn drain(&mut self) -> Vec<Pending> {
        std::mem::take(&mut self.items)
    }

    /// Hidden from the sidebar, the index and link resolution while pending
    /// (the path, or anything under it).
    pub fn hides(&self, path: &Path) -> bool {
        self.items.iter().any(|p| path.starts_with(&p.path))
    }

    /// Remap pending paths after a rename or move of `from` to `to`.
    pub fn remap(&mut self, from: &Path, to: &Path) {
        for p in &mut self.items {
            if let Ok(rest) = p.path.strip_prefix(from) {
                // `join("")` would leave a trailing slash on the item itself.
                p.path = if rest.as_os_str().is_empty() {
                    to.to_path_buf()
                } else {
                    to.join(rest)
                };
            }
        }
    }

    fn take_where(&mut self, f: impl Fn(&Pending) -> bool) -> Vec<Pending> {
        let (taken, kept) = std::mem::take(&mut self.items).into_iter().partition(f);
        self.items = kept;
        taken
    }
}

/// How many files are in `dir`, at any depth (NOTE-07's E4: "the N files in
/// it"). Folders aren't counted, and a symlink counts as one file and is
/// not followed. Any file counts, not only notes.
pub fn count_files(dir: &Path) -> std::io::Result<u64> {
    let mut n = 0;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            n += count_files(&entry.path())?;
        } else {
            n += 1;
        }
    }
    Ok(n)
}
