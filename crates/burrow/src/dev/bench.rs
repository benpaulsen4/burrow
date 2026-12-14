//! `burrow --bench FILE`: the editor performance checks (spec §6.2,
//! TEST-03). Run it in a release build under Xvfb:
//! `tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md`.
//!
//! Each target passes when the median meets it and p95 stays within 1.5×.

use super::harness::{Report, idle_quietly, pump, settle_quietly};
use crate::editor::LiveEditor;
use crate::editor::find::Finder;
use burrow_core::markdown::{Caret, Cursor, Pos, Widget, active_elements, parse};
use relm4::gtk::glib;
use relm4::gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

/// Notes above this size are PERF-03's 1 MB note: only open time is measured
/// on them (§6.2 defines the other targets on the 5,000-line note).
const LARGE_NOTE: usize = 512 * 1024;

thread_local! {
    /// A keystroke is being timed.
    static TIMING: Cell<bool> = const { Cell::new(false) };
    /// Image placeholder icons set while a keystroke was timed.
    static ICON_SETS: Cell<usize> = const { Cell::new(0) };
    /// How many image slots have a watcher (slots are only ever added).
    static WATCHED: Cell<usize> = const { Cell::new(0) };
}

/// Count the image placeholders' `icon-name` changes while a keystroke is
/// timed. Setting an icon name makes GTK look the icon up again (with a
/// rescan of the theme's folders), so a keystroke must set none.
/// Slots made since the last call get a watcher too.
fn watch_image_icons(ed: &LiveEditor) {
    let icons = ed.image_slot_icons();
    let from = WATCHED.with(|w| w.replace(icons.len()));
    for icon in icons.into_iter().skip(from) {
        icon.connect_notify_local(Some("icon-name"), |_, _| {
            if TIMING.with(Cell::get) {
                ICON_SETS.with(|n| n.set(n.get() + 1));
            }
        });
    }
}

/// Milliseconds, from a list of microsecond samples.
fn stats(mut v: Vec<u128>) -> (f64, f64) {
    v.sort_unstable();
    let pick = |q: usize| v[(v.len() * q / 100).min(v.len() - 1)] as f64 / 1000.0;
    (pick(50), pick(95))
}

/// Print the timing line, then the verdict through the report.
fn verdict(r: &mut Report, name: &str, samples: Vec<u128>, target_ms: f64) {
    let (median, p95) = stats(samples);
    let ok = median <= target_ms && p95 <= target_ms * 1.5;
    let timing = format!("median {median:.2} ms, p95 {p95:.2} ms (target {target_ms} ms)");
    println!("info {name}: {timing}");
    r.check(name, ok, || timing);
}

/// The first sample of a series is a warm-up (caches, first allocation).
fn warm(mut v: Vec<u128>) -> Vec<u128> {
    if v.len() > 1 {
        v.remove(0);
    }
    v
}

thread_local! {
    /// Set when a `settle` gave up; `run` fails the bench on it.
    static UNSETTLED: Cell<bool> = const { Cell::new(false) };
}

/// Run the main loop until nothing is queued: no pending idle work of the
/// editor's and nothing ready in the context, so the next sample starts
/// clean. No paint wait, so a timed region measures the same layout work as
/// before. A bench that never settles fails the run.
fn settle(ed: &LiveEditor) {
    if !idle_quietly(ed) {
        UNSETTLED.set(true);
    }
}

/// A line's text ends in `=` or `-` underline characters only.
fn is_setext(t: &str) -> bool {
    let t = t.trim();
    !t.is_empty() && (t.chars().all(|c| c == '=') || t.chars().all(|c| c == '-'))
}

/// Lines where appending text can't change the block structure: not blank
/// (text there starts a paragraph), not in a table, front matter, fence,
/// rule or list marker line, and not the line above a setext underline.
fn plain_lines(ed: &LiveEditor, text: &str) -> Vec<i32> {
    let src: Vec<&str> = text.lines().collect();
    ed.with_model(|m| {
        let lines = ed.buffer().line_count();
        let mut ok = vec![true; lines as usize];
        let mut ban = |a: i32, b: i32| {
            for l in a.max(0)..=b.min(lines - 1) {
                ok[l as usize] = false;
            }
        };
        for (l, t) in src.iter().enumerate() {
            let l = l as i32;
            if t.trim().is_empty() {
                ban(l, l);
            }
            if src.get(l as usize + 1).is_some_and(|n| is_setext(n)) {
                ban(l, l);
            }
        }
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

/// One real keystroke on `line`: cursor there, line scrolled into view,
/// character inserted at the cursor, timed until the HIGH_IDLE restyle has
/// run. A probe at DEFAULT_IDLE fires only after every higher-priority
/// source, the restyle included. Returns the time in µs and whether the
/// visible lines' tags match the model afterwards.
fn keystroke(ed: &LiveEditor, line: i32) -> (u128, bool) {
    ed.place_cursor(Pos::new(line, i32::MAX));
    let mut it = ed.buffer().iter_at_mark(&ed.buffer().get_insert());
    ed.view().scroll_to_iter(&mut it, 0.0, true, 0.0, 0.5);
    settle(ed);
    let b = ed.buffer();
    let done = Rc::new(Cell::new(false));
    watch_image_icons(ed);
    let slots = ed.image_slot_icons().len();
    TIMING.with(|t| t.set(true));
    let t = Instant::now();
    b.begin_user_action();
    b.insert_at_cursor("a");
    b.end_user_action();
    let d = done.clone();
    glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
        d.set(true);
        glib::ControlFlow::Break
    });
    let ctx = glib::MainContext::default();
    while !done.get() {
        ctx.iteration(true);
    }
    let us = t.elapsed().as_micros();
    TIMING.with(|t| t.set(false));
    // A slot made during the keystroke was filled before it could be
    // watched: an icon on it is a set too.
    let made = ed.image_slot_icons();
    let new_sets = made[slots.min(made.len())..]
        .iter()
        .filter(|i| i.icon_name().is_some())
        .count();
    ICON_SETS.with(|n| n.set(n.get() + new_sets));
    (
        us,
        !ed.restyle_pending() && ed.visible_style_mismatches() == 0,
    )
}

/// PERF-01: typing code at the end of the note in a fence that
/// isn't closed yet: Enter, then a character, alternately.
/// Each is timed until the main loop reaches `DEFAULT_IDLE`, so GTK's
/// re-validation of any lines the keystroke invalidated (§6.1 G17) is in
/// the figure; the time until everything settles is reported too.
fn typing_at_an_unclosed_end(ed: &LiveEditor, original: &str, r: &mut Report) {
    let mut text = original.to_string();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str("\n```js\nconst a = 1;");
    ed.load(&text);
    let b = ed.buffer().clone();
    ed.place_cursor(Pos::new(b.line_count() - 1, i32::MAX));
    let mut it = b.iter_at_mark(&b.get_insert());
    ed.view().scroll_to_iter(&mut it, 0.0, true, 0.0, 0.5);
    settle(ed);
    let (mut keys, mut settles) = (Vec::new(), Vec::new());
    for i in 0..24 {
        let t = Instant::now();
        b.begin_user_action();
        b.insert(&mut b.end_iter(), if i % 2 == 0 { "\n" } else { "x" });
        b.end_user_action();
        let done = Rc::new(Cell::new(false));
        let d = done.clone();
        glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
            d.set(true);
            glib::ControlFlow::Break
        });
        let ctx = glib::MainContext::default();
        while !done.get() {
            ctx.iteration(true);
        }
        keys.push(t.elapsed().as_micros());
        settle(ed);
        settles.push(t.elapsed().as_micros());
    }
    let (median, p95) = stats(settles);
    println!(
        "info B1 typing at an unclosed fence at the note's end, until all idle work is done (ED-20's 150 ms pause before the block's highlight included): median {median:.2} ms, p95 {p95:.2} ms"
    );
    verdict(
        r,
        "PERF-01 keystroke at an unclosed fence at the note's end",
        warm(keys),
        16.0,
    );
}

/// The fenced blocks of `text` as (info string, code).
fn fenced_blocks(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cur: Option<(String, String)> = None;
    for line in text.lines() {
        match &mut cur {
            None => {
                if let Some(info) = line.strip_prefix("```") {
                    cur = Some((info.trim().to_string(), String::new()));
                }
            }
            Some((_, code)) => {
                if line.starts_with("```") {
                    out.extend(cur.take());
                } else {
                    code.push_str(line);
                    code.push('\n');
                }
            }
        }
    }
    out
}

/// ED-20: what highlighting every code block costs (reported, not judged).
fn highlight_info(text: &str) {
    use crate::editor::highlight::Highlighter;
    let blocks = fenced_blocks(text);
    if blocks.is_empty() {
        return;
    }
    let mut h = Highlighter::new();
    let mut tokens = 0;
    let mut per_block = Vec::new();
    let t0 = Instant::now();
    for (info, code) in &blocks {
        let t = Instant::now();
        tokens += h.tokens(info, code).len();
        per_block.push(t.elapsed().as_micros());
    }
    let (median, p95) = stats(per_block);
    println!(
        "info ED-20 highlight {} blocks: {tokens} tokens, total {:.2} ms, per block median {median:.2} ms, p95 {p95:.2} ms",
        blocks.len(),
        t0.elapsed().as_micros() as f64 / 1000.0
    );
}

pub fn run(ed: &LiveEditor, original: &str, r: &mut Report) {
    run_checks(ed, original, r);
    if UNSETTLED.get() {
        r.check("settle", false, || "still busy after 10 s".into());
    }
}

fn run_checks(ed: &LiveEditor, original: &str, r: &mut Report) {
    let large = original.len() > LARGE_NOTE;
    let lines = ed.buffer().line_count();
    println!("== {} lines, {} bytes", lines, original.len());
    // The window opened the note at start-up, in a fresh editor.
    println!(
        "info open at start-up, fresh editor: {:.2} ms",
        ed.load_us() as f64 / 1000.0
    );

    let samples = (0..10)
        .map(|_| {
            let t = Instant::now();
            let _ = parse(original);
            t.elapsed().as_micros()
        })
        .collect();
    let (parse_ms, _) = stats(warm(samples));
    println!("info parse: median {parse_ms:.2} ms (PERF-01 re-parses per block above 8 ms)");

    highlight_info(original);

    // PERF-03: open a note; the first screen is styled when load returns.
    // The 1 MB note takes too long to repeat, so it gets one sample and no
    // warm-up.
    let runs = if large { 1 } else { 6 };
    let mut unstyled = 0;
    let samples: Vec<u128> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            ed.load(original);
            let us = t.elapsed().as_micros();
            unstyled += ed.visible_style_mismatches();
            settle(ed);
            us
        })
        .collect();
    verdict(r, "PERF-03 open, first screen styled", warm(samples), 200.0);
    r.check(
        &format!("PERF-03 first screen tags match the model ({unstyled} mismatches)"),
        unstyled == 0,
        || "the first screen's tags differ from the model".into(),
    );
    // Overlays wait until GTK has measured the new lines (§6.1 G9): how
    // long after a load the first one shows. Reported, not judged.
    ed.load(original);
    let t = Instant::now();
    let ctx = glib::MainContext::default();
    while !ed.overlay_spots().iter().any(|s| s.0.is_some())
        && t.elapsed() < std::time::Duration::from_secs(10)
    {
        ctx.iteration(true);
    }
    println!(
        "info first overlay placed after a load: {:.2} ms",
        t.elapsed().as_micros() as f64 / 1000.0
    );
    settle(ed);
    if large {
        // Typing in a 1 MB note may stay around 50 ms in v1
        // (the whole note is re-parsed per keystroke). Measured, not judged.
        let plain = plain_lines(ed, original);
        let picks: Vec<i32> = plain
            .iter()
            .copied()
            .filter(|l| *l > 5)
            .step_by(997)
            .take(8)
            .collect();
        let samples: Vec<u128> = picks.iter().map(|l| keystroke(ed, *l).0).collect();
        let (median, p95) = stats(warm(samples));
        println!(
            "info keystroke in the 1 MB note: median {median:.2} ms, p95 {p95:.2} ms (not judged: Ben, Task 18)"
        );
        println!("info the other targets are measured on the 5,000-line note");
        return;
    }

    // PERF-01: a non-structural keystroke at the cursor, on a line in view,
    // near the top and in the middle of the note, timed through the real
    // scheduled path.
    let plain = plain_lines(ed, original);
    let top: Vec<i32> = plain.iter().copied().filter(|l| *l > 5).take(10).collect();
    let mid: Vec<i32> = plain
        .iter()
        .copied()
        .filter(|l| *l >= lines / 2)
        .step_by(3)
        .take(10)
        .collect();
    let mut picks = Vec::new();
    for i in 0..top.len().max(mid.len()) {
        picks.extend(top.get(i).copied());
        picks.extend(mid.get(i).copied());
    }
    // Every slot the keystrokes will use exists once each pick has been
    // scrolled to. This also lets GTK measure those lines first, so the
    // timed keystrokes run over a warmed layout, so their figures aren't
    // strictly comparable with runs from before the pre-scroll.
    for l in &picks {
        ed.place_cursor(Pos::new(*l, 0));
        let mut it = ed.buffer().iter_at_mark(&ed.buffer().get_insert());
        ed.view().scroll_to_iter(&mut it, 0.0, true, 0.0, 0.5);
        // Painted, so GTK has made each line's image slots and set their
        // icons before the watchers start (not part of any timed region).
        if !settle_quietly(ed) {
            UNSETTLED.set(true);
        }
    }
    watch_image_icons(ed);
    ICON_SETS.with(|n| n.set(0));
    println!("info PERF-01 keystrokes follow a pre-scroll over their lines (layout warmed)");
    let mut stale = 0;
    let (mut parse_us, mut style_us) = (Vec::new(), Vec::new());
    // ED-22: the misspellings drawn on screen at each keystroke.
    let mut shown = Vec::new();
    let samples: Vec<u128> = picks
        .iter()
        .map(|l| {
            let (us, styled) = keystroke(ed, *l);
            stale += usize::from(!styled);
            shown.push(ed.view().misspellings_shown().len());
            let timing = ed.last_timing();
            parse_us.push(timing.parse_us);
            style_us.push(timing.style_us);
            us
        })
        .collect();
    verdict(r, "PERF-01 keystroke", warm(samples), 16.0);
    let sets = ICON_SETS.with(Cell::get);
    r.check(
        &format!(
            "PERF-01 keystrokes set no image placeholder icon ({sets} set over {} keystrokes)",
            picks.len()
        ),
        sets == 0,
        || "a keystroke set an image placeholder icon".into(),
    );
    // ED-20: a keystroke on a code line, which doesn't highlight the block
    // (that waits for a pause), then the block's highlighting after the
    // pause, which runs in one idle callback.
    let code_lines: Vec<i32> = ed.with_model(|m| {
        m.decos
            .iter()
            .filter_map(|d| match d {
                burrow_core::markdown::Deco::CodeLang { line, .. } => Some(*line),
                _ => None,
            })
            .collect()
    });
    if !code_lines.is_empty() {
        let step = (code_lines.len() / 20).max(1);
        let (mut keys, mut idles) = (Vec::new(), Vec::new());
        for l in code_lines.iter().step_by(step).take(20) {
            keys.push(keystroke(ed, *l).0);
            idles.extend(ed.drain_highlights());
        }
        verdict(r, "PERF-01 keystroke in a code block", warm(keys), 16.0);
        verdict(
            r,
            "PERF-01 code block re-highlighted after a pause (idle callback)",
            warm(idles),
            8.0,
        );
    }
    shown.sort_unstable();
    println!(
        "info ED-22 misspellings on screen during the keystrokes: median {}, max {}",
        shown.get(shown.len() / 2).copied().unwrap_or(0),
        shown.last().copied().unwrap_or(0)
    );
    // ED-22: the same keystroke while spell check's first pass over a
    // freshly loaded note is still landing its results (they start about
    // 130 ms after the load and run for about 300 ms on this note).
    if ed.spell_adapter().is_some() {
        let samples: Vec<u128> = (0..12)
            .map(|i| {
                ed.load(original);
                pump(100 + 25 * i);
                keystroke(ed, top[i as usize % top.len()]).0
            })
            .collect();
        verdict(
            r,
            "PERF-01 keystroke during the first spell check after a load",
            warm(samples),
            16.0,
        );
    }
    println!(
        "info keystroke split: parse median {:.2} ms, restyle median {:.2} ms",
        stats(parse_us).0,
        stats(style_us).0
    );
    r.check(
        &format!(
            "PERF-01 keystroke left the visible lines styled ({stale} of {} stale)",
            picks.len()
        ),
        stale == 0,
        || "a keystroke left visible lines unstyled".into(),
    );
    typing_at_an_unclosed_end(ed, original, r);
    ed.load(original);
    settle(ed);

    // PERF-01, structural: open a four-backtick fence near the top. Nothing
    // closes it, so every line after it changes. The visible region is
    // styled synchronously; the rest in idle chunks.
    let b = ed.buffer().clone();
    let line = plain.iter().copied().find(|l| *l > 5).unwrap_or(0);
    let mut sync = Vec::new();
    let mut total = Vec::new();
    let mut chunk_max = Vec::new();
    let mut no_chunks = 0;
    let mut lingering = false;
    for _ in 0..6 {
        ed.load(original);
        settle(ed);
        let mut it = ed.view().iter_at(Pos::new(line, 0));
        let t = Instant::now();
        b.insert(&mut it, "````\n");
        ed.reparse_now();
        sync.push(t.elapsed().as_micros());
        let chunks = ed.drain_restyle();
        total.push(t.elapsed().as_micros());
        no_chunks += usize::from(chunks.is_empty());
        chunk_max.push(chunks.into_iter().max().unwrap_or(0));
        lingering |= ed.restyle_pending();
    }
    verdict(
        r,
        "PERF-01 structural edit, visible region",
        warm(sync),
        16.0,
    );
    if no_chunks == 0 {
        verdict(
            r,
            "PERF-01 structural edit, idle chunk",
            warm(chunk_max),
            8.0,
        );
    } else {
        // Restyling runs in idle chunks, so an edit with none means the
        // chunking isn't happening.
        r.check("PERF-01 structural edit, idle chunk", false, || {
            format!("no chunks ran ({no_chunks} of 6 edits)")
        });
    }
    verdict(r, "PERF-01 structural edit, whole note", warm(total), 250.0);
    r.check(
        "PERF-01 no restyle left pending after the whole-note figure",
        !lingering,
        || "a restyle was still pending".into(),
    );
    ed.load(original);
    settle(ed);

    // PERF-02: positioning overlays only when the layout changed. First
    // pass straight after a scroll, with no pump, so the scheduled pass
    // hasn't run; then the worst case, every position forgotten; then a
    // second pass with nothing changed, which must move nothing.
    let adj = ed.view().vadjustment().expect("scrolled");
    let mut moved_scroll = 0;
    let mut second_moved = 0;
    let mut settled_moved = 0;
    let samples: Vec<u128> = (0..21)
        .map(|i| {
            adj.set_value(adj.upper() * (i as f64) / 21.0);
            let (us, moved) = ed.position_pass();
            moved_scroll += moved;
            second_moved += ed.position_pass().1;
            settle(ed);
            settled_moved += ed.position_pass().1;
            us
        })
        .collect();
    verdict(
        r,
        "PERF-02 position overlays after scroll",
        warm(samples),
        4.0,
    );
    let mut moved_all = 0;
    let samples: Vec<u128> = (0..21)
        .map(|i| {
            adj.set_value(adj.upper() * (i as f64) / 21.0);
            settle(ed);
            ed.invalidate_positions();
            let (us, moved) = ed.position_pass();
            moved_all += moved;
            us
        })
        .collect();
    verdict(
        r,
        "PERF-02 position overlays, all re-placed",
        warm(samples),
        4.0,
    );
    println!(
        "info PERF-02 overlays moved: {moved_scroll} by scroll passes, {moved_all} by re-placing passes (21 each)"
    );
    // GTK validates line heights lazily, so a pass right after the first
    // can still see a few y positions shift: that is a real layout change,
    // reported but not asserted. Once the layout has settled, a pass with
    // nothing changed must move nothing.
    println!(
        "info PERF-02 an immediate second pass moved {second_moved} overlays (lazy line-height validation)"
    );
    r.check(
        &format!(
            "PERF-02 a pass after the layout settled, with nothing changed, moved {settled_moved} overlays (must be 0)"
        ),
        settled_moved == 0,
        || "an unchanged layout moved overlays".into(),
    );
    adj.set_value(0.0);
    settle(ed);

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
    verdict(r, "PERF-04 active_elements alone", warm(samples), 1.0);

    // PERF-04: cursor moves that reveal and hide, end to end.
    let samples: Vec<u128> = (0..lines.min(3000))
        .map(|l| {
            let t = Instant::now();
            ed.place_cursor(Pos::new(l, 2));
            t.elapsed().as_micros()
        })
        .collect();
    verdict(r, "PERF-04 cursor move", warm(samples), 1.0);

    println!(
        "text unchanged after the cursor sweep: {}",
        ed.text() == original
    );
    find_in_note(ed, original, r);
}

/// ED-21: find in note on this note stays responsive. "Found" is typing a
/// query: matching the whole note, then selecting and scrolling to the
/// first match; "again" is matching again with nothing typed, what a pause
/// after edits costs (off the keystroke path). Reported, not asserted: §6.2
/// has no find target. Then PERF-01's keystroke with the bar open, which
/// must stay within 16 ms: an edit only moves the drawn matches.
fn find_in_note(ed: &LiveEditor, original: &str, r: &mut Report) {
    let finder = Finder::new(ed);
    finder.start(Pos::new(0, 0));
    for query in ["the", "jellyfin", "restic snapshots", "café"] {
        let samples: Vec<u128> = (0..5)
            .map(|_| {
                finder.set_text("");
                let t = Instant::now();
                finder.set_text(query);
                t.elapsed().as_micros()
            })
            .collect();
        let (found, _) = stats(warm(samples));
        let samples: Vec<u128> = (0..5)
            .map(|_| {
                let t = Instant::now();
                finder.refresh();
                t.elapsed().as_micros()
            })
            .collect();
        let (again, _) = stats(warm(samples));
        println!(
            "info ED-21 find {query}: {} matches, found in {found:.2} ms; matching again {again:.2} ms",
            finder.count().total
        );
    }
    finder.set_text("the");
    settle(ed);
    let lines = plain_lines(ed, original);
    let step = (lines.len() / 40).max(1);
    let picks: Vec<i32> = lines.iter().step_by(step).take(40).copied().collect();
    let samples: Vec<u128> = picks
        .iter()
        .map(|l| {
            // The previous keystroke's matching again has run.
            pump(250);
            keystroke(ed, *l).0
        })
        .collect();
    verdict(r, "PERF-01 keystroke with find open", warm(samples), 16.0);
    pump(250);
    println!(
        "info ED-21 matches after the keystrokes: {} (found again after the pause)",
        finder.count().total
    );
    finder.stop();
    settle(ed);
}
