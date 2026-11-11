//! The event shapes `burrow_core::vault::watch` hands the app (VLT-08),
//! with delivery latency. Real inotify on a temp folder.
use burrow_core::vault::watch::{Change, VaultWatcher};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Probe {
    _w: VaultWatcher,
    rx: mpsc::Receiver<(Instant, Vec<Change>)>,
    root: PathBuf,
    _dir: tempfile::TempDir,
}

fn probe(setup: impl Fn(&Path)) -> Probe {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    setup(&root);
    let (tx, rx) = mpsc::channel();
    let w = VaultWatcher::start(&root, move |c| tx.send((Instant::now(), c)).unwrap()).unwrap();
    Probe {
        _w: w,
        rx,
        root,
        _dir: dir,
    }
}

impl Probe {
    /// Everything delivered within `window` after `act`, and the latency of
    /// the first batch.
    fn run(&self, act: impl Fn(&Path)) -> (Vec<Change>, Duration) {
        let t0 = Instant::now();
        act(&self.root);
        let mut all = Vec::new();
        let mut first = None;
        while let Ok((at, c)) = self.rx.recv_timeout(Duration::from_millis(700)) {
            first.get_or_insert(at - t0);
            all.extend(c);
        }
        (all, first.unwrap_or_default())
    }
}

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}
fn present(s: &str, is_dir: bool) -> Change {
    Change::Present { path: p(s), is_dir }
}

#[test]
fn shapes_and_latency() {
    let w = |r: &Path| fs::write(r.join("a.md"), "x").unwrap();
    let mut worst = Duration::ZERO;
    let mut check = |name: &str, setup: &dyn Fn(&Path), act: &dyn Fn(&Path), want: Vec<Change>| {
        let pr = probe(setup);
        let (got, lat) = pr.run(act);
        println!("{name:<40} {:>4} ms  {got:?}", lat.as_millis());
        worst = worst.max(lat);
        assert_eq!(got, want, "{name}");
    };
    check("create", &|_| {}, &w, vec![present("a.md", false)]);
    check(
        "append in place",
        &w,
        &|r| {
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
    check(
        "remove",
        &w,
        &|r| fs::remove_file(r.join("a.md")).unwrap(),
        vec![Change::Removed(p("a.md"))],
    );
    check(
        "rename",
        &w,
        &|r| fs::rename(r.join("a.md"), r.join("b.md")).unwrap(),
        vec![Change::Renamed {
            from: p("a.md"),
            to: p("b.md"),
        }],
    );
    check(
        "move across folders",
        &|r| {
            fs::create_dir(r.join("f1")).unwrap();
            fs::create_dir(r.join("f2")).unwrap();
            fs::write(r.join("f1/a.md"), "x").unwrap();
        },
        &|r| fs::rename(r.join("f1/a.md"), r.join("f2/a.md")).unwrap(),
        vec![Change::Renamed {
            from: p("f1/a.md"),
            to: p("f2/a.md"),
        }],
    );
    check(
        "rename folder",
        &|r| {
            fs::create_dir(r.join("f1")).unwrap();
            fs::write(r.join("f1/a.md"), "x").unwrap();
        },
        &|r| fs::rename(r.join("f1"), r.join("g1")).unwrap(),
        vec![Change::Renamed {
            from: p("f1"),
            to: p("g1"),
        }],
    );
    check(
        "Burrow's write_atomic over a note",
        &w,
        &|r| burrow_core::fs::write_atomic(&r.join("a.md"), "new").unwrap(),
        vec![present("a.md", false)],
    );
    check(
        "read, then write_atomic (an autosave's pre-write check)",
        &w,
        &|r| {
            let _ = fs::read(r.join("a.md")).unwrap();
            burrow_core::fs::write_atomic(&r.join("a.md"), "new").unwrap()
        },
        vec![present("a.md", false)],
    );
    check(
        "vim-style save (a.md -> a.md~, write, rm)",
        &w,
        &|r| {
            fs::rename(r.join("a.md"), r.join("a.md~")).unwrap();
            fs::write(r.join("a.md"), "vim").unwrap();
            fs::remove_file(r.join("a.md~")).unwrap();
        },
        vec![present("a.md", false), Change::Removed(p("a.md~"))],
    );
    check(
        "dot-files ignored (.burrow/, swap)",
        &|r| fs::create_dir(r.join(".burrow")).unwrap(),
        &|r| {
            fs::write(r.join(".burrow/state.json"), "{}").unwrap();
            fs::write(r.join(".a.md.swp"), "s").unwrap();
        },
        vec![],
    );
    check(
        "folder created after the watch, file in it 300 ms later",
        &|_| {},
        &|r| {
            fs::create_dir(r.join("new")).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            fs::write(r.join("new/n.md"), "x").unwrap();
        },
        vec![present("new", true), present("new/n.md", false)],
    );
    check(
        "move a folder in from outside",
        &|_| {},
        &|r| {
            let out = r
                .parent()
                .unwrap()
                .join(format!("burrow-out-{}", std::process::id()));
            fs::create_dir_all(out.join("sub")).unwrap();
            fs::write(out.join("sub/x.md"), "x").unwrap();
            fs::rename(&out, r.join("moved")).unwrap();
        },
        vec![present("moved", true)],
    );
    check(
        "rename to a dot-name (hide)",
        &w,
        &|r| fs::rename(r.join("a.md"), r.join(".a.md")).unwrap(),
        vec![Change::Removed(p("a.md"))],
    );
    check(
        "after a folder rename, new files carry the new path",
        &|r| {
            fs::create_dir_all(r.join("f1/deep")).unwrap();
        },
        &|r| {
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
    check(
        "a folder moved in is watched too",
        &|_| {},
        &|r| {
            let out = r
                .parent()
                .unwrap()
                .join(format!("burrow-in-{}", std::process::id()));
            fs::create_dir_all(out.join("sub")).unwrap();
            fs::rename(&out, r.join("moved")).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            fs::write(r.join("moved/sub/y.md"), "x").unwrap();
        },
        vec![present("moved", true), present("moved/sub/y.md", false)],
    );
    println!("worst first-batch latency: {} ms", worst.as_millis());
    assert!(worst < Duration::from_millis(1000));
}

/// `mkdir -p a/b/c && touch a/b/c/deep.md` reports the top folder; whether the
/// file is also reported races the watcher adding its watches, so only the
/// shape is checked: `a` as a folder, and nothing outside `a/`.
#[test]
fn mkdir_p_with_immediate_file() {
    let pr = probe(|_| {});
    let (got, _) = pr.run(|r| {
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

/// Starting the watch on a big vault: one inotify watch per folder, added by
/// walking the tree on the calling thread.
#[test]
fn start_cost_large_vault() {
    let dir = tempfile::tempdir().unwrap();
    for f in 0..250 {
        let d = dir.path().join(format!("folder {f}/sub"));
        fs::create_dir_all(&d).unwrap();
        for n in 0..20 {
            fs::write(d.join(format!("note {n}.md")), "x").unwrap();
        }
    }
    let t = Instant::now();
    let _w = VaultWatcher::start(dir.path(), |_| {}).unwrap();
    println!(
        "watch start, 500 folders / 5000 notes: {} ms",
        t.elapsed().as_millis()
    );
    assert!(t.elapsed() < Duration::from_secs(5));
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
