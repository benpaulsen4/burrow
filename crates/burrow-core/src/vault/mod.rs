//! The vault on disk: scanning, classification and natural sort (VLT-01, NAV-01).

pub mod state;
mod tree;
pub mod watch;

use std::cmp::Ordering;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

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

/// Where `p` goes under the move `pairs` (each `(from, to)`, applied to the
/// paths as they were, never one after another): the pair with the deepest
/// `from` that `p` is at or under, so a note listed on its own beats its
/// folder's move. `None` when no pair covers `p`. Of two equal `from`s the
/// later wins.
pub fn remap_longest(p: &Path, pairs: &[(PathBuf, PathBuf)]) -> Option<PathBuf> {
    pairs
        .iter()
        .filter(|(from, _)| p.starts_with(from))
        .max_by_key(|(from, _)| from.components().count())
        .and_then(|(from, to)| reprefix(p, from, to))
}

/// `p` with `.` and `..` worked out, without touching the disk. A `..` with
/// nothing to cancel is kept, so a path that climbs out of where it started
/// begins with `..`.
pub(crate) fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                _ => out.push(".."),
            },
            c => out.push(c.as_os_str()),
        }
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(a: &str, b: &str) -> (PathBuf, PathBuf) {
        (PathBuf::from(a), PathBuf::from(b))
    }

    #[test]
    fn reprefix_is_component_wise_and_leaves_no_trailing_slash() {
        let p = |p, f, t| reprefix(Path::new(p), Path::new(f), Path::new(t));
        assert_eq!(p("a", "a", "b/c"), Some("b/c".into()));
        assert_eq!(p("a/x/y.md", "a", "b"), Some("b/x/y.md".into()));
        assert_eq!(p("ab/x.md", "a", "b"), None);
        assert_eq!(p("x.md", "a", "b"), None);
        // The item itself, onto a path with no parent: no stray separator.
        assert_eq!(
            p("a.md", "a.md", "Z/b.md").unwrap().to_str(),
            Some("Z/b.md")
        );
    }

    #[test]
    fn remap_longest_picks_the_deepest_from_in_either_order() {
        let folder_then_file = [pair("f", "g"), pair("f/a.md", "f/b.md")];
        let file_then_folder = [pair("f/a.md", "f/b.md"), pair("f", "g")];
        for pairs in [&folder_then_file, &file_then_folder] {
            let m = |p| remap_longest(Path::new(p), pairs);
            assert_eq!(m("f/a.md"), Some("f/b.md".into()));
            assert_eq!(m("f/c.md"), Some("g/c.md".into()));
            assert_eq!(m("f"), Some("g".into()));
            assert_eq!(m("f/deep/c.md"), Some("g/deep/c.md".into()));
        }
    }

    #[test]
    fn remap_longest_is_none_when_no_pair_covers_the_path() {
        let pairs = [pair("f1", "g1")];
        assert_eq!(remap_longest(Path::new("x.md"), &pairs), None);
        // A sibling that merely shares the string prefix is not beneath it.
        assert_eq!(remap_longest(Path::new("f10/a.md"), &pairs), None);
        assert_eq!(remap_longest(Path::new("f1/a.md"), &[]), None);
    }

    #[test]
    fn remap_longest_moves_the_item_itself_without_a_trailing_slash() {
        let pairs = [pair("a.md", "Z/b.md")];
        let got = remap_longest(Path::new("a.md"), &pairs).unwrap();
        assert_eq!(got.to_str(), Some("Z/b.md"));
    }

    #[test]
    fn remap_longest_applies_every_pair_to_the_paths_as_they_were() {
        let swap = [pair("a.md", "b.md"), pair("b.md", "a.md")];
        assert_eq!(remap_longest(Path::new("a.md"), &swap), Some("b.md".into()));
        assert_eq!(remap_longest(Path::new("b.md"), &swap), Some("a.md".into()));
        let chain = [pair("a.md", "b.md"), pair("b.md", "c.md")];
        assert_eq!(
            remap_longest(Path::new("a.md"), &chain),
            Some("b.md".into())
        );
        assert_eq!(
            remap_longest(Path::new("b.md"), &chain),
            Some("c.md".into())
        );
        assert_eq!(remap_longest(Path::new("c.md"), &chain), None);
    }

    #[test]
    fn remap_longest_gives_the_later_of_two_equal_froms() {
        let pairs = [pair("a.md", "x.md"), pair("a.md", "y.md")];
        assert_eq!(
            remap_longest(Path::new("a.md"), &pairs),
            Some("y.md".into())
        );
    }

    #[test]
    fn lexical_resolves_dots_without_touching_the_disk() {
        let l = |p: &str| lexical(Path::new(p));
        assert_eq!(l(""), Path::new(""));
        assert_eq!(l("a/./b"), Path::new("a/b"));
        assert_eq!(l("a/../b"), Path::new("b"));
        assert_eq!(l("a/b/../../c"), Path::new("c"));
        assert_eq!(l("a/b/"), Path::new("a/b"));
        assert_eq!(l("/v/n/../m.md"), Path::new("/v/m.md"));
    }

    #[test]
    fn lexical_keeps_every_leading_parent() {
        let l = |p: &str| lexical(Path::new(p));
        assert_eq!(l("../x"), Path::new("../x"));
        assert_eq!(l("a/../../x"), Path::new("../x"));
        assert_eq!(l("../../x"), Path::new("../../x"));
        assert_eq!(l("../x/.."), Path::new(".."));
        assert_eq!(l("../x/../.."), Path::new("../.."));
        assert_eq!(l("../.."), Path::new("../.."));
    }

    #[test]
    fn lexical_does_not_climb_above_the_root() {
        assert_eq!(lexical(Path::new("/..")), Path::new("/.."));
    }
}
