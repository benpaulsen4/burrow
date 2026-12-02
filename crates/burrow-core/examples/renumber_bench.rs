//! Times renumbering over a 4000-item ordered list (ED-17, PERF-01, review
//! I2 of follow-up D): a select-all deletion's `deleted_starts`, and
//! `renumber_edited` over every row, as after pasting the list.
//! Run with `cargo run --release -p burrow-core --example renumber_bench`.

use burrow_core::edit::{deleted_starts, renumber_edited};
use std::time::Instant;

fn main() {
    // Numbered from 2, so every number changes when the start is kept.
    let owned: Vec<String> = (2..=4001).map(|i| format!("{i}. item {i}")).collect();
    let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
    let n = lines.len();
    let mut best = (f64::MAX, f64::MAX, f64::MAX);
    for _ in 0..20 {
        let t = Instant::now();
        let starts = deleted_starts(&lines, (0, 0), (n - 1, 0), |_| true);
        let a = t.elapsed().as_secs_f64() * 1e3;
        let t = Instant::now();
        let (same, _) = renumber_edited(&lines, 0, n - 1, &[]);
        let b = t.elapsed().as_secs_f64() * 1e3;
        // As after deleting the first item: all 3999 others renumbered.
        let mut moved = starts;
        for s in &mut moved {
            s.row = 0;
        }
        let rest = &lines[1..];
        let t = Instant::now();
        let (all, _) = renumber_edited(rest, 0, rest.len() - 1, &moved);
        let c = t.elapsed().as_secs_f64() * 1e3;
        assert!(same.is_empty());
        assert_eq!(all.len(), rest.len());
        best = (best.0.min(a), best.1.min(b), best.2.min(c));
    }
    println!(
        "4000 items: deleted_starts {:.2} ms, renumber_edited (paste, no change) {:.2} ms, renumber_edited (all renumbered) {:.2} ms",
        best.0, best.1, best.2
    );
}
