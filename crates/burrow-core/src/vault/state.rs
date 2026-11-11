//! `.burrow/` settings and state files (VLT-02). Deleting `.burrow/` never
//! loses user content: everything here is preferences and UI memory.

use std::collections::BTreeSet;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::fs::write_atomic;

/// Maximum number of entries kept in `VaultState::recent`.
pub const RECENT_CAP: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum NewNotesIn {
    #[default]
    CurrentFolder,
    VaultRoot,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct VaultSettings {
    pub new_notes_in: NewNotesIn,
    pub attachment_folder: String,
    pub use_obsidian_property_types: bool,
}

impl Default for VaultSettings {
    fn default() -> Self {
        VaultSettings {
            new_notes_in: NewNotesIn::default(),
            attachment_folder: "attachments".into(),
            use_obsidian_property_types: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct WindowState {
    pub note: Option<PathBuf>,
    pub width: i32,
    pub height: i32,
    pub sidebar_shown: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        WindowState {
            note: None,
            width: 1000,
            height: 760,
            sidebar_shown: true,
        }
    }
}

/// All paths are vault-relative with `/` separators.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct VaultState {
    pub auto_titled: BTreeSet<PathBuf>,
    pub windows: Vec<WindowState>,
    pub expanded: BTreeSet<PathBuf>,
    pub recent: Vec<PathBuf>,
}

/// Re-prefix `p` if it is `from` or lies under it (component-wise).
fn reprefix(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = p.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() {
        to.to_path_buf()
    } else {
        to.join(rest)
    })
}

/// A stored path must be relative and free of `..` and root components.
fn is_safe(p: &Path) -> bool {
    !p.as_os_str().is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))
}

impl VaultState {
    pub fn touch_recent(&mut self, note: &Path) {
        self.recent.retain(|p| p != note);
        self.recent.insert(0, note.to_path_buf());
        self.recent.truncate(RECENT_CAP);
    }

    /// The most recent note for which `open` is false (WIN-01 New Window).
    pub fn most_recent_except(&self, open: &dyn Fn(&Path) -> bool) -> Option<&Path> {
        self.recent.iter().map(PathBuf::as_path).find(|p| !open(p))
    }

    /// Re-prefix every stored path at or under `from` onto `to`.
    pub fn rename_path(&mut self, from: &Path, to: &Path) {
        let map = |p: &PathBuf| reprefix(p, from, to).unwrap_or_else(|| p.clone());
        self.auto_titled = self.auto_titled.iter().map(map).collect();
        self.expanded = self.expanded.iter().map(map).collect();
        self.recent = self.recent.iter().map(map).collect();
        self.dedupe_recent();
        for w in &mut self.windows {
            if let Some(n) = &w.note {
                w.note = Some(map(n));
            }
        }
    }

    /// Drop every stored path at or under `path`. A window showing a removed
    /// note stays, with no note.
    pub fn remove_path(&mut self, path: &Path) {
        let under = |p: &PathBuf| p.starts_with(path);
        self.auto_titled.retain(|p| !under(p));
        self.expanded.retain(|p| !under(p));
        self.recent.retain(|p| !under(p));
        for w in &mut self.windows {
            if w.note.as_ref().is_some_and(under) {
                w.note = None;
            }
        }
    }

    /// Remove duplicates from `recent`, keeping the first occurrence.
    fn dedupe_recent(&mut self) {
        let mut seen = BTreeSet::new();
        self.recent.retain(|p| seen.insert(p.clone()));
    }

    /// Drop absolute or escaping paths read from disk, and tidy `recent`.
    fn sanitize(&mut self) {
        self.auto_titled.retain(|p| is_safe(p));
        self.expanded.retain(|p| is_safe(p));
        self.recent.retain(|p| is_safe(p));
        self.dedupe_recent();
        self.recent.truncate(RECENT_CAP);
        for w in &mut self.windows {
            if w.note.as_ref().is_some_and(|p| !is_safe(p)) {
                w.note = None;
            }
        }
    }
}

pub fn burrow_dir(root: &Path) -> PathBuf {
    root.join(".burrow")
}

fn load_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            eprintln!("burrow: ignoring invalid {}: {e}", path.display());
            T::default()
        }),
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                eprintln!("burrow: cannot read {}: {e}", path.display());
            }
            T::default()
        }
    }
}

fn save_json<T: Serialize>(root: &Path, name: &str, value: &T) -> io::Result<()> {
    std::fs::create_dir_all(burrow_dir(root))?;
    let mut text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    text.push('\n');
    write_atomic(&burrow_dir(root).join(name), &text)
}

/// Missing or invalid files load the defaults; an invalid file is left
/// untouched until the next save.
pub fn load_settings(root: &Path) -> VaultSettings {
    load_json(&burrow_dir(root).join("settings.json"))
}

pub fn save_settings(root: &Path, s: &VaultSettings) -> io::Result<()> {
    save_json(root, "settings.json", s)
}

pub fn load_state(root: &Path) -> VaultState {
    let mut s: VaultState = load_json(&burrow_dir(root).join("state.json"));
    s.sanitize();
    s
}

pub fn save_state(root: &Path, s: &VaultState) -> io::Result<()> {
    save_json(root, "state.json", s)
}
