//! The vault on disk: scanning, classification and natural sort (VLT-01, NAV-01).

pub mod state;
mod tree;
pub mod watch;

use std::cmp::Ordering;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub use tree::{PARSER_STACK, move_under, read_all, under};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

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

/// `p` re-prefixed from `from` onto `to` if it is `from` or lies under it
/// (component-wise: "ab" is not under "a").
pub fn reprefix(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = p.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() {
        to.to_path_buf()
    } else {
        to.join(rest)
    })
}

/// Extension exactly `md`, in any case (`.MD` counts, `.markdown` doesn't).
pub fn is_note_path(p: &Path) -> bool {
    has_extension(p, |e| e.eq_ignore_ascii_case("md"))
}

/// The extensions an image file has (ED-11, ED-18), lower-case.
pub const IMAGE_EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp"];

pub fn is_image_path(p: &Path) -> bool {
    has_extension(p, |e| {
        IMAGE_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x))
    })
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

/// How the vault sees the file at `full` (`path` is its vault-relative name),
/// or `None` if it can't be read (gone, or not allowed). A symlink is
/// classified by its target (size included); a broken one is `Other`.
fn classify(full: &Path, path: PathBuf) -> Option<Entry> {
    let meta = fs::symlink_metadata(full).ok()?;
    let symlink = meta.file_type().is_symlink();
    let target = if symlink {
        fs::metadata(full).ok()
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
    Some(Entry {
        path,
        kind,
        symlink,
    })
}

/// The one entry at `rel` (not what is inside it), as `scan` would list it;
/// `None` if nothing is there or it is hidden (VLT-08: the watcher checks
/// what a change left behind).
pub fn entry_at(root: &Path, rel: &Path) -> Option<Entry> {
    if rel.as_os_str().is_empty() || rel.components().any(|c| is_hidden_name(c.as_os_str())) {
        return None;
    }
    classify(&root.join(rel), rel.to_path_buf())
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
        let Some(entry) = classify(&item.path(), path.clone()) else {
            continue;
        };
        let is_folder = entry.kind == EntryKind::Folder;
        out.push(entry);
        if is_folder {
            walk(root, &path, out, false)?;
        }
    }
    Ok(())
}

/// Case- and accent-insensitive, digit runs compared as numbers (`note 2` <
/// `note 10`, `Äpfel` beside `apfel`). Names equal after folding order by
/// shorter remainder, then lowercase text, then bytes, so the order is total
/// and stable.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    natural_cmp_folded(&fold(a), &fold(b), a, b)
}

/// Decompose, drop combining marks, lowercase.
fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// `natural_cmp` with the folds precomputed (`fa` of `a`, `fb` of `b`).
fn natural_cmp_folded(fa: &str, fb: &str, a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (fa, fb);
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
    x.len()
        .cmp(&y.len())
        .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
        .then_with(|| a.cmp(b))
}

fn split_digits(s: &str) -> (&str, &str) {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    s.split_at(end)
}

/// Depth-first order: in each folder, subfolders first, then the rest, each
/// group by `natural_cmp` on the name.
pub fn sort_entries(entries: &mut [Entry]) {
    /// Per path component: (is not a folder, name, folded name). Every parent
    /// component is a folder, the last is as classified.
    type Key = Vec<(bool, String, String)>;
    fn key(e: &Entry) -> Key {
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
            .map(|(i, n)| {
                let folded = fold(&n);
                (i == last && leaf_is_file, n, folded)
            })
            .collect()
    }
    let mut keyed: Vec<(Key, Entry)> = entries.iter().cloned().map(|e| (key(&e), e)).collect();
    keyed.sort_by(|(a, _), (b, _)| {
        for ((ta, na, fa), (tb, nb, fb)) in a.iter().zip(b) {
            let ord = ta.cmp(tb).then_with(|| natural_cmp_folded(fa, fb, na, nb));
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
