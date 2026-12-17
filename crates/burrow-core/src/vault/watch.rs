//! Recursive vault watching (VLT-08). GTK-free: the callback runs
//! on the debouncer's thread; the app forwards the batches to the main loop.

use notify::RecursiveMode;
use notify::event::{EventKind, ModifyKind, RenameMode};
use notify_debouncer_full::{
    DebounceEventResult, DebouncedEvent, Debouncer, NoCache, new_debouncer_opt,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{is_hidden_name, remap_longest};

/// How long the debouncer waits for a path to go quiet. Delivery happens
/// this long after the last event plus up to a quarter of it (the tick).
pub const DEBOUNCE: Duration = Duration::from_millis(200);

/// What happened to the vault, in vault-relative paths, dot-paths dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The path exists now and its content may differ from what Burrow last
    /// saw: a new file, an atomic replace (temp + rename, Burrow's own saves
    /// included) or an in-place write. The consumer looks it up: unknown means
    /// added, known means compare the content hash. A folder must be
    /// rescanned: files created in it before its watch was added are never
    /// reported (`mkdir -p a/b && touch a/b/x.md` reports only `a`).
    Present { path: PathBuf, is_dir: bool },
    /// Gone (deleted, or moved out of the vault). For a folder, everything
    /// beneath it went too; no events are sent for the children.
    Removed(PathBuf),
    /// One rename with both ends inside the vault. For a folder the children
    /// moved with it; no events are sent for them.
    Renamed { from: PathBuf, to: PathBuf },
    /// The kernel dropped events (inotify queue overflow): rescan everything.
    Rescan,
}

pub struct VaultWatcher {
    _debouncer: Debouncer<notify::RecommendedWatcher, NoCache>,
}

impl VaultWatcher {
    /// Watch `root` recursively. `on_changes` runs on the debouncer's thread
    /// with each non-empty batch.
    pub fn start(
        root: &Path,
        mut on_changes: impl FnMut(Vec<Change>) + Send + 'static,
    ) -> notify::Result<Self> {
        let root_owned = root.to_path_buf();
        // VLT-01: symlinked folders are not followed (loop risk).
        let config = notify::Config::default().with_follow_symlinks(false);
        let mut debouncer = new_debouncer_opt::<_, notify::RecommendedWatcher, _>(
            DEBOUNCE,
            None,
            move |result: DebounceEventResult| {
                let changes = match result {
                    Ok(events) => classify(&root_owned, &events),
                    // Errors (a watch couldn't be added, the queue overflowed
                    // without a flag) all mean "the picture may be stale".
                    Err(_) => vec![Change::Rescan],
                };
                if !changes.is_empty() {
                    on_changes(changes);
                }
            },
            NoCache,
            config,
        )?;
        debouncer.watch(root, RecursiveMode::Recursive)?;
        Ok(Self {
            _debouncer: debouncer,
        })
    }
}

/// Vault-relative path, or None for the root itself, paths outside it, and
/// anything under a dot-file or dot-folder (VLT-01).
fn relative(root: &Path, p: &Path) -> Option<PathBuf> {
    let rel = p.strip_prefix(root).ok()?;
    if rel.as_os_str().is_empty() || rel.components().any(|c| is_hidden_name(c.as_os_str())) {
        return None;
    }
    Some(rel.to_path_buf())
}

pub fn classify(root: &Path, events: &[DebouncedEvent]) -> Vec<Change> {
    let mut out = Vec::new();
    for e in events {
        if e.need_rescan() {
            out.push(Change::Rescan);
            continue;
        }
        let first = e.paths.first().map(PathBuf::as_path);
        let present = |p: &Path, out: &mut Vec<Change>| {
            if let Some(rel) = relative(root, p) {
                out.push(Change::Present {
                    is_dir: p.is_dir(),
                    path: rel,
                });
            }
        };
        match e.kind {
            EventKind::Create(_) | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Any) => {
                if let Some(p) = first {
                    present(p, &mut out)
                }
            }
            // A rename over a path that had events pending (a read just
            // before an atomic save is enough) is reported as a Remove(Any)
            // tagged "override", then the Create: the file never went away.
            EventKind::Remove(_) if e.attrs.info() == Some("override") => {}
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
                if let Some(rel) = first.and_then(|p| relative(root, p)) {
                    out.push(Change::Removed(rel));
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
                if let Some(p) = first {
                    present(p, &mut out)
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if e.paths.len() == 2 => {
                match (relative(root, &e.paths[0]), relative(root, &e.paths[1])) {
                    (Some(from), Some(to)) => out.push(Change::Renamed { from, to }),
                    // Renamed to a dot-name (hidden): gone, as far as Burrow knows.
                    (Some(from), None) => out.push(Change::Removed(from)),
                    (None, Some(_)) => present(&e.paths[1], &mut out),
                    (None, None) => {}
                }
            }
            // A rename without a cookie pair: judge by whether it's there.
            EventKind::Modify(ModifyKind::Name(_)) => {
                if let Some(p) = first {
                    if p.exists() {
                        present(p, &mut out)
                    } else if let Some(rel) = relative(root, p) {
                        out.push(Change::Removed(rel))
                    }
                }
            }
            // Opens, closes, chmod, atime: never content changes.
            EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(_)) => {}
            EventKind::Any | EventKind::Other | EventKind::Modify(ModifyKind::Other) => {
                out.push(Change::Rescan)
            }
        }
    }
    // A batch can repeat a path (create, then modify): drop adjacent repeats.
    // Non-adjacent repeats are harmless, the consumer handles each idempotently.
    out.dedup();
    // Removed then present again in one batch: it was replaced, not removed.
    let present: Vec<PathBuf> = out
        .iter()
        .filter_map(|c| match c {
            Change::Present { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect();
    out.retain(|c| !matches!(c, Change::Removed(p) if present.contains(p)));
    out
}

/// Where `path` is after a batch's renames, applied simultaneously: each
/// rename moves what was at its `from` (the path itself or anything beneath
/// it) to `to`, judged against the paths as they were before the batch. So
/// the swap `a -> b, b -> a` sends a to b and b to a, and the pair
/// `a -> b, b -> c` sends a to b and b to c. When several renames cover the
/// path (a folder and a note inside it) the longest `from` wins.
///
/// Nested renames in one batch (`f -> g` with `f/a.md -> f/b.md`) lose their
/// order in the debouncer, so no single substitution is right: the result is
/// unspecified, though deterministic and independent of listing order.
/// Callers must check that the remapped path exists and rescan when it
/// doesn't.
pub fn remap(path: &Path, renames: &[(PathBuf, PathBuf)]) -> PathBuf {
    remap_longest(path, renames).unwrap_or_else(|| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(a: &str, b: &str) -> (PathBuf, PathBuf) {
        (PathBuf::from(a), PathBuf::from(b))
    }

    #[test]
    fn relative_drops_the_root_outsiders_and_anything_under_a_dot_name() {
        let root = Path::new("/v");
        let rel = |p: &str| relative(root, Path::new(p));
        assert_eq!(rel("/v/a/b.md"), Some("a/b.md".into()));
        assert_eq!(rel("/v"), None);
        assert_eq!(rel("/elsewhere/a.md"), None);
        assert_eq!(rel("/v/.hidden.md"), None);
        assert_eq!(rel("/v/.burrow/state.json"), None);
        assert_eq!(rel("/v/a/.git/config"), None);
        assert_eq!(rel("/v/a/b.d/c.md"), Some("a/b.d/c.md".into()));
    }

    #[test]
    fn relative_judges_a_name_that_is_not_utf8_by_its_first_byte() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let root = Path::new("/v");
        let name = |b: &[u8]| root.join(OsStr::from_bytes(b));
        assert!(relative(root, &name(b"a\xFF.md")).is_some());
        assert!(relative(root, &name(b"\xFFa.md")).is_some());
        assert!(relative(root, &name(b".\xFF.md")).is_none());
    }

    #[test]
    fn untouched_path_stays() {
        assert_eq!(
            remap(Path::new("x.md"), &[r("a.md", "b.md")]),
            Path::new("x.md")
        );
        assert_eq!(remap(Path::new("x.md"), &[]), Path::new("x.md"));
    }

    #[test]
    fn swap_is_simultaneous() {
        let swap = [r("a.md", "b.md"), r("b.md", "a.md")];
        assert_eq!(remap(Path::new("a.md"), &swap), Path::new("b.md"));
        assert_eq!(remap(Path::new("b.md"), &swap), Path::new("a.md"));
    }

    #[test]
    fn folder_prefix() {
        let m = [r("f1", "g1")];
        assert_eq!(remap(Path::new("f1"), &m), Path::new("g1"));
        assert_eq!(
            remap(Path::new("f1/deep/a.md"), &m),
            Path::new("g1/deep/a.md")
        );
        // A sibling that merely shares the string prefix is not beneath it.
        assert_eq!(remap(Path::new("f10/a.md"), &m), Path::new("f10/a.md"));
    }

    #[test]
    fn chain_in_one_batch() {
        let chain = [r("a.md", "b.md"), r("b.md", "c.md")];
        assert_eq!(remap(Path::new("a.md"), &chain), Path::new("b.md"));
        assert_eq!(remap(Path::new("b.md"), &chain), Path::new("c.md"));
        assert_eq!(remap(Path::new("c.md"), &chain), Path::new("c.md"));
    }

    #[test]
    fn longest_from_wins() {
        let m = [r("f", "g"), r("f/a.md", "f/b.md")];
        assert_eq!(remap(Path::new("f/a.md"), &m), Path::new("f/b.md"));
        assert_eq!(remap(Path::new("f/c.md"), &m), Path::new("g/c.md"));
        let reversed = [r("f/a.md", "f/b.md"), r("f", "g")];
        assert_eq!(remap(Path::new("f/a.md"), &reversed), Path::new("f/b.md"));
        assert_eq!(remap(Path::new("f/c.md"), &reversed), Path::new("g/c.md"));
    }
}
