//! Times the watcher: first-batch delivery latency for 4 of the 15 operations
//! `tests/watch.rs` covers, and the cost of starting a watch on a big vault
//! (VLT-08). Prints numbers and asserts nothing; the event shapes are checked by `tests/watch.rs`.
//!
//! Run with `cargo run --release -p burrow-core --example watch_bench`.
use burrow_core::vault::watch::{Change, VaultWatcher};
use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Time from `act` to the first delivered batch, and what came of it.
fn latency(setup: impl Fn(&Path), act: impl Fn(&Path)) -> (Duration, Vec<Change>) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    setup(&root);
    let (tx, rx) = mpsc::channel();
    let _w = VaultWatcher::start(&root, move |c| tx.send((Instant::now(), c)).unwrap()).unwrap();
    let t0 = Instant::now();
    act(&root);
    let mut all = Vec::new();
    let mut first = None;
    while let Ok((at, c)) = rx.recv_timeout(Duration::from_millis(700)) {
        first.get_or_insert(at - t0);
        all.extend(c);
    }
    (first.unwrap_or_default(), all)
}

/// A case: its name, how to set the vault up, and what to do to it.
type Case<'a> = (&'a str, &'a dyn Fn(&Path), &'a dyn Fn(&Path));

fn main() {
    let note = |r: &Path| fs::write(r.join("a.md"), "x").unwrap();
    let cases: [Case; 4] = [
        ("create", &|_| {}, &note),
        ("rename", &note, &|r| {
            fs::rename(r.join("a.md"), r.join("b.md")).unwrap()
        }),
        ("write_atomic over a note", &note, &|r| {
            burrow_core::fs::write_atomic(&r.join("a.md"), "new").unwrap()
        }),
        ("remove", &note, &|r| {
            fs::remove_file(r.join("a.md")).unwrap()
        }),
    ];
    let mut worst = Duration::ZERO;
    for (name, setup, act) in cases {
        let (lat, got) = latency(setup, act);
        println!("{name:<28} {:>4} ms  {got:?}", lat.as_millis());
        worst = worst.max(lat);
    }
    println!("worst first-batch latency: {} ms", worst.as_millis());

    // One inotify watch per folder, added by walking the tree on the
    // calling thread.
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
}
