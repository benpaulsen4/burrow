use super::differs_from_full;
use crate::dev::harness::{Report, pump, settle, type_text};
use crate::editor::LiveEditor;
use burrow_core::markdown::{ElementKind, Pos};
use sourceview5::prelude::*;

/// §6.1 G11, PERF-01: a heading's space below is above the next line, so
/// typing `## ` at the start of a paragraph (or deleting it) must restyle
/// the next line too: the result matches a full restyle.
pub(super) fn heading_toggle_restyles_next_line(ed: &LiveEditor, r: &mut Report) {
    let b = ed.buffer().clone();
    // Plain lines (no element touches them) that have a line after them.
    let plain: Vec<i32> = ed.with_model(|m| {
        (ed.first_body_pos().line..b.line_count() - 1)
            .filter(|&l| {
                !m.elements
                    .iter()
                    .any(|e| e.range.start.line <= l && e.range.end.line >= l)
            })
            .collect()
    });
    r.check(
        "the note has plain lines to type a heading marker on",
        !plain.is_empty(),
        || "every line belongs to an element".into(),
    );
    let picks = [plain.first(), plain.get(plain.len() / 2), plain.last()];
    for line in picks.into_iter().flatten() {
        let mut it = ed.view().iter_at(Pos::new(*line, 0));
        b.begin_user_action();
        b.insert(&mut it, "## ");
        b.end_user_action();
        ed.reparse_now();
        let typed = differs_from_full(ed);
        let mut s = ed.view().iter_at(Pos::new(*line, 0));
        let mut e = ed.view().iter_at(Pos::new(*line, 3));
        b.begin_user_action();
        b.delete(&mut s, &mut e);
        b.end_user_action();
        ed.reparse_now();
        let deleted = differs_from_full(ed);
        r.check(
            &format!("typing and deleting `## ` on line {line} restyles the next line"),
            typed.is_none() && deleted.is_none(),
            || format!("after typing: {typed:?}, after deleting: {deleted:?}"),
        );
    }
}

/// §6.1 G11, PERF-01: a widget's room on a block's last line drops the
/// block's padding carried to the line after it, so adding or removing an
/// image there must restyle that line too.
pub(super) fn widget_after_block_restyles_next_line(ed: &LiveEditor, r: &mut Report) {
    let b = ed.buffer().clone();
    // The last line of each quote or callout that has a line after it.
    let ends: Vec<(i32, i32)> = ed.with_model(|m| {
        m.elements
            .iter()
            .filter(|e| matches!(e.kind, ElementKind::Quote | ElementKind::Callout))
            .filter(|e| e.range.end.line + 1 < b.line_count())
            .map(|e| (e.range.end.line, e.range.end.col))
            .collect()
    });
    r.check(
        "the note has a quote or callout to put an image in",
        !ends.is_empty(),
        || "no quote or callout with a line after it".into(),
    );
    let picks = [ends.first(), ends.get(ends.len() / 2), ends.last()];
    for (line, col) in picks.into_iter().flatten() {
        let image = "![a](network.png)";
        let mut it = ed.view().iter_at(Pos::new(*line, *col));
        b.begin_user_action();
        b.insert(&mut it, image);
        b.end_user_action();
        ed.reparse_now();
        let added = differs_from_full(ed);
        let mut s = ed.view().iter_at(Pos::new(*line, *col));
        let mut e = ed
            .view()
            .iter_at(Pos::new(*line, *col + image.len() as i32));
        b.begin_user_action();
        b.delete(&mut s, &mut e);
        b.end_user_action();
        ed.reparse_now();
        let removed = differs_from_full(ed);
        r.check(
            &format!(
                "adding and removing an image ending a block on line {line} restyles the next line"
            ),
            added.is_none() && removed.is_none(),
            || format!("after adding: {added:?}, after removing: {removed:?}"),
        );
    }
}

/// ED-08, §6.1 G11: list items, tasks and callout bodies get space above
/// that depends on the line before, so edits that change a line's kind must
/// restyle the line after it. Each edit's incremental restyle must match a
/// full one.
pub(super) fn gap_edits_restyle_neighbours(ed: &LiveEditor, original: &str, r: &mut Report) {
    let lines: Vec<&str> = original.split('\n').collect();
    let is_task = |l: &str| {
        let t = l.trim_start();
        t.starts_with("- [ ] ") || t.starts_with("- [x] ")
    };
    let is_item = |l: &str| {
        let t = l.trim_start();
        !is_task(l) && (t.starts_with("- ") || t.starts_with("* "))
    };
    // Lines after the front matter, which this skips.
    let body = ed.first_body_pos().line as usize;
    let find = |f: &dyn Fn(usize) -> bool| (body..lines.len()).find(|&i| f(i));
    // (name, line, start col, end line, end col, text to insert)
    let mut edits: Vec<(&str, usize, i32, usize, i32, &str)> = Vec::new();
    if let Some(i) = find(&|i| is_item(lines[i])) {
        edits.push((
            "inserting a list item under an item",
            i + 1,
            0,
            i + 1,
            0,
            "- new\n",
        ));
    }
    if let Some(i) = find(&|i| {
        is_item(lines[i])
            && (i == 0 || !is_item(lines[i - 1]))
            && i + 1 < lines.len()
            && is_item(lines[i + 1])
    }) {
        edits.push(("deleting the first item of a list", i, 0, i + 1, 0, ""));
    }
    if let Some(i) = find(&|i| is_task(lines[i]) && i > 0 && is_task(lines[i - 1])) {
        edits.push(("turning a task into plain text", i, 0, i, 6, ""));
        edits.push((
            "turning the task before it into plain text",
            i - 1,
            0,
            i - 1,
            6,
            "",
        ));
    }
    if let Some(i) = find(&|i| lines[i].starts_with("> [!") && i + 1 < lines.len()) {
        edits.push(("deleting a callout's title line", i, 0, i + 1, 0, ""));
    }
    r.check(
        "the note has lists, tasks or callouts to edit for gap checks",
        !edits.is_empty() || !original.contains("- "),
        || "no list item, task or callout found".into(),
    );
    let b = ed.buffer().clone();
    for (name, l0, c0, l1, c1, text) in edits {
        ed.load(original);
        b.begin_user_action();
        let mut s = ed.view().iter_at(Pos::new(l0 as i32, c0));
        let mut e = ed.view().iter_at(Pos::new(l1 as i32, c1));
        b.delete(&mut s, &mut e);
        if !text.is_empty() {
            let mut at = ed.view().iter_at(Pos::new(l0 as i32, c0));
            b.insert(&mut at, text);
        }
        b.end_user_action();
        ed.reparse_now();
        let d = differs_from_full(ed);
        r.check(
            &format!("{name} on line {l0} restyles like a full restyle"),
            d.is_none(),
            || format!("first differing character: {d:?}"),
        );
    }
}

/// The fence text opening a fenced code block at `line`, if it does.
fn opens_fence(ed: &LiveEditor, line: i32) -> bool {
    let b = ed.buffer();
    let (s, e) = (
        ed.view().iter_at(Pos::new(line, 0)),
        ed.view().iter_at(Pos::new(line + 1, 0)),
    );
    let t = b.text(&s, &e, true);
    t.starts_with("```") || t.starts_with("~~~")
}

/// Lay out with the cursor at `at`, then read every code block's box.
fn boxes_with_cursor(ed: &LiveEditor, at: Pos, r: &mut Report) -> Vec<(i32, i32, i32, i32)> {
    ed.place_cursor(at);
    ed.drain_restyle();
    ed.view().scroll_to_pos(Pos::new(at.line, 0), 0.5);
    settle(ed, r);
    ed.position_now();
    ed.block_boxes()
}

/// ED-08, §6.1 G14: a code block's box has even padding when revealed, never
/// reaches the cursor's empty last line, and an empty block isn't a thin bar.
pub(super) fn code_block_boxes(ed: &LiveEditor, r: &mut Report) {
    let off = ed.first_body_pos();
    let lines = ed.buffer().line_count();
    let end_bare = ed.buffer().end_iter().line_offset() == 0;
    let blocks: Vec<(i32, i32)> = ed
        .block_boxes()
        .iter()
        .filter(|(first, ..)| opens_fence(ed, *first))
        .map(|(first, last, ..)| (*first, *last))
        .collect();
    // (a) A revealed block: the opening fence is as far below the box top
    // as the closing fence (or last code line) is above its bottom. An
    // empty block has no code to reveal, so its fences are what shows.
    let mut uneven = Vec::new();
    for &(first, last) in &blocks {
        let boxes = boxes_with_cursor(ed, Pos::new(first, 0), r);
        let Some(&(_, _, top, bottom)) = boxes.iter().find(|b| b.0 == first) else {
            continue;
        };
        let (text_top, _) = ed.text_extent(first);
        let (_, text_bottom) = ed.text_extent(last);
        let (above, below) = (text_top - top, bottom - text_bottom);
        if (above - below).abs() > 1 || above <= 0 {
            uneven.push((first, above, below));
        }
    }
    r.check(
        "a revealed code block has even padding above its opening fence and below its closing one",
        uneven.is_empty(),
        || format!("(block, px above, px below): {uneven:?}"),
    );
    // (b) The box stops above the empty last line's text, so its cursor
    // never overlaps the box: any block, a quote or callout too, whose last
    // line holds hidden text and so can't take the space below it.
    let all: Vec<(i32, i32)> = ed
        .block_boxes()
        .iter()
        .map(|(first, last, ..)| (*first, *last))
        .collect();
    let mut overlaps = Vec::new();
    if end_bare {
        for &(first, last) in &all {
            if last + 2 != lines {
                continue;
            }
            let boxes = boxes_with_cursor(ed, Pos::new(lines - 1, 0), r);
            let Some(&(_, _, _, bottom)) = boxes.iter().find(|b| b.0 == first) else {
                continue;
            };
            let (text_top, _) = ed.text_extent(lines - 1);
            if bottom > text_top {
                overlaps.push((first, bottom, text_top));
            }
        }
    }
    r.check(
        "a block's box ends at or above the empty last line after it",
        overlaps.is_empty(),
        || format!("(block, box bottom, last line's text top): {overlaps:?}"),
    );
    // (c) A block with no code lines, cursor elsewhere, is at least as tall
    // as a one-line code block's box.
    let boxes = boxes_with_cursor(ed, off, r);
    let height = |first: i32| boxes.iter().find(|b| b.0 == first).map(|b| b.3 - b.2);
    let empties: Vec<i32> = blocks
        .iter()
        .filter(|(first, last)| {
            let (first, last) = (*first, *last);
            (last == first || (last == first + 1 && opens_fence(ed, last)))
                && !(first..=last).contains(&off.line)
        })
        .map(|b| b.0)
        .collect();
    let one_line = blocks
        .iter()
        .find(|(first, last)| *last == first + 2 && !(*first..=*last).contains(&off.line))
        .and_then(|b| height(b.0));
    let thin: Vec<(i32, Option<i32>)> = match one_line {
        Some(want) => empties
            .iter()
            .map(|f| (*f, height(*f)))
            .filter(|(_, h)| h.is_none_or(|h| h < want))
            .collect(),
        None => Vec::new(),
    };
    r.check(
        "a code block with no code lines draws a box as tall as a one-line block's",
        thin.is_empty(),
        || format!("(block, height) against {one_line:?}: {thin:?}"),
    );
    ed.place_cursor(off);
}

/// ED-20: through the real debounce (no draining by hand), highlighting
/// follows edits that move or reshape blocks: a line inserted above shifts
/// the block's tokens along with its text, and a closing fence that is
/// removed leaves the block highlighted to the end of the note.
pub(super) fn code_highlighting_after_edits(ed: &LiveEditor, r: &mut Report) {
    use crate::editor::highlight::Cat;
    let note = "# T\n\n```python\ndef f(x):\n    return \"a\"  # c\n```\n\nafter\n";
    ed.load(note);
    pump(400);
    let at = |l, c| ed.token_at(Pos::new(l, c));
    r.check(
        "a block is highlighted after a load, with no help",
        at(3, 0) == Some(Cat::Keyword) && !ed.work_pending(),
        || format!("{:?}", at(3, 0)),
    );
    // Two lines above the block, then a pause longer than the debounce.
    ed.place_cursor(Pos::new(0, 0));
    type_text(ed, "one\ntwo\n");
    pump(500);
    r.check(
        "lines inserted above a block move its tokens with its text",
        at(5, 0) == Some(Cat::Keyword)
            && at(6, 11) == Some(Cat::Str)
            && at(3, 0).is_none()
            && at(4, 0).is_none(),
        || {
            format!(
                "{:?} {:?} {:?} {:?}",
                at(5, 0),
                at(6, 11),
                at(3, 0),
                at(4, 0)
            )
        },
    );
    // Typing in the block, then more lines above before the pause ends.
    ed.place_cursor(Pos::new(5, 0));
    type_text(ed, "#");
    ed.place_cursor(Pos::new(0, 0));
    type_text(ed, "x\n");
    pump(500);
    r.check(
        "an edit in a block and another above it, inside one pause, both land",
        at(6, 2) == Some(Cat::Comment) && at(7, 11) == Some(Cat::Str),
        || format!("{:?} {:?}", at(6, 2), at(7, 11)),
    );
    // The closing fence goes: the block runs on to the end of the note.
    let b = ed.buffer().clone();
    let (mut s, mut e) = (
        b.iter_at_line_offset(8, 0).unwrap_or(b.start_iter()),
        b.iter_at_line_offset(9, 0).unwrap_or(b.start_iter()),
    );
    b.begin_user_action();
    b.delete(&mut s, &mut e);
    b.end_user_action();
    pump(500);
    r.check(
        "removing the closing fence keeps the block highlighted",
        at(7, 11) == Some(Cat::Str) && ed.text().ends_with("# c\n\nafter\n"),
        || format!("{:?}", at(7, 11)),
    );
}

/// ED-20: fenced code is highlighted in the info string's language through
/// Burrow's own tags: the buffer's text is never touched, an unknown or
/// missing language stays plain, an edit re-highlights its block (and an
/// undo puts it back), changing the info string or removing the fence takes
/// the highlighting away, Show Markdown Syntax keeps it, and the incremental
/// styling equals a full restyle.
pub(super) fn code_highlighting(ed: &LiveEditor, r: &mut Report) {
    use crate::editor::highlight::Cat;
    let note = "# T\n\n```python\ndef f(x):\n    return \"a\"  # c\n```\n\n```weirdlang\ndef f\n```\n\n```\ndef g\n```\n";
    ed.load(note);
    ed.drain_highlights();
    let at = |l, c| ed.token_at(Pos::new(l, c));
    r.check(
        "code in a known language is highlighted (keyword, string, comment)",
        at(3, 0) == Some(Cat::Keyword)
            && at(4, 11) == Some(Cat::Str)
            && at(4, 17) == Some(Cat::Comment)
            && at(3, 6).is_none(),
        || {
            format!(
                "{:?} {:?} {:?} {:?}",
                at(3, 0),
                at(4, 11),
                at(4, 17),
                at(3, 6)
            )
        },
    );
    r.check(
        "an unknown language and a missing one stay plain",
        at(8, 0).is_none() && at(12, 0).is_none(),
        || format!("{:?} {:?}", at(8, 0), at(12, 0)),
    );
    r.check(
        "highlighting leaves the buffer's text alone (FILE-03)",
        ed.text() == note,
        || "the buffer differs".into(),
    );
    r.check(
        "the fence lines and the text around the block carry no token",
        at(2, 4).is_none() && at(0, 2).is_none() && at(5, 1).is_none(),
        || format!("{:?} {:?} {:?}", at(2, 4), at(0, 2), at(5, 1)),
    );
    // An edit that turns the `def` line into a comment.
    ed.place_cursor(Pos::new(3, 0));
    type_text(ed, "#");
    pump(60);
    let during = at(3, 2);
    ed.drain_highlights();
    r.check(
        "an edit re-highlights its block",
        at(3, 2) == Some(Cat::Comment),
        || format!("{during:?} then {:?}", at(3, 2)),
    );
    ed.buffer().undo();
    pump(60);
    ed.drain_highlights();
    r.check(
        "undo puts the highlighting back",
        at(3, 0) == Some(Cat::Keyword) && ed.text() == note,
        || format!("{:?}", at(3, 0)),
    );
    r.check(
        "incremental styling equals a full restyle with highlighting on",
        differs_from_full(ed).is_none(),
        || "differs".into(),
    );
    ed.drain_highlights();
    r.check(
        "highlighting survives a full restyle",
        at(3, 0) == Some(Cat::Keyword),
        || format!("{:?}", at(3, 0)),
    );
    ed.set_raw(true);
    ed.drain_highlights();
    r.check(
        "Show Markdown Syntax keeps the highlighting",
        at(3, 0) == Some(Cat::Keyword) && at(4, 11) == Some(Cat::Str),
        || format!("{:?} {:?}", at(3, 0), at(4, 11)),
    );
    ed.set_raw(false);
    ed.drain_highlights();
    // The info string changes to a language that isn't known.
    let b = ed.buffer().clone();
    let (s, e) = (
        b.iter_at_line_offset(2, 3).unwrap_or(b.start_iter()),
        b.iter_at_line_offset(2, 9).unwrap_or(b.start_iter()),
    );
    b.begin_user_action();
    let mut s2 = s;
    b.delete(&mut s2, &mut e.clone());
    b.insert(&mut s2, "nope");
    b.end_user_action();
    pump(60);
    ed.drain_highlights();
    r.check(
        "changing the info string to an unknown language takes the highlighting away",
        at(3, 0).is_none() && at(4, 11).is_none(),
        || format!("{:?} {:?}", at(3, 0), at(4, 11)),
    );
    // Removing the opening fence's characters ends the block.
    ed.load(note);
    ed.drain_highlights();
    let b = ed.buffer().clone();
    let (mut s, mut e) = (
        b.iter_at_line_offset(2, 0).unwrap_or(b.start_iter()),
        b.iter_at_line_offset(2, 9).unwrap_or(b.start_iter()),
    );
    b.begin_user_action();
    b.delete(&mut s, &mut e);
    b.end_user_action();
    pump(60);
    ed.drain_highlights();
    r.check(
        "text that stops being code loses its highlighting",
        at(3, 0).is_none() && at(4, 11).is_none(),
        || format!("{:?} {:?}", at(3, 0), at(4, 11)),
    );
}
