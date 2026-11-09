//! `burrow --bench FILE`: the editor performance checks (spec §6.2,
//! TEST-03). Run it in a release build under Xvfb:
//! `tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md`.
//!
//! Each target passes when the median meets it and p95 stays within 1.5×.

use super::fidelity::pump;
use crate::editor::LiveEditor;
use burrow_core::markdown::{Caret, Cursor, Pos, Widget, active_elements, parse};
use relm4::gtk::prelude::*;
use std::time::Instant;

/// Milliseconds, from a list of microsecond samples.
fn stats(mut v: Vec<u128>) -> (f64, f64) {
    v.sort_unstable();
    let pick = |q: usize| v[(v.len() * q / 100).min(v.len() - 1)] as f64 / 1000.0;
    (pick(50), pick(95))
}

/// Print one result line and say whether it passed.
fn verdict(name: &str, samples: Vec<u128>, target_ms: f64) -> bool {
    let (median, p95) = stats(samples);
    let ok = median <= target_ms && p95 <= target_ms * 1.5;
    println!(
        "{} {name}: median {median:.2} ms, p95 {p95:.2} ms (target {target_ms} ms)",
        if ok { "PASS" } else { "FAIL" }
    );
    ok
}

/// Lines where appending text can't change the block structure: not in a
/// table, front matter, fence, rule or list marker line.
fn plain_lines(ed: &LiveEditor) -> Vec<i32> {
    ed.with_model(|m| {
        let lines = ed.buffer().line_count();
        let mut ok = vec![true; lines as usize];
        let mut ban = |a: i32, b: i32| {
            for l in a.max(0)..=b.min(lines - 1) {
                ok[l as usize] = false;
            }
        };
        for w in &m.widgets {
            if let Widget::Table {
                first_line,
                last_line,
                ..
            } = w
            {
                ban(*first_line, *last_line);
            }
        }
        if let Some(r) = m.front_matter {
            ban(r.start.line, r.end.line);
        }
        for e in &m.elements {
            for mk in &e.markers {
                if mk.end.line > mk.start.line || mk.start.col == 0 {
                    ban(mk.start.line, mk.end.line);
                }
            }
        }
        (0..lines).filter(|l| ok[*l as usize]).collect()
    })
}

pub fn run(ed: &LiveEditor, original: &str) -> bool {
    let mut ok = true;
    let lines = ed.buffer().line_count();
    println!("== {} lines, {} bytes", lines, original.len());

    let samples = (0..10)
        .map(|_| {
            let t = Instant::now();
            let _ = parse(original);
            t.elapsed().as_micros()
        })
        .collect();
    let (parse_ms, _) = stats(samples);
    println!("info parse: median {parse_ms:.2} ms (PERF-01 re-parses per block above 8 ms)");

    // PERF-03: open a note; the first screen is styled when load returns.
    let runs = if original.len() > 512 * 1024 { 1 } else { 5 };
    let samples: Vec<u128> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            ed.load(original);
            let us = t.elapsed().as_micros();
            pump(300);
            us
        })
        .collect();
    ok &= verdict("PERF-03 open, first screen styled", samples, 200.0);
    if original.len() > 512 * 1024 {
        // §6.2 defines PERF-01, 02 and 04 on the 5,000-line note; the 1 MB
        // note is PERF-03's.
        println!("info the other targets are measured on the 5,000-line note");
        return ok;
    }

    // PERF-01: a non-structural keystroke, from insert to the end of the
    // HIGH_IDLE restyle (run here synchronously: the same work).
    let plain = plain_lines(ed);
    let b = ed.buffer().clone();
    let samples: Vec<u128> = (0..30)
        .map(|i| {
            let line = plain[(i * 7919) % plain.len()];
            let mut it = ed.view().iter_at(Pos::new(line, i32::MAX));
            let t = Instant::now();
            b.begin_user_action();
            b.insert(&mut it, "a");
            b.end_user_action();
            ed.reparse_now();
            t.elapsed().as_micros()
        })
        .collect();
    ok &= verdict("PERF-01 keystroke", samples, 16.0);
    ed.load(original);
    pump(300);

    // PERF-01, structural: open a fence near the top. The visible region is
    // styled synchronously; the rest in idle chunks.
    let line = plain.iter().copied().find(|l| *l > 5).unwrap_or(0);
    let mut sync = Vec::new();
    let mut total = Vec::new();
    let mut chunk_max = Vec::new();
    for _ in 0..5 {
        ed.load(original);
        pump(300);
        let mut it = ed.view().iter_at(Pos::new(line, 0));
        let t = Instant::now();
        b.insert(&mut it, "```\n");
        ed.reparse_now();
        sync.push(t.elapsed().as_micros());
        let chunks = ed.drain_restyle();
        total.push(t.elapsed().as_micros());
        chunk_max.push(chunks.into_iter().max().unwrap_or(0));
    }
    ok &= verdict("PERF-01 structural edit, visible region", sync, 16.0);
    ok &= verdict("PERF-01 structural edit, idle chunk", chunk_max, 8.0);
    ok &= verdict("PERF-01 structural edit, whole note", total, 250.0);
    ed.load(original);
    pump(300);

    // PERF-02: positioning overlays after a scroll.
    let adj = ed.view().vadjustment().expect("scrolled");
    let samples: Vec<u128> = (0..20)
        .map(|i| {
            adj.set_value(adj.upper() * (i as f64) / 20.0);
            pump(20);
            ed.position_now()
        })
        .collect();
    ok &= verdict("PERF-02 position overlays", samples, 4.0);
    adj.set_value(0.0);

    // PERF-04: the reveal computation alone, on the whole model.
    let src_lines: Vec<&str> = original.lines().collect();
    let samples: Vec<u128> = ed.with_model(|m| {
        (0..lines.min(3000))
            .map(|l| {
                let text = src_lines.get(l as usize).copied().unwrap_or("");
                let caret = Caret::new(Pos::new(l, 2), text);
                let t = Instant::now();
                let a = active_elements(m, Cursor::Caret(caret));
                let us = t.elapsed().as_micros();
                std::hint::black_box(a);
                us
            })
            .collect()
    });
    ok &= verdict("PERF-04 active_elements alone", samples, 1.0);

    // PERF-04: cursor moves that reveal and hide, end to end.
    let samples: Vec<u128> = (0..lines.min(3000))
        .map(|l| {
            let t = Instant::now();
            ed.place_cursor(Pos::new(l, 2));
            t.elapsed().as_micros()
        })
        .collect();
    ok &= verdict("PERF-04 cursor move", samples, 1.0);

    println!(
        "text unchanged after the cursor sweep: {}",
        ed.text() == original
    );
    ok
}
