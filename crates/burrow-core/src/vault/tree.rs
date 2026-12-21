//! What the index and search both do with the vault's files: read every note
//! on worker threads, and move or find a folder's worth of entries in a
//! path-keyed map (PERF-05, VLT-07).

use super::reprefix;
use std::collections::BTreeMap;
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::thread;

/// The stack each reader thread gets. The Markdown parser recurses with the
/// document's nesting, and the default 2 MiB is not enough for a hostile note.
pub const PARSER_STACK: usize = 8 << 20;

/// `read` over `paths`, in order, on up to `threads` threads (at least one),
/// each with [`PARSER_STACK`] bytes of stack. Each path comes back with what
/// was read from it. A worker's panic propagates to the caller.
pub fn read_all<T: Send>(
    paths: &[&PathBuf],
    threads: usize,
    read: impl Fn(&Path) -> T + Sync,
) -> Vec<(PathBuf, T)> {
    let threads = threads.clamp(1, paths.len().max(1));
    let chunk = paths.len().div_ceil(threads).max(1);
    let read = &read;
    thread::scope(|s| {
        let handles: Vec<_> = paths
            .chunks(chunk)
            .map(|paths| {
                thread::Builder::new()
                    .stack_size(PARSER_STACK)
                    .spawn_scoped(s, move || {
                        paths
                            .iter()
                            .map(|p| ((*p).clone(), read(p)))
                            .collect::<Vec<_>>()
                    })
                    .expect("spawn read worker")
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("read worker panicked"))
            .collect()
    })
}

/// `path` itself and every key beneath it, in path order. Component-wise:
/// `a/b` is not under `a/bc`. One range scan: the keys under a path sit
/// together, right after it.
pub fn under<'a, V>(
    map: &'a BTreeMap<PathBuf, V>,
    path: &Path,
) -> impl Iterator<Item = &'a PathBuf> + use<'a, V> {
    let path = path.to_path_buf();
    map.range::<Path, _>((Bound::Included(path.as_path()), Bound::Unbounded))
        .map(|(k, _)| k)
        .take_while(move |k| k.starts_with(&path))
}

/// Takes every entry at or under `from` out of `map` and returns them keyed
/// by their new path under `to`. Whatever was at one of those new paths, or
/// under it, is removed first, so the destination is overwritten. Nothing is
/// inserted: the caller decides what goes back (retitled, dropped for a
/// non-note extension, and so on).
pub fn move_under<V>(map: &mut BTreeMap<PathBuf, V>, from: &Path, to: &Path) -> Vec<(PathBuf, V)> {
    let old: Vec<PathBuf> = under(map, from).cloned().collect();
    let moved: Vec<(PathBuf, V)> = old
        .into_iter()
        .filter_map(|p| Some((reprefix(&p, from, to)?, map.remove(&p)?)))
        .collect();
    for (new, _) in &moved {
        let overwritten: Vec<PathBuf> = under(map, new).cloned().collect();
        for p in overwritten {
            map.remove(&p);
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn map(paths: &[&str]) -> BTreeMap<PathBuf, usize> {
        paths
            .iter()
            .enumerate()
            .map(|(i, p)| (PathBuf::from(p), i))
            .collect()
    }

    fn keys(m: &BTreeMap<PathBuf, usize>) -> Vec<&str> {
        m.keys().map(|p| p.to_str().unwrap()).collect()
    }

    fn under_of(m: &BTreeMap<PathBuf, usize>, path: &str) -> Vec<String> {
        under(m, Path::new(path))
            .map(|p| p.display().to_string())
            .collect()
    }

    #[test]
    fn under_is_by_component_not_by_prefix_text() {
        let m = map(&[
            "a",
            "a/b",
            "a/b/c.md",
            "a/b.md",
            "a/bc",
            "a/bc/d.md",
            "ab.md",
        ]);
        assert_eq!(under_of(&m, "a/b"), ["a/b", "a/b/c.md"]);
        assert_eq!(under_of(&m, "a/bc"), ["a/bc", "a/bc/d.md"]);
        assert_eq!(
            under_of(&m, "a"),
            ["a", "a/b", "a/b/c.md", "a/b.md", "a/bc", "a/bc/d.md"]
        );
    }

    #[test]
    fn under_of_nothing_or_of_the_root() {
        let m = map(&["a/b.md", "c.md"]);
        assert!(under_of(&m, "x").is_empty());
        assert!(under_of(&m, "a/b.md/deeper").is_empty());
        assert_eq!(under_of(&m, ""), ["a/b.md", "c.md"]);
    }

    #[test]
    fn move_under_carries_a_folder_and_leaves_its_sibling() {
        let mut m = map(&["a/x.md", "a/sub/y.md", "ab/z.md", "b/w.md"]);
        let moved = move_under(&mut m, Path::new("a"), Path::new("c/d"));
        let moved: Vec<(String, usize)> = moved
            .into_iter()
            .map(|(p, v)| (p.display().to_string(), v))
            .collect();
        assert_eq!(
            moved,
            [("c/d/sub/y.md".to_string(), 1), ("c/d/x.md".to_string(), 0)]
        );
        assert_eq!(keys(&m), ["ab/z.md", "b/w.md"]);
    }

    #[test]
    fn move_under_a_file_onto_a_file_overwrites_it() {
        let mut m = map(&["a.md", "b.md", "c.md"]);
        let moved = move_under(&mut m, Path::new("a.md"), Path::new("b.md"));
        assert_eq!(moved, [(PathBuf::from("b.md"), 0)]);
        assert_eq!(keys(&m), ["c.md"]);
    }

    #[test]
    fn move_under_a_file_onto_a_folder_overwrites_what_is_in_it() {
        let mut m = map(&["a.md", "b/x.md", "b/sub/y.md", "bc/z.md"]);
        let moved = move_under(&mut m, Path::new("a.md"), Path::new("b"));
        assert_eq!(moved, [(PathBuf::from("b"), 0)]);
        assert_eq!(keys(&m), ["bc/z.md"]);
    }

    #[test]
    fn move_under_a_folder_onto_a_folder_overwrites_the_files_it_lands_on() {
        let mut m = map(&["a/x.md", "a/y.md", "b/x.md", "b/other.md"]);
        let moved = move_under(&mut m, Path::new("a"), Path::new("b"));
        let new: Vec<&Path> = moved.iter().map(|(p, _)| p.as_path()).collect();
        assert_eq!(new, [Path::new("b/x.md"), Path::new("b/y.md")]);
        // What the move didn't land on stays; the caller inserts the rest.
        assert_eq!(keys(&m), ["b/other.md"]);
    }

    #[test]
    fn move_under_into_itself_keeps_every_entry() {
        let mut m = map(&["a/x.md", "a/y.md"]);
        let moved = move_under(&mut m, Path::new("a"), Path::new("a/b"));
        assert_eq!(moved.len(), 2);
        assert!(m.is_empty());
    }

    #[test]
    fn move_under_an_absent_path_returns_nothing_and_changes_nothing() {
        let mut m = map(&["a/x.md", "b.md"]);
        assert!(move_under(&mut m, Path::new("c"), Path::new("b.md")).is_empty());
        assert!(move_under(&mut m, Path::new("a/x"), Path::new("z")).is_empty());
        assert_eq!(keys(&m), ["a/x.md", "b.md"]);
    }

    fn paths(n: usize) -> Vec<PathBuf> {
        (0..n).map(|i| PathBuf::from(format!("n{i}.md"))).collect()
    }

    #[test]
    fn read_all_keeps_path_order_on_any_thread_count() {
        let list = paths(10);
        let refs: Vec<&PathBuf> = list.iter().collect();
        for threads in [0, 1, 3, 10, 64] {
            let got = read_all(&refs, threads, |p| p.display().to_string());
            assert_eq!(got.len(), 10, "{threads} threads");
            for ((path, text), want) in got.iter().zip(&list) {
                assert_eq!(path, want);
                assert_eq!(text, &want.display().to_string());
            }
        }
    }

    #[test]
    fn read_all_with_more_threads_than_paths_reads_each_once() {
        let list = paths(3);
        let refs: Vec<&PathBuf> = list.iter().collect();
        let reads = AtomicUsize::new(0);
        let got = read_all(&refs, 16, |_| reads.fetch_add(1, Ordering::SeqCst));
        assert_eq!(got.len(), 3);
        assert_eq!(reads.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn read_all_of_no_paths_is_empty() {
        for threads in [0, 1, 8] {
            let got = read_all(&[], threads, |_| unreachable!("nothing to read"));
            assert!(got.is_empty());
        }
    }

    #[test]
    fn a_worker_panic_reaches_the_caller() {
        let list = paths(4);
        let refs: Vec<&PathBuf> = list.iter().collect();
        let caught = std::panic::catch_unwind(|| {
            read_all(&refs, 2, |p| {
                assert_ne!(p, Path::new("n3.md"), "boom");
            })
        });
        assert!(caught.is_err());
    }
}
