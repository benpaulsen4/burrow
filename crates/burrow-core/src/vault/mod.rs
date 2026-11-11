//! The vault on disk: scanning, classification and natural sort (VLT-01, NAV-01).

// Submodules (`pub mod state;`, `pub mod watch;`) are declared here.

use std::cmp::Ordering;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Notes bigger than this open read-only or not at all (`large`).
pub const LARGE_NOTE_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Folder,
    Note { large: bool },
    Image,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Relative to the vault root.
    pub path: PathBuf,
    pub kind: EntryKind,
    pub symlink: bool,
}

/// Dot-files and dot-folders (`.burrow`, `.obsidian`, `.trash`, …) are not
/// part of the vault.
pub fn is_hidden_name(name: &OsStr) -> bool {
    name.as_encoded_bytes().first() == Some(&b'.')
}

fn has_extension(p: &Path, matches: impl Fn(&str) -> bool) -> bool {
    p.extension().and_then(OsStr::to_str).is_some_and(matches)
}

/// Extension exactly `md`, in any case (`.MD` counts, `.markdown` doesn't).
pub fn is_note_path(p: &Path) -> bool {
    has_extension(p, |e| e.eq_ignore_ascii_case("md"))
}

pub fn is_image_path(p: &Path) -> bool {
    const EXTS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp"];
    has_extension(p, |e| EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The whole vault, sorted.
pub fn scan(root: &Path) -> io::Result<Vec<Entry>> {
    scan_folder(root, Path::new(""))
}

/// One folder of the vault, recursively; paths stay vault-relative. An
/// unreadable `rel` is an error, an unreadable folder below it is skipped.
pub fn scan_folder(root: &Path, rel: &Path) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    walk(root, rel, &mut out, true)?;
    sort_entries(&mut out);
    Ok(out)
}

fn walk(root: &Path, rel: &Path, out: &mut Vec<Entry>, top: bool) -> io::Result<()> {
    let dir = match fs::read_dir(root.join(rel)) {
        Ok(d) => d,
        Err(e) if top => return Err(e),
        Err(_) => return Ok(()),
    };
    for item in dir {
        let Ok(item) = item else { continue };
        let name = item.file_name();
        if is_hidden_name(&name) {
            continue;
        }
        let path = rel.join(&name);
        let Ok(meta) = fs::symlink_metadata(item.path()) else {
            continue;
        };
        let symlink = meta.file_type().is_symlink();
        // A symlink is classified by its target (size included); a broken
        // one is `Other`.
        let target = if symlink {
            fs::metadata(item.path()).ok()
        } else {
            Some(meta)
        };
        let kind = match &target {
            Some(m) if m.is_dir() && !symlink => EntryKind::Folder,
            Some(m) if m.is_file() && is_note_path(&path) => EntryKind::Note {
                large: m.len() > LARGE_NOTE_BYTES,
            },
            Some(m) if m.is_file() && is_image_path(&path) => EntryKind::Image,
            _ => EntryKind::Other,
        };
        let is_folder = kind == EntryKind::Folder;
        out.push(Entry {
            path: path.clone(),
            kind,
            symlink,
        });
        if is_folder {
            walk(root, &path, out, false)?;
        }
    }
    Ok(())
}

/// Case-insensitive, digit runs compared as numbers (`note 2` < `note 10`).
/// Names that differ only in case or leading zeros fall back to a byte
/// comparison, so the order is total and stable.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (la, lb) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (la.as_str(), lb.as_str());
    while let (Some(cx), Some(cy)) = (x.chars().next(), y.chars().next()) {
        if cx.is_ascii_digit() && cy.is_ascii_digit() {
            let (nx, rx) = split_digits(x);
            let (ny, ry) = split_digits(y);
            let (tx, ty) = (nx.trim_start_matches('0'), ny.trim_start_matches('0'));
            let ord = tx.len().cmp(&ty.len()).then_with(|| tx.cmp(ty));
            if ord != Ordering::Equal {
                return ord;
            }
            (x, y) = (rx, ry);
        } else {
            if cx != cy {
                return cx.cmp(&cy);
            }
            (x, y) = (&x[cx.len_utf8()..], &y[cy.len_utf8()..]);
        }
    }
    x.len().cmp(&y.len()).then_with(|| a.cmp(b))
}

fn split_digits(s: &str) -> (&str, &str) {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    s.split_at(end)
}

/// Depth-first order: in each folder, subfolders first, then the rest, each
/// group by `natural_cmp` on the name.
pub fn sort_entries(entries: &mut [Entry]) {
    /// (is not a folder, name) per path component; every parent component is
    /// a folder, the last is as classified.
    fn key(e: &Entry) -> Vec<(bool, String)> {
        let names: Vec<String> = e
            .path
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let last = names.len().saturating_sub(1);
        let leaf_is_file = e.kind != EntryKind::Folder;
        names
            .into_iter()
            .enumerate()
            .map(|(i, n)| (i == last && leaf_is_file, n))
            .collect()
    }
    let mut keyed: Vec<(Vec<(bool, String)>, Entry)> =
        entries.iter().cloned().map(|e| (key(&e), e)).collect();
    keyed.sort_by(|(a, _), (b, _)| {
        for ((fa, na), (fb, nb)) in a.iter().zip(b) {
            let ord = fa.cmp(fb).then_with(|| natural_cmp(na, nb));
            if ord != Ordering::Equal {
                return ord;
            }
        }
        a.len().cmp(&b.len())
    });
    for (slot, (_, e)) in entries.iter_mut().zip(keyed) {
        *slot = e;
    }
}
