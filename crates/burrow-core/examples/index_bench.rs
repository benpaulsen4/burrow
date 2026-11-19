//! PERF-05 (indexing): `cargo run --release -p burrow-core --example index_bench [-- DIR]`.
//!
//! Writes the 5,000-note fixture vault into DIR (default `target/perf05-vault`,
//! kept between runs), then times `vault::scan` plus `Index::build` five times
//! and prints the median and p95 against the 3 s target. Also prints the first,
//! cold run, the single-threaded build, one 3 KB `update`, and the query times.

use burrow_core::fixture::write_fixture_vault;
use burrow_core::index::Index;
use burrow_core::vault::{self, EntryKind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const TARGET: Duration = Duration::from_secs(3);
const RUNS: usize = 5;

fn files(dir: &Path) -> Vec<PathBuf> {
    vault::scan(dir)
        .unwrap()
        .into_iter()
        .filter(|e| e.kind != EntryKind::Folder)
        .map(|e| e.path)
        .collect()
}

fn stats(mut runs: Vec<Duration>) -> (Duration, Duration) {
    runs.sort();
    // Nearest-rank p95 of a handful of runs is the slowest.
    let p95 = runs[((runs.len() as f64 * 0.95).ceil() as usize - 1).min(runs.len() - 1)];
    (runs[runs.len() / 2], p95)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn main() {
    let dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or("target/perf05-vault".into()),
    );
    if !dir.join("attachments").exists() {
        let t = Instant::now();
        write_fixture_vault(&dir, 5000, 1).unwrap();
        println!(
            "wrote the fixture vault in {:.1} s",
            t.elapsed().as_secs_f64()
        );
    }
    let list = files(&dir);
    let bytes: u64 = list
        .iter()
        .map(|p| std::fs::metadata(dir.join(p)).map_or(0, |m| m.len()))
        .sum();
    println!("{} files, {:.1} MB", list.len(), bytes as f64 / 1e6);

    // The first run is reported on its own: it is the one that reads the disk.
    // (Right after the vault is written it is still in the page cache, so a
    // truly cold run needs `echo 3 | sudo tee /proc/sys/vm/drop_caches` first.)
    let t = Instant::now();
    drop(Index::build(&dir, &files(&dir)));
    println!("first run: {:.0} ms", ms(t.elapsed()));
    let mut full = Vec::new();
    for _ in 0..RUNS {
        let t = Instant::now();
        let list = files(&dir);
        let ix = Index::build(&dir, &list);
        full.push(t.elapsed());
        drop(ix);
    }
    let (median, p95) = stats(full);
    // Spec §6.2: the median meets the target and p95 is within 1.5 times it.
    let verdict = if median < TARGET && p95 < TARGET.mul_f64(1.5) {
        "PASS"
    } else {
        "FAIL"
    };
    println!(
        "PERF-05 scan + build ({} threads): median {:.0} ms, p95 {:.0} ms (target {} ms median, p95 within 1.5x): {verdict}",
        std::thread::available_parallelism().map_or(1, usize::from),
        ms(median),
        ms(p95),
        ms(TARGET),
    );

    let t = Instant::now();
    let single = Index::build_with_threads(&dir, &list, 1);
    println!("build on one thread: {:.0} ms", ms(t.elapsed()));
    drop(single);

    let mut ix = Index::build(&dir, &list);
    let note = list
        .iter()
        .find(|p| {
            std::fs::metadata(dir.join(p)).is_ok_and(|m| (2 * 1024..=3 * 1024).contains(&m.len()))
        })
        .expect("a 2-3 KB note");
    let text = std::fs::read_to_string(dir.join(note)).unwrap();
    let mut each = Vec::new();
    for _ in 0..200 {
        let t = Instant::now();
        ix.update(note, &text);
        each.push(t.elapsed());
    }
    each.sort();
    println!(
        "update of a {} byte note: median {:.2} ms, worst {:.2} ms (budget 16 ms)",
        text.len(),
        ms(each[each.len() / 2]),
        ms(*each.last().unwrap()),
    );

    let time = |label: &str, f: &mut dyn FnMut() -> usize| {
        let t = Instant::now();
        let n = f();
        println!("{label}: {:.1} ms ({n} results)", ms(t.elapsed()));
    };
    let target = list
        .iter()
        .find(|p| ix.backlinks(p).len() > 3)
        .expect("a linked note");
    time("backlinks", &mut || ix.backlinks(target).len());
    time("has_backlinks (unlinked note)", &mut || {
        usize::from(ix.has_backlinks(Path::new("attachments/pic0.png.none")))
    });
    time("linking_notes (10 targets)", &mut || {
        ix.linking_notes(&list[..10]).len()
    });
    time("unresolved", &mut || ix.unresolved().len());
    time("tags", &mut || ix.tags().len());
    time("property_names", &mut || ix.property_names().len());
    let key = ix
        .property_names()
        .into_iter()
        .max_by_key(|n| n.notes)
        .map_or(String::new(), |n| n.key);
    time(&format!("property_values ({key})"), &mut || {
        ix.property_values(&key).len()
    });
}
