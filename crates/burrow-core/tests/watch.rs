//! The event shapes `burrow_core::vault::watch` hands the app (VLT-08). Real
//! inotify on a temp folder; delivery latency and start cost are timed by
//! `examples/watch_bench.rs`, not asserted here.
//!
//! Each test makes its own temp vault (and its own watcher), so they run in
//! parallel without sharing a path.
use burrow_core::vault::watch::{Change, VaultWatcher};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

struct Probe {
    _w: VaultWatcher,
    rx: mpsc::Receiver<Vec<Change>>,
    root: PathBuf,
    _dir: tempfile::TempDir,
}

fn probe(setup: impl Fn(&Path)) -> Probe {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    setup(&root);
    let (tx, rx) = mpsc::channel();
    let w = VaultWatcher::start(&root, move |c| tx.send(c).unwrap()).unwrap();
    Probe {
        _w: w,
        rx,
        root,
        _dir: dir,
    }
}

impl Probe {
    /// Everything delivered within 700 ms of quiet after `act`.
    fn run(&self, act: impl Fn(&Path)) -> Vec<Change> {
        act(&self.root);
        let mut all = Vec::new();
        while let Ok(c) = self.rx.recv_timeout(Duration::from_millis(700)) {
            all.extend(c);
        }
        all
    }
}

/// Set up a vault, watch it, do `act`, and expect exactly `want`.
fn check(setup: impl Fn(&Path), act: impl Fn(&Path), want: Vec<Change>) {
    let got = probe(setup).run(act);
    assert_eq!(got, want);
}

/// A fresh folder outside the watched vault, to move things in from.
fn outside() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn write_a(r: &Path) {
    fs::write(r.join("a.md"), "x").unwrap();
}

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}
fn present(s: &str, is_dir: bool) -> Change {
    Change::Present { path: p(s), is_dir }
}

#[test]
fn create() {
    check(|_| {}, write_a, vec![present("a.md", false)]);
}

#[test]
fn append_in_place() {
    check(
        write_a,
        |r| {
            use std::io::Write;
            fs::OpenOptions::new()
                .append(true)
                .open(r.join("a.md"))
                .unwrap()
                .write_all(b"y")
                .unwrap()
        },
        vec![present("a.md", false)],
    );
}

#[test]
fn remove() {
    check(
        write_a,
        |r| fs::remove_file(r.join("a.md")).unwrap(),
        vec![Change::Removed(p("a.md"))],
    );
}

#[test]
fn rename() {
    check(
        write_a,
        |r| fs::rename(r.join("a.md"), r.join("b.md")).unwrap(),
        vec![Change::Renamed {
            from: p("a.md"),
            to: p("b.md"),
        }],
    );
}

#[test]
fn move_across_folders() {
    check(
        |r| {
            fs::create_dir(r.join("f1")).unwrap();
            fs::create_dir(r.join("f2")).unwrap();
            fs::write(r.join("f1/a.md"), "x").unwrap();
        },
        |r| fs::rename(r.join("f1/a.md"), r.join("f2/a.md")).unwrap(),
        vec![Change::Renamed {
            from: p("f1/a.md"),
            to: p("f2/a.md"),
        }],
    );
}

#[test]
fn rename_folder() {
    check(
        |r| {
            fs::create_dir(r.join("f1")).unwrap();
            fs::write(r.join("f1/a.md"), "x").unwrap();
        },
        |r| fs::rename(r.join("f1"), r.join("g1")).unwrap(),
        vec![Change::Renamed {
            from: p("f1"),
            to: p("g1"),
        }],
    );
}

#[test]
fn burrows_write_atomic_over_a_note() {
    check(
        write_a,
        |r| burrow_core::fs::write_atomic(&r.join("a.md"), "new").unwrap(),
        vec![present("a.md", false)],
    );
}

/// An autosave's pre-write check.
#[test]
fn read_then_write_atomic() {
    check(
        write_a,
        |r| {
            let _ = fs::read(r.join("a.md")).unwrap();
            burrow_core::fs::write_atomic(&r.join("a.md"), "new").unwrap()
        },
        vec![present("a.md", false)],
    );
}

/// `a.md` -> `a.md~`, write a new `a.md`, remove the backup.
#[test]
fn vim_style_save() {
    check(
        write_a,
        |r| {
            fs::rename(r.join("a.md"), r.join("a.md~")).unwrap();
            fs::write(r.join("a.md"), "vim").unwrap();
            fs::remove_file(r.join("a.md~")).unwrap();
        },
        vec![present("a.md", false), Change::Removed(p("a.md~"))],
    );
}

/// `.burrow/` and editor swap files.
#[test]
fn dot_files_are_ignored() {
    check(
        |r| fs::create_dir(r.join(".burrow")).unwrap(),
        |r| {
            fs::write(r.join(".burrow/state.json"), "{}").unwrap();
            fs::write(r.join(".a.md.swp"), "s").unwrap();
        },
        vec![],
    );
}

#[test]
fn folder_created_after_the_watch_then_a_file_in_it() {
    check(
        |_| {},
        |r| {
            fs::create_dir(r.join("new")).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            fs::write(r.join("new/n.md"), "x").unwrap();
        },
        vec![present("new", true), present("new/n.md", false)],
    );
}

#[test]
fn move_a_folder_in_from_outside() {
    check(
        |_| {},
        |r| {
            let out = outside();
            let dir = out.path().join("pkg");
            fs::create_dir_all(dir.join("sub")).unwrap();
            fs::write(dir.join("sub/x.md"), "x").unwrap();
            fs::rename(&dir, r.join("moved")).unwrap();
        },
        vec![present("moved", true)],
    );
}

#[test]
fn rename_to_a_dot_name_hides_the_note() {
    check(
        write_a,
        |r| fs::rename(r.join("a.md"), r.join(".a.md")).unwrap(),
        vec![Change::Removed(p("a.md"))],
    );
}

#[test]
fn after_a_folder_rename_new_files_carry_the_new_path() {
    check(
        |r| fs::create_dir_all(r.join("f1/deep")).unwrap(),
        |r| {
            fs::rename(r.join("f1"), r.join("g1")).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            fs::write(r.join("g1/deep/b.md"), "x").unwrap();
        },
        vec![
            Change::Renamed {
                from: p("f1"),
                to: p("g1"),
            },
            present("g1/deep/b.md", false),
        ],
    );
}

#[test]
fn a_folder_moved_in_is_watched_too() {
    check(
        |_| {},
        |r| {
            let out = outside();
            let dir = out.path().join("pkg");
            fs::create_dir_all(dir.join("sub")).unwrap();
            fs::rename(&dir, r.join("moved")).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            fs::write(r.join("moved/sub/y.md"), "x").unwrap();
        },
        vec![present("moved", true), present("moved/sub/y.md", false)],
    );
}

/// `mkdir -p a/b/c && touch a/b/c/deep.md` reports the top folder; whether the
/// file is also reported races the watcher adding its watches, so only the
/// shape is checked: `a` as a folder, and nothing outside `a/`.
#[test]
fn mkdir_p_with_immediate_file() {
    let pr = probe(|_| {});
    let got = pr.run(|r| {
        fs::create_dir_all(r.join("a/b/c")).unwrap();
        fs::write(r.join("a/b/c/deep.md"), "x").unwrap();
    });
    assert!(got.contains(&present("a", true)), "{got:?}");
    for c in &got {
        match c {
            Change::Present { path, .. } => assert!(path.starts_with("a"), "{got:?}"),
            other => panic!("unexpected {other:?} in {got:?}"),
        }
    }
}

/// Prints the debouncer's raw events for a handful of operations, to see what
/// `classify` is given. Run with:
/// `cargo test -p burrow-core --test watch raw_events -- --ignored --nocapture`
#[test]
#[ignore = "diagnostic printer, not a check"]
fn raw_events() {
    use notify::RecursiveMode;
    use notify_debouncer_full::{NoCache, new_debouncer_opt};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::write(root.join("a.md"), "x").unwrap();
    let (tx, rx) = mpsc::channel();
    let mut d = new_debouncer_opt::<_, notify::RecommendedWatcher, _>(
        burrow_core::vault::watch::DEBOUNCE,
        None,
        move |res: notify_debouncer_full::DebounceEventResult| {
            let _ = tx.send(res);
        },
        NoCache,
        notify::Config::default().with_follow_symlinks(false),
    )
    .unwrap();
    d.watch(&root, RecursiveMode::Recursive).unwrap();
    fs::rename(root.join("a.md"), root.join("b.md")).unwrap();
    fs::write(root.join("c.md"), "y").unwrap();
    fs::remove_file(root.join("c.md")).unwrap();
    while let Ok(res) = rx.recv_timeout(Duration::from_millis(700)) {
        match res {
            Ok(events) => {
                for e in events {
                    println!("raw: {:?} {:?} {:?}", e.kind, e.paths, e.attrs.info());
                }
            }
            Err(errs) => println!("raw errors: {errs:?}"),
        }
    }
}
