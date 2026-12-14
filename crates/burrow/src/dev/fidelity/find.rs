use super::markers::pointer_sweep;
use super::{focused, g11_guard, hidden_at};
use crate::app::window::find_bar::FindBar;
use crate::app::window::pane::SearchHits;
use crate::dev::harness::{Report, pump, settle};
use crate::editor::LiveEditor;
use crate::editor::view::rgba_drop_targets;
use crate::note_header::NoteHeader;
use crate::properties::PropertiesBlock;
use burrow_core::frontmatter::{self};
use burrow_core::markdown::{Pos, Range};
use burrow_core::search::Query;
use relm4::adw;
use relm4::gtk;
use sourceview5::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// §6.1 G2, ED-21: the audit of `GtkSourceSearchContext` on hidden text.
/// Its code walks buffer iterators only (docs/editor-notes.md); this
/// exercises it with GtkSourceView's own highlighting on and off, every
/// match selected and scrolled to forwards and backwards, and the pointer
/// swept with its tag applied. The process surviving, with no criticals in
/// its log, is the result.
pub(super) fn find_g2_audit(ed: &LiveEditor, r: &mut Report) {
    // §6.1 G2: GtkSourceView's colour drop maps the drop point with
    // `get_iter_at_location`; `LiveView::new` removes it.
    let rgba = rgba_drop_targets(ed.view()).len();
    let stock = rgba_drop_targets(&sourceview5::View::new()).len();
    r.check(
        "the view has no colour drop target (G2), which a stock view has",
        rgba == 0 && stock > 0,
        || format!("{rgba} colour drop targets, {stock} on a stock view"),
    );
    let style = sourceview5::StyleSchemeManager::default()
        .scheme("Adwaita")
        .and_then(|s| s.style("search-match"));
    let settings = sourceview5::SearchSettings::new();
    settings.set_case_sensitive(false);
    settings.set_wrap_around(true);
    let mut ctx = sourceview5::SearchContext::builder()
        .buffer(ed.buffer())
        .settings(&settings)
        .highlight(false)
        .build();
    if let Some(style) = &style {
        ctx.set_match_style(Some(style));
    }
    let mut stepped = 0;
    for (i, query) in ["**", "[[", "network notes", "status", "e", "---"]
        .iter()
        .enumerate()
    {
        // Highlighting on for every other query (with the Adwaita scheme's
        // match style: the editor has no scheme), off for the rest; hidden
        // text searched for every other pair.
        ctx.set_highlight(i % 2 == 0 && style.is_some());
        settings.set_visible_only(i % 4 < 2);
        settings.set_search_text(Some(query));
        pump(300);
        let count = ctx.occurrences_count();
        for forward in [true, false] {
            let b = ed.buffer();
            let mut it = b.start_iter();
            for _ in 0..count.max(0) {
                let found = if forward {
                    ctx.forward(&it)
                } else {
                    ctx.backward(&it)
                };
                let Some((start, end, _)) = found else { break };
                b.select_range(&start, &end);
                ed.view()
                    .scroll_to_iter(&mut start.clone(), 0.0, false, 0.0, 0.0);
                while gtk::glib::MainContext::default().iteration(false) {}
                it = if forward { end } else { start };
                stepped += 1;
            }
        }
    }
    ctx.set_highlight(style.is_some());
    settings.set_search_text(Some("e"));
    pump(300);
    pointer_sweep(ed, r);
    g11_guard(ed, "with the search context's tag applied", r);
    drop(ctx);
    ctx = sourceview5::SearchContext::builder()
        .buffer(ed.buffer())
        .highlight(false)
        .build();
    drop(ctx);
    r.check(
        "G2 audit: the search context finds and steps over hidden text",
        stepped > 0 && style.is_some(),
        || format!("{stepped} steps, match style {}", style.is_some()),
    );
}

/// ED-21, §20: find in note, as the pane wires it: a `FindBar` over the
/// editor and a properties block.
pub(super) fn find_in_note(ed: &LiveEditor, header: &NoteHeader, original: &str, r: &mut Report) {
    let name = "find in note";
    let Some(bold) = original.lines().position(|l| l.contains("**bold**")) else {
        r.skip(name, "no **bold** line");
        return;
    };
    let Some(alias) = original
        .lines()
        .position(|l| l.contains("[[Network notes|the network notes]]"))
    else {
        r.skip(name, "no aliased wikilink");
        return;
    };
    if !original.contains("status: In progress") {
        r.skip(name, "no status: In progress property");
        return;
    }
    // The checks count R1's matches ("1 of 1"); a note that repeats its
    // content (long-5000) has more.
    if original.to_lowercase().matches("bold").count() != 1 {
        r.skip(name, "the checks count R1's single **bold**");
        return;
    }
    let (bold, alias) = (bold as i32, alias as i32);
    let Some(toolbar) = header
        .widget()
        .parent()
        .and_then(|w| w.downcast::<adw::ToolbarView>().ok())
    else {
        r.skip(name, "no toolbar to put the bar in");
        return;
    };
    let block = PropertiesBlock::new();
    header.append_row(block.widget());
    ed.load(original);
    ed.set_raw(false);
    block.show(&frontmatter::parse(original), &|_| None);
    let bar = FindBar::new(ed, &block);
    toolbar.add_top_bar(bar.widget());
    ed.place_cursor(ed.first_body_pos());
    let typed = |text: &str| {
        bar.entry().set_text(text);
        // The entry's search delay, then the context's scan.
        pump(400);
    };

    // Open and type: the first match after the cursor is selected, which
    // reveals its element.
    bar.open();
    settle(ed, r);
    r.check(
        "Ctrl+F opens the bar with its entry focused",
        bar.is_open() && focused(bar.entry()),
        || format!("open {}, focus {}", bar.is_open(), focused(bar.entry())),
    );
    typed("BOLD");
    let cur = bar.finder().current();
    let sel = ed.buffer().selection_bounds().map(|(a, b)| {
        (
            Pos::new(a.line(), a.line_index()),
            Pos::new(b.line(), b.line_index()),
        )
    });
    let marker = Pos::new(
        bold,
        original
            .lines()
            .nth(bold as usize)
            .unwrap()
            .find("**bold")
            .unwrap() as i32,
    );
    r.check(
        "typing finds case-insensitively and selects the match in **bold**",
        bar.count_text() == "1 of 1"
            && cur.as_ref().is_some_and(|c| {
                c.range.start.line == bold && Some((c.range.start, c.range.end)) == sel
            })
            && !hidden_at(ed, marker),
        || {
            format!(
                "count {:?}, current {cur:?}, selection {sel:?}, ** hidden {}",
                bar.count_text(),
                hidden_at(ed, marker)
            )
        },
    );
    g11_guard(ed, "with find's matches", r);

    // Step forward and back, wrapping; the hidden wikilink target reveals.
    // The whole text is one phrase (§20, as GNOME Text Editor).
    typed("network notes");
    let spots = bar.finder().spots();
    // The second is the aliased link's target, hidden while the first is
    // current.
    let hidden_before = spots.get(1).is_some_and(|s| hidden_at(ed, s.range.start));
    let mut seen = Vec::new();
    for _ in 0..spots.len() {
        seen.push(bar.finder().count().current);
        bar.step(true);
    }
    let wrapped = bar.finder().count().current;
    bar.step(false);
    let back = bar.finder().count().current;
    bar.entry().emit_by_name::<()>("previous-match", &[]);
    let back2 = bar.finder().count().current;
    r.check(
        "Enter and Shift+Enter step through the matches, wrapping",
        spots.len() == 3
            && seen == [Some(1), Some(2), Some(3)]
            && wrapped == Some(1)
            && back == Some(3)
            && back2 == Some(2),
        || {
            format!(
                "{} spots, seen {seen:?}, wrapped {wrapped:?}, back {back:?} {back2:?}",
                spots.len()
            )
        },
    );
    // The second match is the aliased link's hidden target: selected, it
    // shows.
    let second = spots.get(1).map(|s| s.range.start);
    r.check(
        "a match in a hidden wikilink target reveals it",
        hidden_before
            && second.is_some_and(|p| p.line == alias && !hidden_at(ed, p))
            && bar.count_text() == "2 of 3",
        || {
            format!(
                "hidden before {hidden_before}, second {second:?}, count {:?}",
                bar.count_text()
            )
        },
    );

    // A front-matter value's match is its row's: stepping onto it selects
    // no hidden text and highlights the row.
    typed("progress");
    let row_spot = bar.finder().current();
    let (a, b) = ed
        .buffer()
        .selection_bounds()
        .map_or((0, 0), |(a, b)| (a.line(), b.line()));
    r.check(
        "a front-matter match steps onto its property row",
        row_spot.as_ref().is_some_and(|s| s.row.as_deref() == Some("status"))
            && block.current_row().as_deref() == Some("status")
            && block.matched_rows() == ["status".to_string()]
            && ed.matches().is_empty()
            && a == b
            && bar.count_text() == "1 of 1",
        || format!("current {row_spot:?}, rows {:?} / {:?}, {} drawn, selection lines {a}-{b}, count {:?}",
            block.current_row(), block.matched_rows(), ed.matches().len(), bar.count_text()),
    );
    typed("status");
    r.check(
        "a front-matter key isn't a match while the block shows",
        bar.count_text() == "No matches" && bar.finder().spots().is_empty(),
        || format!("count {:?}", bar.count_text()),
    );
    typed("progress");
    ed.set_raw(true);
    bar.refresh();
    let raw = bar.finder().current();
    let raw_drawn = ed.matches();
    ed.set_raw(false);
    bar.refresh();
    r.check(
        "with Show Markdown Syntax a front-matter match is text",
        raw.as_ref()
            .is_some_and(|s| s.row.is_none() && s.range.start.line == 1)
            && raw_drawn.len() == 1
            && raw_drawn[0].start.line == 1,
        || format!("current {raw:?}, drawn {raw_drawn:?}"),
    );

    // Editing while the bar is open keeps the matches on their text.
    typed("network notes");
    let before = ed.matches();
    let b = ed.buffer().clone();
    b.begin_user_action();
    b.insert(&mut ed.view().iter_at(Pos::new(alias, 0)), "xx");
    b.end_user_action();
    let moved = ed.matches();
    let shifted = before
        .iter()
        .zip(&moved)
        .all(|(a, m)| (a.start.col + 2 == m.start.col) || a.start.line != alias || *a == *m);
    b.begin_user_action();
    b.insert(&mut ed.view().iter_at(Pos::new(bold, 0)), "network notes ");
    b.end_user_action();
    pump(300);
    r.check(
        "an edit moves the matches at once, and is searched again",
        before.len() == 3
            && moved.len() == 3
            && shifted
            && ed.matches().len() == 4
            && bar.count_text().ends_with("of 4") | (bar.count_text() == "4 matches"),
        || {
            format!(
                "before {before:?}, moved {moved:?}, after {:?}, count {:?}",
                ed.matches(),
                bar.count_text()
            )
        },
    );

    // Esc: the bar closes, the matches go, the note has focus and the
    // current match stays selected.
    bar.step(true);
    let cur = bar.finder().current().map(|s| s.range);
    bar.entry().emit_by_name::<()>("stop-search", &[]);
    settle(ed, r);
    let sel = ed.buffer().selection_bounds().map(|(a, b)| {
        Range::new(
            Pos::new(a.line(), a.line_index()),
            Pos::new(b.line(), b.line_index()),
        )
    });
    r.check(
        "Esc closes the bar, clears the matches and selects the match in the note",
        !bar.is_open()
            && ed.matches().is_empty()
            && ed.view().current_match().is_empty()
            && focused(ed.view())
            && cur.is_some()
            && sel == cur,
        || {
            format!(
                "open {}, {} drawn, focus {}, current {cur:?}, selection {sel:?}",
                bar.is_open(),
                ed.matches().len(),
                focused(ed.view())
            )
        },
    );
    // Closed, an edit clears matches as before.
    r.check(
        "closed, find no longer owns the matches",
        {
            ed.set_matches(vec![Range::new(Pos::new(bold, 0), Pos::new(bold, 2))]);
            b.insert(&mut ed.view().iter_at(Pos::new(bold, 0)), "y");
            ed.matches().is_empty()
        },
        || "an edit kept the matches".into(),
    );

    // Ctrl+F with a selection on one line starts with it.
    ed.load(original);
    let line = original.lines().nth(bold as usize).unwrap();
    let at = line.find("italic").unwrap() as i32;
    let buf = ed.buffer();
    buf.select_range(
        &ed.view().iter_at(Pos::new(bold, at)),
        &ed.view().iter_at(Pos::new(bold, at + 6)),
    );
    bar.open();
    pump(400);
    let (s1, s2) = bar.entry().selection_bounds().unwrap_or((0, 0));
    r.check(
        "Ctrl+F starts with a one-line selection, selected",
        bar.entry().text() == "italic" && bar.count_text() == "1 of 1" && (s1, s2) == (0, 6),
        || {
            format!(
                "entry {:?}, count {:?}, entry selection {s1}-{s2}",
                bar.entry().text(),
                bar.count_text()
            )
        },
    );

    // §20: find matches as the vault search does: accent-folded.
    let b = ed.buffer().clone();
    b.insert(&mut ed.view().iter_at(Pos::new(bold, 0)), "Café au lait. ");
    pump(300);
    typed("cafe");
    let cafe = bar.finder().current();
    r.check(
        "\"cafe\" finds \"café\", as the vault search does",
        bar.count_text() == "1 of 1"
            && cafe
                .as_ref()
                .is_some_and(|s| s.range == Range::new(Pos::new(bold, 0), Pos::new(bold, 5))),
        || format!("count {:?}, current {cafe:?}", bar.count_text()),
    );
    // §20 "Search and find match across formatting marks": one match, in
    // visible pieces; selecting it reveals the markers between them. The
    // line now starts with "Café au lait. " (15 bytes).
    let line_text = |l: i32| {
        let b = ed.buffer();
        let start = ed.view().iter_at(Pos::new(l, 0));
        let mut end = start;
        end.forward_to_line_end();
        b.text(&start, &end, true).to_string()
    };
    let col = |l: i32, needle: &str| line_text(l).find(needle).map_or(-1, |c| c as i32);
    typed("some BOLD");
    let across = bar.finder().spots();
    let stars = Pos::new(bold, col(bold, "**bold"));
    r.check(
        "\"some BOLD\" finds `Some **bold**` across its markers, and reveals them",
        across.len() == 1
            && across[0].pieces.len() == 2
            && across[0].range.start == Pos::new(bold, col(bold, "Some"))
            && across[0].range.end == Pos::new(bold, col(bold, "bold**") + 4)
            && bar.count_text() == "1 of 1"
            && !hidden_at(ed, stars),
        || {
            format!(
                "spots {across:?}, count {:?}, ** hidden {}",
                bar.count_text(),
                hidden_at(ed, stars)
            )
        },
    );
    typed("highlighted and inline");
    let across = bar.finder().spots();
    let marks = Pos::new(bold, col(bold, "==highlighted"));
    r.check(
        "a match across ==highlight== and inline code is one match in pieces",
        across.len() == 1
            && across[0].pieces.len() >= 2
            && across[0].range.start == Pos::new(bold, col(bold, "highlighted"))
            && across[0].range.end == Pos::new(bold, col(bold, "inline code") + 6)
            && bar.count_text() == "1 of 1"
            && !hidden_at(ed, marks),
        || {
            format!(
                "spots {across:?}, count {:?}, == hidden {}",
                bar.count_text(),
                hidden_at(ed, marks)
            )
        },
    );
    typed("**bold**");
    r.check(
        "typing the markers themselves doesn't match",
        bar.count_text() == "No matches",
        || format!("count {:?}", bar.count_text()),
    );
    bar.close();
    toolbar.remove(bar.widget());
    block.widget().set_visible(false);
}

/// NAV-05, §20: the search's match layer, as a pane uses it
/// (`SearchHits`): set from `matches_in`, drawn with a box on a line with
/// hidden syntax and no G11 break, a front-matter match as its property
/// row's highlight (drawn in the text only with Show Markdown Syntax), and
/// cleared by an edit.
pub(super) fn search_matches(ed: &LiveEditor, header: &NoteHeader, original: &str, r: &mut Report) {
    let name = "search matches";
    let Some(line) = original.lines().position(|l| l.contains("**bold**")) else {
        r.skip(name, "no **bold** line to search");
        return;
    };
    if !original.contains("status: In progress") {
        r.skip(name, "no status: In progress property to search");
        return;
    }
    let line = line as i32;
    let block = PropertiesBlock::new();
    header.append_row(block.widget());
    ed.load(original);
    ed.set_raw(false);
    block.show(&frontmatter::parse(original), &|_| None);
    // Wired as the pane wires it: an edit clears the rows through the
    // pane's own handler.
    let hits = Rc::new(std::cell::RefCell::new(SearchHits::new(Query::parse(
        "bold progress",
    ))));
    SearchHits::clear_on_change(&hits, ed.buffer(), &block, &Rc::new(Cell::new(true)));
    hits.borrow_mut().apply(ed, &block);
    settle(ed, r);
    let lines: Vec<i32> = ed.matches().iter().map(|m| m.start.line).collect();
    r.check(
        "search matches are drawn in the text, front matter's as its row",
        lines.contains(&line)
            && !lines.contains(&1)
            && block.matched_rows() == ["status".to_string()],
        || format!("lines {lines:?}, rows {:?}", block.matched_rows()),
    );
    let widths = ed.view().match_widths();
    r.check(
        "a match beside hidden syntax has its box",
        ed.hidden_or_styled_chars(line) > 0 && !widths.is_empty() && widths.iter().all(|w| *w > 0),
        || format!("widths {widths:?}"),
    );
    g11_guard(ed, "with search matches", r);
    ed.set_raw(true);
    hits.borrow().show(ed, &block);
    let raw_lines: Vec<i32> = ed.matches().iter().map(|m| m.start.line).collect();
    ed.set_raw(false);
    hits.borrow().show(ed, &block);
    r.check(
        "with Show Markdown Syntax a front-matter match is drawn in the text",
        raw_lines.contains(&1) && raw_lines.contains(&line),
        || format!("lines {raw_lines:?}"),
    );
    let b = ed.buffer().clone();
    b.begin_user_action();
    b.insert(&mut ed.view().iter_at(Pos::new(line, 0)), "x");
    b.end_user_action();
    settle(ed, r);
    r.check(
        "an edit clears the search matches",
        ed.matches().is_empty() && block.matched_rows().is_empty(),
        || {
            format!(
                "{} matches, rows {:?}",
                ed.matches().len(),
                block.matched_rows()
            )
        },
    );
    block.widget().set_visible(false);
}
