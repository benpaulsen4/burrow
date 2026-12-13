//! `burrow --fidelity FILE`: the headless fidelity checks (spec TEST-02).
//! Each check prints `PASS name` or `FAIL name: why`; the process exits 1
//! if any failed. Run it under Xvfb: `tools/xvfb/run.sh --fidelity FILE`.

use crate::app::window::find_bar::FindBar;
use crate::app::window::pane::{SearchHits, apply_property_edit};
use crate::editor::LiveEditor;
use crate::editor::view::rgba_drop_targets;
use crate::note_header::NoteHeader;
use crate::properties::PropertiesBlock;
use burrow_core::frontmatter::{self, Parsed, PropType};
use burrow_core::markdown::{ElementKind, Pos, Range, Style};
use burrow_core::search::Query;
use relm4::adw;
use relm4::gtk;
use sourceview5::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

pub struct Report {
    failed: usize,
    /// The note is the full element reference (`r1.md`): it holds every
    /// element a check looks for, so a check that finds none has failed
    /// to run, not been skipped.
    strict: bool,
}

impl Report {
    pub fn new(strict: bool) -> Self {
        Self { failed: 0, strict }
    }

    /// A check that has nothing to look at in this note. Fails on the
    /// reference note, which has everything (TEST-02).
    pub fn skip(&mut self, name: &str, why: &str) {
        if self.strict {
            self.failed += 1;
            println!("FAIL {name}: nothing to check ({why}), but this note has every element");
        } else {
            println!("SKIP {name}: {why}");
        }
    }

    pub fn check(&mut self, name: &str, ok: bool, why: impl FnOnce() -> String) {
        if ok {
            println!("PASS {name}");
        } else {
            self.failed += 1;
            println!("FAIL {name}: {}", why());
        }
    }

    pub fn ok(&self) -> bool {
        self.failed == 0
    }
}

/// Run every check against a freshly loaded `original`. Leaves the editor
/// holding `original` again.
pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -> Report {
    let mut r = Report::new(strict);
    ed.load(original);
    r.check(
        "open keeps the text byte-identical",
        ed.text() == original,
        || "the buffer differs from the file".into(),
    );
    file_line_endings(&mut r);
    pointer_sweep(ed, &mut r);
    ed.load(original);
    reveal_sweep(ed, original, &mut r);
    g11_guard(ed, "after the reveal sweep", &mut r);
    reveal_pills_match_full(ed, &mut r);
    type_then_undo(ed, original, &mut r);
    save_round_trip(ed, original, &mut r);
    pill_mismatches(ed, original, &mut r);
    icon_cache(ed, &mut r);
    copy_rendered_line(ed, original, &mut r);
    ed.load(original);
    copy_hidden_markers(ed, original, &mut r);
    ed.load(original);
    copy_and_cut_whole_note(ed, original, &mut r);
    ed.load(original);
    front_matter_guard(ed, original, &mut r);
    ed.load(original);
    front_matter_guard_pending(ed, original, &mut r);
    ed.load(original);
    undo_front_matter_edit(ed, original, &mut r);
    ed.load(original);
    invalid_front_matter(ed, &mut r);
    raw_switch_keeps_the_top(ed, header, &mut r);
    kind_change_keeps_the_top(ed, header, &mut r);
    active_row_takes_room(ed, header, &mut r);
    ed.load(original);
    deferred_reveal(ed, &mut r);
    ed.load(original);
    checkbox_toggle(ed, &mut r);
    ed.load(original);
    stale_task_toggles(ed, &mut r);
    ed.load(original);
    far_task_overlays(ed, &mut r);
    ed.load(original);
    images(ed, &mut r);
    ed.load(original);
    placeholders(ed, &mut r);
    ed.load(original);
    wide_image(ed, &mut r);
    ed.load(original);
    image_follows_file(ed, &mut r);
    ed.load(original);
    links(ed, original, &mut r);
    ed.load(original);
    tag_clicks(ed, original, &mut r);
    ed.load(original);
    completion(ed, original, &mut r);
    ed.load(original);
    tables(ed, original, &mut r);
    ed.load(original);
    table_cells_raw(ed, &mut r);
    ed.load(original);
    identical_tables(ed, &mut r);
    ed.load(original);
    structural_edit(ed, original, &mut r);
    g11_guard(ed, "after the structural edits", &mut r);
    ed.load(original);
    heading_toggle_restyles_next_line(ed, &mut r);
    ed.load(original);
    widget_after_block_restyles_next_line(ed, &mut r);
    ed.load(original);
    gap_edits_restyle_neighbours(ed, original, &mut r);
    ed.load(original);
    code_block_boxes(ed, &mut r);
    ed.load(original);
    code_highlighting(ed, &mut r);
    code_highlighting_after_edits(ed, &mut r);
    ed.load(original);
    typing_on_the_empty_last_line(ed, original, &mut r);
    ed.load(original);
    edits_mid_chunk(ed, original, &mut r);
    g11_guard(ed, "after the edit checks", &mut r);
    ed.load(original);
    overlays_after_load(ed, original, &mut r);
    ed.load(original);
    scrolled_into_queue(ed, &mut r);
    ed.load(original);
    properties_block(ed, header, &mut r);
    ed.load(original);
    search_matches(ed, header, original, &mut r);
    ed.load(original);
    find_g2_audit(ed, &mut r);
    ed.load(original);
    find_in_note(ed, header, original, &mut r);
    ed.load(original);
    super::attach::fidelity(ed, original, &mut r);
    ed.load(original);
    super::spell::run(ed, original, &mut r);
    ed.load(original);
    super::writing::run(ed, &mut r);
    ed.load(original);
    super::code::run(ed, &mut r);
    ed.load(original);
    super::tables::run(ed, &mut r);
    ed.load(original);
    super::callout::run(ed, &mut r);
    ed.load(original);
    super::insert_menu::run(ed, &mut r);
    ed.load(original);
    super::popovers::run(ed, &mut r);
    ed.load(original);
    super::prefs::run(ed, &mut r);
    ed.load(original);
    r
}

/// §6.1 G2, ED-21: the audit of `GtkSourceSearchContext` on hidden text.
/// Its code walks buffer iterators only (docs/editor-notes.md); this
/// exercises it with GtkSourceView's own highlighting on and off, every
/// match selected and scrolled to forwards and backwards, and the pointer
/// swept with its tag applied. The process surviving, with no criticals in
/// its log, is the result.
fn find_g2_audit(ed: &LiveEditor, r: &mut Report) {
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

/// Whether keyboard focus is in `w` (in its window, which may not be the
/// active one under Xvfb).
fn focused(w: &impl IsA<gtk::Widget>) -> bool {
    let w = w.as_ref();
    w.root()
        .and_then(|r| r.focus())
        .is_some_and(|f| &f == w || f.is_ancestor(w))
}

/// Whether the text at `p` is hidden (an invisible tag on it).
fn hidden_at(ed: &LiveEditor, p: Pos) -> bool {
    ed.view().iter_at(p).tags().iter().any(|t| t.is_invisible())
}

/// ED-21, §20: find in note, as the pane wires it: a `FindBar` over the
/// editor and a properties block.
fn find_in_note(ed: &LiveEditor, header: &NoteHeader, original: &str, r: &mut Report) {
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
    settle();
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
    settle();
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
fn search_matches(ed: &LiveEditor, header: &NoteHeader, original: &str, r: &mut Report) {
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
    settle();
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
    settle();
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

/// The text field inside a property row.
fn row_entry(row: &gtk::Widget) -> Option<gtk::Entry> {
    let mut stack = vec![row.clone()];
    while let Some(w) = stack.pop() {
        if let Ok(entry) = w.clone().downcast::<gtk::Entry>() {
            return Some(entry);
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            stack.push(c);
        }
    }
    None
}

/// ED-05, ED-24, PROP-04, PROP-05, §20: an edit Burrow makes from the
/// properties block is never front matter being typed. It hides as usual
/// and the block hears about it at once: on an empty note (Add property's
/// first block) and while the user has typed front matter open.
fn properties_block(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
    // Wired as the pane wires it.
    let block = PropertiesBlock::new();
    header.append_row(block.widget());
    let told = Rc::new(Cell::new(0));
    let (b, n) = (block.downgrade(), told.clone());
    ed.connect_front_matter(move |parsed| {
        n.set(n.get() + 1);
        if let Some(b) = b.upgrade() {
            b.show(parsed, &|_| None);
        }
    });
    let w = ed.downgrade();
    block.connect_edit(move |edit| {
        let Some(ed) = w.upgrade() else { return false };
        let applied = apply_property_edit(&ed, &edit);
        if let Err(refusal) = &applied {
            println!("info property edit refused: {refusal:?}");
        }
        applied.is_ok()
    });
    let keys = |block: &PropertiesBlock| -> Vec<String> {
        block
            .rows_for_checks()
            .into_iter()
            .map(|(k, _)| k)
            .collect()
    };
    let focus_in_row = |block: &PropertiesBlock, i: usize| -> bool {
        let rows = block.rows_for_checks();
        let focus = block.widget().root().and_then(|root| root.focus());
        rows.get(i)
            .zip(focus)
            .is_some_and(|((_, row), f)| f == *row || f.is_ancestor(row))
    };

    // A new note: the buffer is empty (NOTE-02).
    ed.load("");
    block.show(&Parsed::None, &|_| None);
    told.set(0);
    let added = block.add_property("due", PropType::Text);
    settle();
    r.check(
        "Add property on an empty note writes the block",
        added.is_ok() && ed.text() == "---\ndue:\n---\n",
        || format!("result {added:?}, text {:?}", ed.text()),
    );
    r.check(
        "Add property on an empty note hides the new front matter",
        ed.with_model(|m| m.front_matter).is_some() && ed.hidden_or_styled_chars(1) > 0,
        || format!("model {:?}", ed.with_model(|m| m.front_matter)),
    );
    r.check(
        "Add property on an empty note shows the row",
        told.get() == 1 && keys(&block) == ["due"],
        || format!("told {} times, rows {:?}", told.get(), keys(&block)),
    );
    r.check(
        "Add property on an empty note focuses the new field",
        focus_in_row(&block, 0),
        || {
            let focus = block.widget().root().and_then(|root| root.focus());
            format!("focus on {:?}", focus.map(|f| f.type_().name()))
        },
    );
    ed.view().grab_focus();
    type_text(ed, "x");
    settle();
    r.check(
        "typing after Add property on an empty note goes below the block",
        ed.text() == "---\ndue:\n---\nx" && ed.with_model(|m| m.front_matter).is_some(),
        || format!("text {:?}", ed.text()),
    );

    // A block typed from nothing stays open while the cursor is in it (§20)
    // and the block isn't told about it yet.
    let type_block = || {
        ed.load("---\ntitle: a\n\nBody\n");
        ed.view().grab_focus();
        ed.place_cursor(Pos::new(2, 0));
        type_text(ed, "---");
        settle();
        ed.with_model(|m| m.front_matter).is_none()
    };

    // Add property then shows its row, and hides the block.
    let open = type_block();
    told.set(0);
    let added = block.add_property("due", PropType::Text);
    settle();
    r.check(
        "Add property while typed front matter is open shows the row and hides it",
        open && added.is_ok()
            && ed.text() == "---\ntitle: a\ndue:\n---\nBody\n"
            && ed.with_model(|m| m.front_matter).is_some()
            && told.get() >= 1
            && keys(&block) == ["title", "due"]
            && focus_in_row(&block, 1),
        || {
            let text = ed.text();
            let (fm, rows) = (ed.with_model(|m| m.front_matter), keys(&block));
            let (told, focus) = (told.get(), focus_in_row(&block, 1));
            format!(
                "open {open}, result {added:?}, text {text:?}, front matter {fm:?}, \
                 told {told}, rows {rows:?}, focus on the row {focus}"
            )
        },
    );

    // A value edited in the block while typed front matter is open. The
    // block is given rows for the typed text here, as it would hold if it
    // had been told; under the old rule its field fell back to the old
    // value once focus left.
    let open = type_block();
    block.show(&burrow_core::frontmatter::parse(&ed.text()), &|_| None);
    let entry = block
        .rows_for_checks()
        .first()
        .filter(|(k, _)| k == "title")
        .and_then(|(_, row)| row_entry(row));
    let Some(entry) = entry.filter(|_| open) else {
        r.check(
            "a block edit while typed front matter is open goes in and hides it",
            false,
            || format!("open {open}, rows {:?}", keys(&block)),
        );
        return;
    };
    told.set(0);
    entry.grab_focus();
    entry.set_text("c");
    entry.emit_activate();
    settle();
    r.check(
        "a block edit while typed front matter is open goes in and hides it",
        ed.text() == "---\ntitle: c\n---\nBody\n"
            && ed.with_model(|m| m.front_matter).is_some()
            && ed.cursor_pos() >= ed.first_body_pos(),
        || format!("text {:?}, cursor {:?}", ed.text(), ed.cursor_pos()),
    );
    ed.view().grab_focus();
    settle();
    r.check(
        "the block is told at once, and the field keeps the value once focus leaves",
        told.get() >= 1 && entry.text() == "c" && ed.text() == "---\ntitle: c\n---\nBody\n",
        || {
            format!(
                "told {}, field {:?}, text {:?}",
                told.get(),
                entry.text(),
                ed.text()
            )
        },
    );
    block.widget().set_visible(false);
    chip_links(ed, header, r);
}

/// PROP-02: a link typed into a list's chip
/// entry, key by key, goes in as one item on Enter, a separator inside the
/// `[[…]]` included (a space in Tags, a comma in a List).
fn chip_links(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
    let block = PropertiesBlock::new();
    header.append_row(block.widget());
    let b = block.downgrade();
    ed.connect_front_matter(move |parsed| {
        if let Some(b) = b.upgrade() {
            b.show(parsed, &|_| None);
        }
    });
    let w = ed.downgrade();
    block.connect_edit(move |edit| {
        let Some(ed) = w.upgrade() else { return false };
        let applied = apply_property_edit(&ed, &edit);
        if let Err(refusal) = &applied {
            println!("info property edit refused: {refusal:?}");
        }
        applied.is_ok()
    });
    let start = "---\ntags: [a]\nsee: [x]\n---\nBody\n";
    for (key, typed, want) in [
        (
            "tags",
            "[[My note]]",
            "---\ntags: [a, \"[[My note]]\"]\nsee: [x]\n---\nBody\n",
        ),
        (
            "see",
            "[[Salt, pepper]]",
            "---\ntags: [a]\nsee: [x, \"[[Salt, pepper]]\"]\n---\nBody\n",
        ),
    ] {
        ed.load(start);
        block.show(&burrow_core::frontmatter::parse(start), &|_| None);
        let entry = (block.rows_for_checks().into_iter())
            .find(|(k, _)| k == key)
            .and_then(|(_, row)| row_entry(&row));
        let Some(entry) = entry else {
            r.check(
                &format!("a link typed into {key} is one item"),
                false,
                || "no chip entry".into(),
            );
            continue;
        };
        entry.grab_focus();
        // Key by key, as typing inserts it.
        for c in typed.chars() {
            let at = entry.position();
            let mut pos = at;
            entry.insert_text(&c.to_string(), &mut pos);
            entry.set_position(pos);
        }
        entry.emit_activate();
        settle();
        r.check(
            &format!("a link typed into {key} is one item"),
            ed.text() == want && entry.text().is_empty(),
            || format!("text {:?}, entry {:?}", ed.text(), entry.text()),
        );
    }

    // ED-16 in values: `[[` in a List's entry opens the editor's link list;
    // Tags hold names, not links, so theirs doesn't.
    use crate::editor::complete::{Notes, Source, Suggestion};
    block.set_lookup(crate::properties::Lookup {
        resolves: Box::new(|_| true),
        values: Box::new(|_| Some(vec![("[[Weekly review]]".to_string(), 1)])),
        follow: Box::new(|_| {}),
        tag: Box::new(|_| {}),
        names: Box::new(Vec::new),
        stored_type: Box::new(|_| None),
        set_type: Box::new(|_, _| Ok(())),
        clear_type: Box::new(|_| Ok(())),
        links: Source {
            notes: Box::new(|_| {
                Some(Notes {
                    items: vec![Suggestion {
                        label: "Weekly review".into(),
                        positions: vec![0, 1, 2],
                        detail: String::new(),
                        insert: "Weekly review".into(),
                        alias: None,
                    }],
                    create: None,
                })
            }),
            resolves: Box::new(|_| true),
            headings: Box::new(|_| None),
            create: Box::new(|_| None),
        },
    });
    // The visible popovers of a CSS class in the block.
    let open = |class: &str| -> usize {
        let mut stack = vec![block.widget().clone()];
        let mut n = 0;
        while let Some(w) = stack.pop() {
            if w.is::<gtk::Popover>() && w.has_css_class(class) && w.is_visible() {
                n += 1;
            }
            let mut child = w.first_child();
            while let Some(c) = child {
                child = c.next_sibling();
                stack.push(c);
            }
        }
        n
    };
    let bad = crate::popover_anchor::audit(block.widget().upcast_ref());
    r.check(
        "every arrowed popover in the property block is start-aligned with no x offset (A1)",
        bad.is_empty(),
        || bad.join("; "),
    );
    // NAV-06 (§20): a tag chip's name is its click target; beside it is
    // the chip's (which selects it). Its name shows without links.
    ed.load(start);
    block.show(&burrow_core::frontmatter::parse(start), &|_| None);
    settle();
    let texts: Vec<crate::properties::links::LinkText> = (block.rows_for_checks().into_iter())
        .filter(|(k, _)| k == "tags")
        .flat_map(|(_, row)| {
            let mut out = Vec::new();
            let mut stack = vec![row.clone()];
            while let Some(w) = stack.pop() {
                if let Ok(t) = w.clone().downcast::<crate::properties::links::LinkText>() {
                    out.push(t);
                }
                let mut child = w.first_child();
                while let Some(c) = child {
                    child = c.next_sibling();
                    stack.push(c);
                }
            }
            out
        })
        .collect();
    let on_text = texts.first().map(|t| {
        let (w, h) = (f64::from(t.width()), f64::from(t.height()));
        (
            t.label().label(),
            t.text_at(w / 2.0, h / 2.0),
            t.text_at(-4.0, h / 2.0),
        )
    });
    r.check(
        "a tag chip's name takes the tag click, beside it doesn't",
        on_text
            .as_ref()
            .is_some_and(|(l, mid, beside)| l == "a" && *mid && !*beside),
        || format!("{on_text:?}"),
    );
    for (key, opens) in [("see", true), ("tags", false)] {
        ed.load(start);
        block.show(&burrow_core::frontmatter::parse(start), &|_| None);
        let entry = (block.rows_for_checks().into_iter())
            .find(|(k, _)| k == key)
            .and_then(|(_, row)| row_entry(&row));
        let Some(entry) = entry else { continue };
        entry.grab_focus();
        for c in "[[Wee".chars() {
            let mut pos = entry.position();
            entry.insert_text(&c.to_string(), &mut pos);
            entry.set_position(pos);
        }
        settle();
        let (links, values) = (
            open("wikilink-complete") - open("chip-suggest"),
            open("chip-suggest"),
        );
        r.check(
            &format!("[[ in {key} opens the link list: {opens}"),
            (links == 1) == opens && (!opens || values == 0),
            || format!("link lists open {links}, value lists open {values}"),
        );
        ed.view().grab_focus();
        settle();
    }
    block.widget().set_visible(false);
}

/// §6.1 G11, PERF-01: a heading's space below is above the next line, so
/// typing `## ` at the start of a paragraph (or deleting it) must restyle
/// the next line too: the result matches a full restyle.
fn heading_toggle_restyles_next_line(ed: &LiveEditor, r: &mut Report) {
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
fn widget_after_block_restyles_next_line(ed: &LiveEditor, r: &mut Report) {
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
fn gap_edits_restyle_neighbours(ed: &LiveEditor, original: &str, r: &mut Report) {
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
fn boxes_with_cursor(ed: &LiveEditor, at: Pos) -> Vec<(i32, i32, i32, i32)> {
    ed.place_cursor(at);
    ed.drain_restyle();
    ed.view().scroll_to_pos(Pos::new(at.line, 0), 0.5);
    settle();
    ed.position_now();
    ed.block_boxes()
}

/// ED-08, §6.1 G14: a code block's box has even padding when revealed, never
/// reaches the cursor's empty last line, and an empty block isn't a thin bar.
fn code_block_boxes(ed: &LiveEditor, r: &mut Report) {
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
        let boxes = boxes_with_cursor(ed, Pos::new(first, 0));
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
            let boxes = boxes_with_cursor(ed, Pos::new(lines - 1, 0));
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
    let boxes = boxes_with_cursor(ed, off);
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
fn code_highlighting_after_edits(ed: &LiveEditor, r: &mut Report) {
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
fn code_highlighting(ed: &LiveEditor, r: &mut Report) {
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

/// §6.1 G14: typing on the empty last line (or removing it) changes where
/// the space after a block goes, so the line before it restyles too: each
/// incremental restyle matches a full one.
fn typing_on_the_empty_last_line(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    if !original.ends_with('\n') {
        return;
    }
    for (name, text) in [
        ("typing on", "x"),
        ("starting another line after", "\n"),
        ("opening a fence on", "```"),
    ] {
        let mut it = b.end_iter();
        b.begin_user_action();
        b.insert(&mut it, text);
        b.end_user_action();
        ed.reparse_now();
        let added = differs_from_full(ed);
        let mut s = b.end_iter();
        s.backward_chars(text.chars().count() as i32);
        let mut e = b.end_iter();
        b.begin_user_action();
        b.delete(&mut s, &mut e);
        b.end_user_action();
        ed.reparse_now();
        let removed = differs_from_full(ed);
        r.check(
            &format!("{name} the empty last line restyles like a full restyle"),
            added.is_none() && removed.is_none(),
            || format!("after adding: {added:?}, after removing: {removed:?}"),
        );
    }
    r.check(
        "typing on the empty last line leaves the text as it was",
        ed.text() == original,
        || "the buffer differs from the file".into(),
    );
}

/// PERF-01: lines scrolled into view before the idle chunks reach them are
/// styled by the positioning pass, before they paint.
fn scrolled_into_queue(ed: &LiveEditor, r: &mut Report) {
    // Raw mode first, so the stale lines would show markers that should
    // hide: the mismatch check sees those.
    ed.set_raw(true);
    settle();
    let n = ed.buffer().line_count();
    ed.view().scroll_to_pos(Pos::new(n / 2, 0), 0.0);
    settle();
    ed.set_raw(false);
    let queued = ed.restyle_pending();
    ed.view().vadjustment().unwrap().set_value(0.0);
    ed.position_now();
    let stale = ed.visible_style_mismatches();
    r.check(
        "queued lines scrolled into view are styled before they paint",
        stale == 0,
        || format!("{stale} mismatches on screen (restyle was queued: {queued})"),
    );
}

/// Drain the idle restyle, then compare it with a full restyle: None if
/// they match, else the first differing character offset.
pub(super) fn differs_from_full(ed: &LiveEditor) -> Option<usize> {
    ed.drain_restyle();
    let incremental = ed.style_snapshot();
    ed.restyle_all();
    let full = ed.style_snapshot();
    incremental
        .iter()
        .zip(&full)
        .position(|(a, b)| a != b)
        .or((incremental.len() != full.len()).then_some(usize::MAX))
}

/// PERF-01: edits that arrive while idle chunks are still queued (the
/// queue moves with each edit), then a cut and paste of a structural
/// range, all end up exactly like a full restyle.
fn edits_mid_chunk(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    let n = b.line_count();
    let edit = |line: i32, s: &str| {
        let mut it = ed.view().iter_at(Pos::new(line, 0));
        b.begin_user_action();
        b.insert(&mut it, s);
        b.end_user_action();
        ed.reparse_now();
    };
    let top = ed.first_body_pos().line + 1;
    edit(top, "````\n");
    let first = ed.one_chunk();
    edit(n / 2, "\n\n");
    ed.one_chunk();
    edit(n * 3 / 4, "````\n");
    edit(top + 2, "a");
    let diff = differs_from_full(ed);
    r.check(
        "edits between idle chunks end up like a full restyle",
        diff.is_none(),
        || {
            format!(
                "first chunk ran: {}, first difference {diff:?}",
                first.is_some()
            )
        },
    );

    // Cut a range starting at a structural line (a fence or a table), then
    // paste it back where it was.
    ed.load(original);
    let lines: Vec<&str> = original.lines().collect();
    let start = (n / 3..n)
        .find(|l| {
            lines
                .get(*l as usize)
                .is_some_and(|t| t.starts_with("```") || t.starts_with('|'))
        })
        .unwrap_or(n / 3);
    let len = 120.min((n - start - 1).max(1));
    let (s, e) = (
        ed.view().iter_at(Pos::new(start, 0)),
        ed.view().iter_at(Pos::new(start + len, 0)),
    );
    b.select_range(&s, &e);
    let clipboard = ed.view().clipboard();
    b.cut_clipboard(&clipboard, true);
    ed.reparse_now();
    ed.one_chunk();
    let cut = differs_from_full(ed);
    let want = original.len();
    b.paste_clipboard(&clipboard, None, true);
    let ctx = gtk::glib::MainContext::default();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while ed.text().len() != want && std::time::Instant::now() < end {
        ctx.iteration(false);
    }
    ed.reparse_now();
    let pasted = differs_from_full(ed);
    r.check(
        "cutting and pasting back a structural range restyles like a full restyle",
        cut.is_none() && pasted.is_none() && ed.text() == original,
        || {
            format!(
                "lines {start}..{}: after the cut {cut:?}, after the paste {pasted:?}, text restored {}",
                start + len,
                ed.text() == original
            )
        },
    );
}

/// §6.1 G9, PERF-02: right after a load no overlay shows anywhere but
/// where it settles (hidden is fine): GTK hasn't measured the new lines.
fn overlays_after_load(ed: &LiveEditor, original: &str, r: &mut Report) {
    let mut other = String::from("# Another note\n\n");
    for i in 0..40 {
        other.push_str(&format!("- [ ] task {i}\n\n![x|300](missing-{i}.png)\n\n"));
    }
    ed.load(&other);
    settle();
    ed.load(original);
    let immediate = ed.overlay_spots();
    settle();
    let settled = ed.overlay_spots();
    let wrong: Vec<_> = immediate
        .iter()
        .filter(|s| s.0.is_none() || !settled.contains(s))
        .collect();
    r.check(
        "overlays shown right after a load are where they settle",
        wrong.is_empty(),
        || format!("{} shown at other spots: {wrong:?}", wrong.len()),
    );
}

/// PERF-01: after a structural edit (opening a fence nothing closes), the
/// visible-first, then idle-chunked restyle ends up exactly like a full
/// restyle; and so does undoing it.
fn structural_edit(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    let line = ed.first_body_pos().line + 1;
    let mut it = ed.view().iter_at(Pos::new(line, 0));
    b.begin_user_action();
    b.insert(&mut it, "````\n");
    b.end_user_action();
    ed.reparse_now();
    let chunks = ed.drain_restyle();
    let incremental = ed.style_snapshot();
    ed.restyle_all();
    let full = ed.style_snapshot();
    let first_diff = incremental.iter().zip(&full).position(|(a, b)| a != b);
    r.check(
        "a structural edit's chunked restyle matches a full restyle",
        first_diff.is_none() && incremental.len() == full.len(),
        || format!("first differing character offset {first_diff:?}"),
    );
    println!("info structural edit: {} idle chunks", chunks.len());
    b.undo();
    ed.reparse_now();
    ed.drain_restyle();
    let undone = ed.style_snapshot();
    ed.restyle_all();
    let first_diff = undone
        .iter()
        .zip(&ed.style_snapshot())
        .position(|(a, b)| a != b);
    r.check(
        "undoing it restores the text and the styling",
        ed.text() == original && first_diff.is_none(),
        || {
            format!(
                "text restored {}, first differing character offset {first_diff:?}",
                ed.text() == original
            )
        },
    );
}

/// ED-12: in a revealed table, inline Markdown in cells stays plain
/// monospace: nothing hidden, no inline style.
fn table_cells_raw(ed: &LiveEditor, r: &mut Report) {
    ed.load(
        "Above\n\n| **b** [l](http://x.io) | `c` [[W]] #t |\n|---|---|\n| ==h== ~~s~~ *e* | x |\n",
    );
    ed.place_cursor(Pos::new(2, 4));
    ed.reparse_now();
    let bad: Vec<_> = (2..=4)
        .map(|l| (l, ed.hidden_or_styled_chars(l)))
        .filter(|(_, n)| *n > 0)
        .collect();
    r.check(
        "a revealed table's cells have no hidden or inline-styled text",
        bad.is_empty(),
        || format!("lines with hidden/styled characters: {bad:?}"),
    );
}

/// ED-12 and FILE-03: arrowing down into a collapsed table lands on its
/// first row, and walking through it without typing changes nothing.
fn tables(ed: &LiveEditor, original: &str, r: &mut Report) {
    let table = ed.with_model(|m| {
        m.widgets.iter().find_map(|w| match w {
            burrow_core::markdown::Widget::Table {
                first_line,
                last_line,
                ..
            } => Some((*first_line, *last_line)),
            _ => None,
        })
    });
    let Some((first, last)) = table else {
        r.skip("tables", "no table in this note");
        return;
    };
    let start = Pos::new((first - 2).max(0), 0);
    let path = super::nav::walk(ed, start, gtk::MovementStep::DisplayLines, 1, 8);
    let entered = path.iter().find(|p| p.line >= first);
    r.check(
        "arrowing down into a table lands on its first row",
        entered.is_some_and(|p| p.line == first),
        || format!("path {path:?}, table {first}..={last}"),
    );
    r.check(
        "moving through a table changes nothing",
        ed.text() == original,
        || "the text changed".into(),
    );
}

/// Run the main loop for `ms` milliseconds, so idle work and image decoding
/// finish.
pub fn pump(ms: u64) {
    let ctx = gtk::glib::MainContext::default();
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        while ctx.pending() {
            ctx.iteration(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Pump the main loop until `done` or `ms` pass.
pub fn wait_for(ms: u64, done: impl Fn() -> bool) -> bool {
    for _ in 0..ms / 20 {
        if done() {
            return true;
        }
        pump(20);
    }
    done()
}

/// ED-11: images decode off the main thread and show at their hinted size;
/// remote and missing ones show placeholders. Prints what it saw, so a
/// note without images (or without the fixture PNG) is visible in the log.
fn images(ed: &LiveEditor, r: &mut Report) {
    pump(1000);
    let states = ed.image_states();
    if states.is_empty() {
        r.skip("images", "no images in this note");
        return;
    }
    for (i, (size, picture)) in states.iter().enumerate() {
        println!(
            "image {i}: {}x{} {}",
            size.0,
            size.1,
            if *picture { "picture" } else { "placeholder" }
        );
    }
    let sources = ed.with_model(|m| {
        m.widgets
            .iter()
            .filter_map(|w| match w {
                burrow_core::markdown::Widget::Image { source, .. } => Some(source.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    });
    let remote_ok = sources.iter().zip(&states).all(|(s, (size, picture))| {
        !matches!(s, burrow_core::markdown::ImageSource::Remote(_))
            || (!picture && *size == (240, 60))
    });
    r.check(
        "remote images show a 240 x 60 placeholder",
        remote_ok,
        || format!("{states:?}"),
    );
    let local_ok = sources.iter().zip(&states).all(|(s, (_, picture))| {
        let exists = crate::editor::images::resolve(&ed.base_dir(), s).is_some_and(|p| p.exists());
        *picture == exists
    });
    r.check(
        "local images that exist show as pictures, others as placeholders",
        local_ok,
        || format!("{states:?}"),
    );
}

/// ED-19: clicking a checkbox changes exactly one character, and one undo
/// restores it.
fn checkbox_toggle(ed: &LiveEditor, r: &mut Report) {
    if ed.task_count() == 0 {
        r.skip("checkbox", "no tasks in this note");
        return;
    }
    // A pointer can only click what's on screen.
    ed.scroll_to_nth_task(0);
    settle();
    let before = ed.text();
    let hit = ed.click_nth_task(0);
    ed.reparse_now();
    let after = ed.text();
    let diff = before
        .chars()
        .zip(after.chars())
        .filter(|(a, b)| a != b)
        .count();
    r.check(
        "a checkbox click changes exactly one character",
        hit && diff == 1 && before.len() == after.len(),
        || format!("hit {hit}, {diff} characters changed"),
    );
    ed.buffer().undo();
    ed.reparse_now();
    r.check(
        "one undo restores the checkbox",
        ed.text() == before,
        || "the text differs after undo".into(),
    );
}

/// ED-19, ED-23: Ctrl+Enter toggles the task on the cursor's line; and
/// toggles that arrive before the HIGH_IDLE re-parse (a key or click right
/// after an edit) act on the current text, never a stale model's positions.
fn stale_task_toggles(ed: &LiveEditor, r: &mut Report) {
    let note = "- [ ] a\n- [x] b\nplain\n";
    let b = ed.buffer().clone();
    ed.load(note);
    ed.place_cursor(Pos::new(0, 7));
    let toggled = ed.ctrl_enter();
    let after = ed.text();
    ed.reparse_now();
    b.undo();
    let undone = ed.text() == note;
    ed.place_cursor(Pos::new(2, 2));
    let plain = !ed.ctrl_enter() && ed.text() == note;
    r.check(
        "Ctrl+Enter toggles the cursor's task, one undo restores it, and a plain line ignores it",
        toggled && after == "- [x] a\n- [x] b\nplain\n" && undone && plain,
        || format!("toggled {toggled}, text {after:?}, undone {undone}, plain line {plain}"),
    );

    // A new line above the tasks, then Ctrl+Enter with no re-parse between.
    ed.load(note);
    ed.place_cursor(Pos::new(0, 0));
    b.begin_user_action();
    b.insert_at_cursor("\n");
    b.end_user_action();
    let pending = ed.restyle_pending();
    ed.ctrl_enter();
    let got = ed.text();
    r.check(
        "Ctrl+Enter right after an edit toggles the task now on the cursor's line",
        pending && got == "\n- [x] a\n- [x] b\nplain\n",
        || format!("re-parse pending {pending}, text {got:?}"),
    );

    // Text typed before a task's marker, then a click on its checkbox with
    // no re-parse between: the line is no longer a task.
    let note = "- [ ] a\n- [ ] b\n";
    ed.load(note);
    settle();
    let centre = ed.task_centre(1);
    let mut it = ed.view().iter_at(Pos::new(1, 0));
    b.begin_user_action();
    b.insert(&mut it, "zz");
    b.end_user_action();
    let pending = ed.restyle_pending();
    if let Some((x, y)) = centre {
        ed.click_at(x, y);
    }
    let got = ed.text();
    r.check(
        "a checkbox click right after an edit acts on the current text",
        centre.is_some() && pending && got == "- [ ] a\nzz- [ ] b\n",
        || format!("checkbox at {centre:?}, re-parse pending {pending}, text {got:?}"),
    );

    // The last line of defence: a toggle whose position doesn't hold a
    // checkbox symbol changes nothing.
    ed.load("- [ ] a\n");
    let mut it = ed.view().iter_at(Pos::new(0, 0));
    b.begin_user_action();
    b.insert(&mut it, "z");
    b.end_user_action();
    ed.toggle_nth_task(0);
    let got = ed.text();
    r.check(
        "a toggle refuses a position that isn't a checkbox symbol",
        got == "z- [ ] a\n",
        || format!("text {got:?}"),
    );
}

/// Let GTK lay out and run idle work, so scrolling and positioning settle.
fn settle() {
    let ctx = gtk::glib::MainContext::default();
    for _ in 0..50 {
        while ctx.iteration(false) {}
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// G5: overlays far from the viewport aren't shown or hit-testable, and
/// show up (and work) once scrolled to. Also: a toggle keeps the caret.
fn far_task_overlays(ed: &LiveEditor, r: &mut Report) {
    let mut text = String::new();
    for i in 0..130 {
        text.push_str(&format!("Paragraph {i}\n\n"));
    }
    text.push_str("- [ ] far task one\n- [ ] far task two\n");
    ed.load(&text);
    settle();
    ed.view().vadjustment().unwrap().set_value(0.0);
    settle();
    r.check(
        "no task overlay shows for tasks far below the viewport",
        ed.visible_overlays() == 0,
        || format!("{} overlays visible at scroll 0", ed.visible_overlays()),
    );
    r.check(
        "a click at the origin hits no overlay",
        ed.overlay_hit(1.0, 1.0).is_none() && ed.overlay_hit(10.0, 10.0).is_none(),
        || "an overlay answered at the top-left".into(),
    );
    ed.scroll_to_nth_task(0);
    settle();
    ed.place_cursor(Pos::new(0, 0));
    settle();
    r.check(
        "scrolling to a far task shows its checkbox",
        ed.visible_overlays() >= 1,
        || "no overlay after scrolling".into(),
    );
    let hit = ed.click_nth_task(1);
    r.check(
        "the far checkbox toggles the right task",
        hit && ed
            .text()
            .ends_with("- [ ] far task one\n- [x] far task two\n"),
        || {
            format!(
                "hit {hit}, text tail {:?}",
                &ed.text()[ed.text().len() - 40..]
            )
        },
    );
    // ED-19: the caret keeps its place when it's right before the symbol.
    let Some(sym) = ed.nth_task_symbol(0) else {
        return;
    };
    ed.place_cursor(sym);
    let before = ed.cursor_pos();
    ed.toggle_nth_task(0);
    r.check(
        "toggling a task keeps the caret where it was",
        ed.cursor_pos() == before,
        || format!("caret {:?} became {:?}", before, ed.cursor_pos()),
    );
}

/// ED-05: the cursor stays out of hidden front matter, and Backspace at
/// the first body character can't delete into it.
fn front_matter_guard(ed: &LiveEditor, original: &str, r: &mut Report) {
    let Some(fm) = ed.with_model(|m| m.front_matter) else {
        r.skip("front matter", "this note has none");
        return;
    };
    let body = ed.first_body_pos();
    // Worked out from the text, not the model the editor placed it from:
    // the line after the closing `---`.
    let after_fence = original
        .split_inclusive('\n')
        .enumerate()
        .skip(1)
        .find(|(_, l)| l.trim_end() == "---")
        .map(|(i, _)| Pos::new(i as i32 + 1, 0));
    r.check(
        "opening puts the cursor at the first body position",
        ed.cursor_pos() == body && after_fence == Some(body),
        || {
            format!(
                "cursor at {:?}, model says the body starts at {body:?}, the text says {after_fence:?}",
                ed.cursor_pos()
            )
        },
    );
    let inside = (fm.start.line..fm.end.line).all(|l| {
        ed.place_cursor(Pos::new(l, 1));
        ed.cursor_pos() == body
    });
    r.check(
        "the cursor never rests in hidden front matter",
        inside,
        || "a cursor placed inside stayed there".into(),
    );
    ed.place_cursor(body);
    ed.view().emit_backspace();
    r.check(
        "Backspace at the first body character is refused",
        ed.text() == original,
        || "the front matter changed".into(),
    );
    let b = ed.buffer().clone();
    b.select_range(&b.start_iter(), &b.end_iter());
    b.delete_selection(true, true);
    let emptied = ed.text().is_empty();
    b.undo();
    r.check(
        "deleting a selection that covers the front matter is allowed",
        emptied && ed.text() == original,
        || format!("emptied {emptied}, restored {}", ed.text() == original),
    );
}

/// ED-05: the guard holds while a re-parse is pending. Type at the first
/// body character, then Backspace twice with no re-parse between: the
/// second must not join the body to the closing fence.
fn front_matter_guard_pending(ed: &LiveEditor, original: &str, r: &mut Report) {
    if ed.with_model(|m| m.front_matter).is_none() {
        r.skip("front matter while pending", "this note has none");
        return;
    }
    let b = ed.buffer().clone();
    ed.place_cursor(ed.first_body_pos());
    b.begin_user_action();
    b.insert_at_cursor("a");
    b.end_user_action();
    let pending = ed.restyle_pending();
    ed.view().emit_backspace();
    ed.view().emit_backspace();
    r.check(
        "Backspace into front matter is refused while a re-parse is pending",
        pending && ed.text() == original,
        || {
            let t = ed.text();
            let l = ed.first_body_pos().line as usize;
            let near: Vec<&str> = t.lines().skip(l.saturating_sub(2)).take(3).collect();
            format!("re-parse pending {pending}; the lines near the body start are now {near:?}")
        },
    );
}

/// Type `text` at the cursor, as one user action.
fn type_text(ed: &LiveEditor, text: &str) {
    let b = ed.buffer();
    b.begin_user_action();
    b.insert_at_cursor(text);
    b.end_user_action();
}

/// PROP-06, §20: front matter that isn't valid YAML stays visible, and the
/// user can fix it by typing. It stays open while the cursor is inside it,
/// and ED-05 hides it once the cursor has left.
fn invalid_front_matter(ed: &LiveEditor, r: &mut Report) {
    ed.load("---\nkey: [open\n---\nBody\n");
    r.check(
        "invalid front matter isn't hidden",
        ed.with_model(|m| m.front_matter).is_none()
            && (0..3).all(|l| ed.hidden_or_styled_chars(l) == 0),
        || "a line of the block carries a hiding tag".into(),
    );
    // No block, a warning after the opening `---`, in
    // both modes, and nothing added to the text.
    settle();
    let shown = ed.front_warning_shown();
    ed.set_raw(true);
    settle();
    let raw = ed.front_warning_shown();
    ed.set_raw(false);
    settle();
    r.check(
        "invalid front matter has a warning after its opening line",
        shown && raw && ed.text() == "---\nkey: [open\n---\nBody\n",
        || format!("shown {shown}, in raw mode {raw}, text {:?}", ed.text()),
    );
    ed.load("---\n- a\n- b\n---\nBody\n");
    settle();
    r.check(
        "front matter that isn't a map has the warning too",
        ed.front_warning_shown() && ed.with_model(|m| m.front_matter).is_none(),
        || "no warning, or the block is hidden".into(),
    );
    ed.load("---\nkey: [open\n---\nBody\n");
    let inside = Pos::new(1, 6);
    ed.place_cursor(inside);
    r.check(
        "the cursor can rest in invalid front matter",
        ed.cursor_pos() == inside,
        || format!("placed at {inside:?}, now at {:?}", ed.cursor_pos()),
    );

    // The closing bracket makes it valid; the next character stays beside it.
    ed.load("---\nkey: [open\nb: 1\n---\nBody\n");
    ed.place_cursor(Pos::new(1, 10));
    type_text(ed, "]");
    settle();
    type_text(ed, "x");
    settle();
    r.check(
        "typing on after the block turns valid stays in the block",
        ed.text() == "---\nkey: [open]x\nb: 1\n---\nBody\n" && ed.cursor_pos() == Pos::new(1, 12),
        || format!("text {:?}, cursor {:?}", ed.text(), ed.cursor_pos()),
    );

    // Replacing a selection deletes first, which alone makes the block valid.
    ed.load("---\nkey: [a\n---\nBody\n");
    let b = ed.buffer().clone();
    b.select_range(
        &ed.view().iter_at(Pos::new(1, 5)),
        &ed.view().iter_at(Pos::new(1, 6)),
    );
    b.begin_user_action();
    b.delete_selection(true, true);
    b.insert_at_cursor("x");
    b.end_user_action();
    settle();
    r.check(
        "replacing a selection in invalid front matter stays in the block",
        ed.text() == "---\nkey: xa\n---\nBody\n" && ed.cursor_pos() == Pos::new(1, 6),
        || format!("text {:?}, cursor {:?}", ed.text(), ed.cursor_pos()),
    );

    // Backspace makes it valid, and the next Backspace still works.
    ed.load("---\nkey: [ab\n---\nBody\n");
    ed.place_cursor(inside);
    ed.view().emit_backspace();
    ed.view().emit_backspace();
    settle();
    r.check(
        "Backspace keeps working as the block turns valid",
        ed.text() == "---\nkey:ab\n---\nBody\n" && ed.cursor_pos() == Pos::new(1, 4),
        || format!("text {:?}, cursor {:?}", ed.text(), ed.cursor_pos()),
    );

    // Valid, with the cursor inside: open. Leaving hides it.
    ed.load("---\nkey: [a\n---\nBody\n");
    ed.place_cursor(inside);
    ed.view().emit_backspace();
    settle();
    r.check(
        "valid front matter stays open while the cursor is inside it",
        ed.with_model(|m| m.front_matter).is_none() && ed.cursor_pos() == Pos::new(1, 5),
        || format!("cursor {:?}", ed.cursor_pos()),
    );
    ed.place_cursor(Pos::new(3, 2));
    settle();
    r.check(
        "front matter that became valid is hidden once the cursor leaves",
        ed.with_model(|m| m.front_matter).is_some()
            && ed.hidden_or_styled_chars(1) > 0
            && ed.cursor_pos() == Pos::new(3, 2)
            && !ed.front_warning_shown(),
        || format!("cursor {:?}", ed.cursor_pos()),
    );

    // A block typed from nothing is open until the cursor leaves it too.
    ed.load("---\nkey: v\n\nBody\n");
    ed.place_cursor(Pos::new(2, 0));
    type_text(ed, "---");
    settle();
    r.check(
        "a block being typed stays open while the cursor is inside it",
        ed.with_model(|m| m.front_matter).is_none() && ed.cursor_pos() == Pos::new(2, 3),
        || format!("cursor {:?}", ed.cursor_pos()),
    );
    ed.place_cursor(Pos::new(3, 1));
    settle();
    r.check(
        "a typed block is hidden once the cursor leaves",
        ed.with_model(|m| m.front_matter).is_some(),
        || "the model has no front matter".into(),
    );
}

/// The first line the view shows, the scroll position, and where the view
/// itself draws from, less the top margin: out of step with the scroll
/// position when GTK moved it on its own (§6.1 G20).
fn view_top(ed: &LiveEditor) -> (i32, f64, f64) {
    let v = ed.view();
    let value = v.vadjustment().map_or(-1.0, |a| a.value());
    let drawn = f64::from(v.visible_rect().y() + v.top_margin());
    (v.visible_lines().0, value, drawn)
}

/// ED-06, ED-24 Show Markdown Syntax, switched at the
/// top of a note, keeps the top of the note in view. The switch hides the
/// properties block, so the header (here a stand-in row as tall as a block)
/// gets shorter and the text's top margin shrinks; switching back grows it
/// again. Checked on a short note after fixing invalid YAML by typing, and
/// on one longer than the window.
/// PROP-01 (Ben, §20): the faint Add property row takes room. The text's
/// margin follows the header becoming active at once, before a frame can
/// paint the row over the text, and goes back once the header is left.
fn active_row_takes_room(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
    let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
    row.set_size_request(-1, 40);
    row.set_visible(false);
    header.append_row(&row);
    let shown = row.clone();
    header.connect_active(move |on| shown.set_visible(on));
    ed.load("# Title\n\nBody\n");
    header.sync_top_margin();
    settle();
    let Some(widget) = header.title().parent() else {
        r.check("the faint row takes room: the header", false, || {
            "no header".into()
        });
        return;
    };
    let rest = ed.view().top_margin();
    widget.set_state_flags(gtk::StateFlags::PRELIGHT, false);
    let active = ed.view().top_margin();
    widget.unset_state_flags(gtk::StateFlags::PRELIGHT);
    settle();
    let left = ed.view().top_margin();
    r.check(
        "the faint row takes room at once, and gives it back",
        active == rest + 40 && left == rest && view_top(ed).1 == 0.0,
        || format!("margin at rest {rest}, active {active}, left {left}"),
    );
    header.connect_active(|_| {});
    row.set_visible(false);
}

fn raw_switch_keeps_the_top(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
    let block = gtk::Box::new(gtk::Orientation::Vertical, 0);
    block.set_size_request(-1, 300);
    header.append_row(&block);
    let switch = |raw: bool| {
        block.set_visible(!raw);
        ed.set_raw(raw);
        header.sync_top_margin_after_raw_switch();
        settle();
    };
    let long_front: String = (0..40).map(|i| format!("key{i}: {i}\n")).collect();
    let long_body: String = (0..120).map(|i| format!("Line {i}\n\n")).collect();
    let notes = [
        (
            "a short note fixed by typing",
            "---\nkey: [a\n---\n# Title\n\nBody\n".to_string(),
        ),
        (
            "a long note",
            format!("---\n{long_front}---\n# Title\n\n{long_body}"),
        ),
    ];
    for (what, text) in notes {
        ed.load(&text);
        header.sync_top_margin();
        settle();
        if what.contains("fixed") {
            ed.place_cursor(Pos::new(1, 8));
            type_text(ed, "]");
            settle();
            ed.place_cursor(Pos::new(5, 2));
            settle();
        }
        let before = view_top(ed);
        switch(true);
        let raw = view_top(ed);
        switch(false);
        let back = view_top(ed);
        r.check(
            &format!("Show Markdown Syntax at the top keeps the top in view: {what}"),
            ed.with_model(|m| m.front_matter).is_some()
                && before.1 == 0.0
                && before.2 == 0.0
                && raw.0 == 0
                && raw.1 == 0.0
                && raw.2 == 0.0
                && back.1 == 0.0
                && back.2 == 0.0,
            || {
                format!(
                    "(first line, value, drawn from): before {before:?}, raw {raw:?}, back {back:?}"
                )
            },
        );
    }
    // Scrolled into the text, the first line in view stays.
    ed.view().scroll_to_pos(Pos::new(120, 0), 0.0);
    settle();
    let before = view_top(ed);
    switch(true);
    let raw = view_top(ed);
    switch(false);
    let back = view_top(ed);
    r.check(
        "Show Markdown Syntax in the text keeps its first line in view",
        before.0 > 50 && raw.0 == before.0 && back.0 == before.0 && raw.1 == raw.2,
        || {
            format!(
                "(first line, value, drawn from): before {before:?}, raw {raw:?}, back {back:?}"
            )
        },
    );
    if let Some(parent) = block.parent().and_downcast::<gtk::Box>() {
        parent.remove(&block);
    }
    header.sync_top_margin();
}

/// G20 outside Ctrl+M (ED-24, PROP-06): front matter that turns invalid
/// (an undo after fixing it by typing) loses its block, so the header's
/// margin shrinks as the front matter's lines show. At the top of the note
/// the top stays in view, on a short note and a long one. The handler is
/// the pane's, with a stand-in row as tall as a block that shows while the
/// front matter is valid.
fn kind_change_keeps_the_top(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
    let block = gtk::Box::new(gtk::Orientation::Vertical, 0);
    block.set_size_request(-1, 300);
    block.set_visible(false);
    header.append_row(&block);
    let (b, h) = (block.clone(), header.clone());
    ed.connect_front_matter(move |parsed| {
        b.set_visible(matches!(parsed, Parsed::Block(_)));
        h.sync_top_margin_for(parsed);
    });
    let long_front: String = (0..40).map(|i| format!("key{i}: {i}\n")).collect();
    let long_body: String = (0..120).map(|i| format!("Line {i}\n\n")).collect();
    let notes = [
        (
            "a short note",
            "---\nkey: [a\n---\n# Title\n\nBody\n".to_string(),
        ),
        (
            "a long note",
            format!("---\nkey: [a\n{long_front}---\n# Title\n\n{long_body}"),
        ),
    ];
    for (what, text) in notes {
        ed.load(&text);
        settle();
        ed.place_cursor(Pos::new(1, 8));
        type_text(ed, "]");
        settle();
        // Leave the block, then go back to the top of the note.
        ed.place_cursor(Pos::new(ed.buffer().line_count() - 2, 0));
        settle();
        if let Some(adj) = ed.view().vadjustment() {
            adj.set_value(0.0);
        }
        settle();
        let valid = ed.with_model(|m| m.front_matter).is_some();
        let before = view_top(ed);
        ed.buffer().undo();
        settle();
        let after = view_top(ed);
        r.check(
            &format!("front matter turning invalid at the top keeps the top in view: {what}"),
            valid
                && ed.front_warning_shown()
                && before.1 == 0.0
                && before.2 == 0.0
                && after.0 == 0
                && after.1 == 0.0
                && after.2 == 0.0,
            || {
                format!(
                    "valid first {valid}, (first line, value, drawn from): before {before:?}, after {after:?}"
                )
            },
        );
    }
    ed.connect_front_matter(|_| {});
    if let Some(parent) = block.parent().and_downcast::<gtk::Box>() {
        parent.remove(&block);
    }
    header.sync_top_margin();
}

/// ED-05: undo and redo pass the guard. Edit the YAML in raw mode, switch
/// raw off, then undo: the buffer must return to the original.
fn undo_front_matter_edit(ed: &LiveEditor, original: &str, r: &mut Report) {
    let Some(fm) = ed.with_model(|m| m.front_matter) else {
        r.skip("undo in front matter", "this note has none");
        return;
    };
    let b = ed.buffer().clone();
    ed.set_raw(true);
    let mut it = ed.view().iter_at(Pos::new(fm.start.line + 1, 1));
    b.begin_user_action();
    b.insert(&mut it, "X");
    b.end_user_action();
    let edited = ed.text();
    ed.reparse_now();
    ed.set_raw(false);
    b.undo();
    let undone = ed.text() == original;
    b.redo();
    let redone = ed.text() == edited;
    b.undo();
    r.check(
        "undo and redo pass the guard after a raw-mode front matter edit",
        undone && redone && edited != original,
        || format!("undone {undone}, redone {redone}"),
    );
    // The undo put the cursor in the (hidden) front matter: once the main
    // loop has run the re-parse, it must be back in the body, so typing
    // can't edit hidden text.
    settle();
    let body = ed.first_body_pos();
    let cursor = ed.cursor_pos();
    b.begin_user_action();
    b.insert_at_cursor("Q");
    b.end_user_action();
    ed.reparse_now();
    let head = |t: &str| -> String { t.split_inclusive('\n').take(body.line as usize).collect() };
    let kept = head(&ed.text()) == head(original);
    r.check(
        "after that undo the cursor leaves the front matter, and typing lands in the body",
        cursor >= body && kept,
        || format!("cursor {cursor:?}, body starts at {body:?}, front matter kept {kept}"),
    );
    // Switching Show Markdown Syntax off with the cursor in the front
    // matter (it was being edited) moves the cursor to the body too.
    ed.load(original);
    ed.set_raw(true);
    ed.place_cursor(Pos::new(fm.start.line + 1, 1));
    let was_inside = ed.cursor_pos() < body;
    ed.set_raw(false);
    let cursor = ed.cursor_pos();
    r.check(
        "switching raw mode off moves the cursor out of the front matter",
        was_inside && cursor >= body,
        || format!("placed inside {was_inside}, cursor {cursor:?}, body starts at {body:?}"),
    );
}

/// ED-04: with a button held, moving the cursor reveals nothing until the
/// button is released.
fn deferred_reveal(ed: &LiveEditor, r: &mut Report) {
    let target = ed.with_model(|m| {
        m.elements
            .iter()
            .position(|e| e.kind == ElementKind::Inline)
            .map(|i| (i, m.elements[i].range))
    });
    let Some((i, range)) = target else {
        r.skip("deferred reveal", "no inline style in this note");
        return;
    };
    ed.place_cursor(Pos::new(range.start.line + 1, 0));
    ed.set_pointer_down(true);
    ed.place_cursor(Pos::new(range.start.line, range.start.col + 3));
    let held = ed.active()[i];
    // A re-parse with the button down (an edit elsewhere) mustn't reveal
    // what the held-back cursor sits in either.
    ed.reparse_now();
    let held_after_parse = ed.active()[i];
    ed.set_pointer_down(false);
    let released = ed.active()[i];
    r.check(
        "reveal waits for the button release",
        !held && released,
        || format!("active while held {held}, after release {released}"),
    );
    r.check(
        "a re-parse with the button down reveals nothing either",
        !held_after_parse,
        || "the re-parse revealed the element under the held-back cursor".into(),
    );
    keep_revealed_through_reparse(ed, r);
}

/// §6.1 G11: every pixel of every line on screen maps to an iter without
/// aborting. `gtk_text_layout_get_iter_at_position` mixes raw and visible
/// byte counts when the pointer is in a line's bottom margin, and every
/// pointer path in GtkTextView goes through it. This is a test harness, so
/// it may call `iter_at_location` (the editor code may not, G1/G2): the
/// point is to prove it's safe. A failure aborts the process.
fn pointer_sweep(ed: &LiveEditor, r: &mut Report) {
    let first_of = |kind: ElementKind| {
        ed.with_model(|m| {
            m.elements
                .iter()
                .find(|e| e.kind == kind)
                .map(|e| e.range.start.line)
        })
    };
    let states = [
        ("cursor at the start", Some(ed.first_body_pos()), false),
        (
            "cursor on a heading",
            first_of(ElementKind::Heading).map(|l| Pos::new(l, 3)),
            false,
        ),
        (
            "cursor on an image",
            first_of(ElementKind::Image).map(|l| Pos::new(l, 4)),
            false,
        ),
        (
            "cursor in a callout",
            first_of(ElementKind::Callout).map(|l| Pos::new(l, 3)),
            false,
        ),
        ("raw mode", Some(ed.first_body_pos()), true),
    ];
    let mut probes = 0u64;
    for (name, at, raw) in states {
        let Some(at) = at else { continue };
        ed.set_raw(raw);
        ed.place_cursor(at);
        ed.view().scroll_to_pos(Pos::new(at.line, 0), 0.0);
        settle();
        ed.position_now();
        let (first, last) = ed.view().visible_lines();
        let width = ed.view().width();
        let margin = ed.view().column_margin();
        let xs = [margin + 1, width / 2, (width - margin - 1).max(margin + 1)];
        let before = probes;
        for line in first..=last {
            let (y, h) = ed.view().line_yrange(&ed.view().iter_at(Pos::new(line, 0)));
            for y in y..y + h {
                for x in xs {
                    let _ = ed.view().iter_at_location(x, y);
                    probes += 1;
                }
            }
        }
        r.check(
            &format!("pointer sweep survives ({name})"),
            probes > before,
            || "no pixels were probed".into(),
        );
    }
    ed.set_raw(false);
}

/// §6.1 G11: no line holds hidden text and space below lines at once.
fn g11_guard(ed: &LiveEditor, state: &str, r: &mut Report) {
    ed.drain_restyle();
    let bad = ed.g11_violations();
    r.check(
        &format!("no line mixes hidden text and space below ({state})"),
        bad.is_empty(),
        || format!("lines {bad:?}"),
    );
}

/// PERF-01: revealing and hiding syntax beside a pill moves its room and
/// indent, so the result must match a full restyle, cursor on or off.
fn reveal_pills_match_full(ed: &LiveEditor, r: &mut Report) {
    let lines: Vec<i32> = ed.with_model(|m| {
        let mut l: Vec<i32> = m
            .styles
            .iter()
            .filter(|(s, _)| matches!(s, Style::Tag | Style::InlineCode))
            .map(|(_, r)| r.start.line)
            .collect();
        l.dedup();
        l.truncate(40);
        l
    });
    let off = ed.first_body_pos();
    let mut bad = Vec::new();
    for &line in &lines {
        ed.place_cursor(Pos::new(line, 0));
        if differs_from_full(ed).is_some() {
            bad.push((line, "revealed"));
        }
        ed.place_cursor(off);
        if differs_from_full(ed).is_some() {
            bad.push((line, "hidden again"));
        }
    }
    r.check(
        "revealing and hiding lines with pills matches a full restyle",
        bad.is_empty(),
        || format!("{bad:?}"),
    );
}

/// FILE-03: revealing and hiding never change the text.
fn reveal_sweep(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    let mut ever_active = 0usize;
    for line in 0..b.line_count() {
        for col in [0, 1, 2, 5, 9, 1000] {
            ed.place_cursor(Pos::new(line, col));
            ever_active += ed.active().iter().filter(|a| **a).count();
        }
        // Select the whole line, as a triple-click does.
        let s = ed.view().iter_at(Pos::new(line, 0));
        let e = ed.view().iter_at(Pos::new(line + 1, 0));
        b.select_range(&s, &e);
    }
    let elements = ed.with_model(|m| m.elements.len());
    r.check(
        "the reveal sweep revealed elements, and hid them again",
        elements == 0 || (ever_active > 0 && ed.active().iter().filter(|a| **a).count() <= 1),
        || format!("{ever_active} reveals over {elements} elements"),
    );
    ed.set_raw(true);
    g11_guard(ed, "in raw mode", r);
    ed.set_raw(false);
    r.check(
        "reveal and hide sweep keeps the text",
        ed.text() == original,
        || "text changed during the sweep".into(),
    );
}

/// Typing in 30 places, then undoing everything, gives the original.
fn type_then_undo(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    // Type in the body only: hidden front matter can't take the cursor.
    let first = ed.first_body_pos().line;
    let lines = (b.line_count() - first).max(1);
    for i in 0..30 {
        let line = first + (i * 7919) % lines;
        let mut it = ed.view().iter_at(Pos::new(line, 1));
        b.begin_user_action();
        b.insert(&mut it, if i % 5 == 0 { "\n" } else { "a" });
        b.end_user_action();
        ed.reparse_now();
    }
    // PERF-01: the incremental restyle must match a full one exactly.
    ed.drain_restyle();
    let incremental = ed.style_snapshot();
    ed.restyle_all();
    let full = ed.style_snapshot();
    let first_diff = incremental.iter().zip(&full).position(|(a, b)| a != b);
    r.check(
        "incremental restyle matches a full restyle",
        first_diff.is_none() && incremental.len() == full.len(),
        || format!("first differing character offset {first_diff:?}"),
    );
    let mut undos = 0;
    while b.can_undo() && undos < 1000 {
        b.undo();
        undos += 1;
    }
    ed.reparse_now();
    r.check(
        "typing then undoing restores the text",
        ed.text() == original,
        || format!("after {undos} undos the text differs"),
    );
}

/// FILE-01: in a CRLF file typed and pasted line breaks are inserted as
/// `\r\n`, in an LF file pasted `\r\n` becomes `\n`, and each is one undo
/// step. Uses an editor of its own, so the one under test keeps loading text
/// verbatim.
fn file_line_endings(r: &mut Report) {
    let run = |text: &str, nl: &'static str, insert: &dyn Fn(&LiveEditor)| -> (String, String) {
        let ed = LiveEditor::new(std::path::PathBuf::new());
        ed.load(text);
        ed.set_newline(nl);
        let b = ed.buffer().clone();
        b.set_enable_undo(true);
        b.place_cursor(&b.end_iter());
        insert(&ed);
        let after = ed.text();
        b.undo();
        (after, ed.text())
    };
    // A load is verbatim whatever the last `set_newline` said (ED-01), so
    // a reload can't rewrite a mixed-ending note.
    {
        let ed = LiveEditor::new(std::path::PathBuf::new());
        ed.load("one\r\n");
        ed.set_newline("\r\n");
        let mixed = "a\r\nb\nc\r\n";
        ed.load(mixed);
        r.check(
            "a load after set_newline(CRLF) keeps mixed endings byte for byte",
            ed.text() == mixed,
            || format!("buffer {:?}", ed.text()),
        );
    }
    // Enter: GtkTextView inserts "\n" at the cursor.
    let (after, undone) = run("one\r\ntwo\r\n", "\r\n", &|ed| {
        ed.view().emit_by_name::<()>("insert-at-cursor", &[&"\n"]);
    });
    r.check(
        "Enter in a CRLF file inserts \\r\\n, as one undo step",
        after == "one\r\ntwo\r\n\r\n" && undone == "one\r\ntwo\r\n",
        || format!("after {after:?}, undone {undone:?}"),
    );
    // A paste: several lines at once, some already CRLF.
    let (after, undone) = run("one\r\n", "\r\n", &|ed| {
        ed.buffer().insert_interactive_at_cursor("a\nb\r\nc", true);
    });
    r.check(
        "pasted line breaks in a CRLF file become \\r\\n, as one undo step",
        after == "one\r\na\r\nb\r\nc" && undone == "one\r\n",
        || format!("after {after:?}, undone {undone:?}"),
    );
    let (after, undone) = run("one\ntwo\n", "\n", &|ed| {
        ed.buffer().insert_interactive_at_cursor("a\r\nb\nc", true);
    });
    r.check(
        "pasted CRLF in an LF file becomes \\n, as one undo step",
        after == "one\ntwo\na\nb\nc" && undone == "one\ntwo\n",
        || format!("after {after:?}, undone {undone:?}"),
    );
}

/// Line `line` of `original`, without its delimiter.
fn original_line(original: &str, line: i32) -> String {
    let l = original.split('\n').nth(line as usize).unwrap_or("");
    l.strip_suffix('\r').unwrap_or(l).to_string()
}

/// The clipboard's text, waiting up to 5 s for it.
fn read_clipboard(ed: &LiveEditor) -> Option<String> {
    use std::cell::RefCell;
    use std::rc::Rc;
    let clipboard = ed.view().clipboard();
    let got: Rc<RefCell<Option<Option<String>>>> = Rc::default();
    let g = got.clone();
    let ctx = gtk::glib::MainContext::default();
    ctx.spawn_local(async move {
        let text = clipboard.read_text_future().await.ok().flatten();
        *g.borrow_mut() = Some(text.map(|t| t.to_string()));
    });
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while got.borrow().is_none() && std::time::Instant::now() < end {
        if !ctx.iteration(false) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    got.take().flatten()
}

/// The first line with an inline style or wikilink, other than `not`.
fn rendered_line(ed: &LiveEditor, not: i32) -> Option<i32> {
    ed.with_model(|m| {
        m.elements
            .iter()
            .filter(|e| matches!(e.kind, ElementKind::WikiLink | ElementKind::Inline))
            .map(|e| e.range.start.line)
            .find(|l| *l != not)
    })
}

/// Copying a rendered line (selected, so revealed) puts its raw Markdown,
/// from the file, on the clipboard.
fn copy_rendered_line(ed: &LiveEditor, original: &str, r: &mut Report) {
    let Some(line) = rendered_line(ed, -1) else {
        r.skip("copy", "no wikilink or inline style in this note");
        return;
    };
    let b = ed.buffer().clone();
    ed.place_cursor(Pos::new(0, 0));
    let s = ed.view().iter_at(Pos::new(line, 0));
    let e = ed.view().iter_at(Pos::new(line, i32::MAX));
    b.select_range(&s, &e);
    ed.view().emit_copy_clipboard();
    let got = read_clipboard(ed);
    let want = original_line(original, line);
    r.check(
        "copying a rendered line gives its raw Markdown",
        got.as_deref() == Some(want.as_str()),
        || format!("line {line}: got {got:?}, want {want:?}"),
    );
}

/// Ruling 17: copy takes the raw Markdown even while the selection's
/// markers are still hidden (reveal deferred under a held button, ED-04).
fn copy_hidden_markers(ed: &LiveEditor, original: &str, r: &mut Report) {
    let last = ed.buffer().line_count() - 1;
    let Some(line) = rendered_line(ed, last) else {
        r.skip(
            "copy with hidden markers",
            "no wikilink or inline style in this note",
        );
        return;
    };
    let b = ed.buffer().clone();
    ed.place_cursor(Pos::new(last, 0));
    ed.set_pointer_down(true);
    let s = ed.view().iter_at(Pos::new(line, 0));
    let e = ed.view().iter_at(Pos::new(line, i32::MAX));
    b.select_range(&s, &e);
    let hidden = ed.hidden_or_styled_chars(line) > 0;
    ed.view().emit_copy_clipboard();
    ed.set_pointer_down(false);
    let got = read_clipboard(ed);
    let want = original_line(original, line);
    r.check(
        "copying a line whose markers are hidden gives its raw Markdown",
        got.as_deref() == Some(want.as_str()),
        || format!("line {line} (hidden or styled: {hidden}): got {got:?}, want {want:?}"),
    );
}

/// Ruling 17: copying the whole note (hidden front matter included) gives
/// the file's bytes; cutting it all and pasting it back restores the note.
fn copy_and_cut_whole_note(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    b.select_range(&b.start_iter(), &b.end_iter());
    ed.view().emit_copy_clipboard();
    let got = read_clipboard(ed);
    r.check(
        "copying the whole note gives the file's text",
        got.as_deref() == Some(original),
        || {
            format!(
                "got {} bytes, want {}",
                got.as_ref().map_or(0, String::len),
                original.len()
            )
        },
    );
    b.select_range(&b.start_iter(), &b.end_iter());
    ed.view().emit_cut_clipboard();
    let emptied = ed.text().is_empty();
    // What another app would paste: GTK pastes its own copies from a rich
    // buffer, hidden text and all, so check the plain text too.
    let cut = read_clipboard(ed);
    ed.reparse_now();
    ed.view().emit_paste_clipboard();
    let ctx = gtk::glib::MainContext::default();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while ed.text().is_empty() && std::time::Instant::now() < end {
        if !ctx.iteration(false) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    let restored = ed.text() == original;
    r.check(
        "cutting the whole note gives the file's text, and pasting it back restores it",
        emptied && cut.as_deref() == Some(original) && restored,
        || {
            format!(
                "emptied {emptied}, clipboard {} bytes, restored {restored} ({} bytes, want {})",
                cut.as_ref().map_or(0, String::len),
                ed.text().len(),
                original.len()
            )
        },
    );
}

/// ED-11: a missing, failed or remote image is always a 240 x 60
/// placeholder, whatever its size hint or name length, as really allocated;
/// and an image on a last line with no trailing newline still fits (G7).
fn placeholders(ed: &LiveEditor, r: &mut Report) {
    let long = "a-very-long-file-name-that-would-widen-the-placeholder-if-it-could.png";
    let note = format!(
        "# T\n\n![x|500]({long})\n\n![[{long}|400x90]]\n\n![r|300](https://example.com/{long})\n\ntext\n\n![[missing-last.png]]"
    );
    ed.load(&note);
    pump(600);
    settle();
    let alloc = ed.image_allocations();
    r.check(
        "missing, embed and remote images allocate exactly 240 x 60",
        alloc.len() == 4 && alloc.iter().all(|a| *a == (240, 60)),
        || format!("{alloc:?}"),
    );
    let fits = ed.image_fits();
    r.check(
        "an image on the last line, with no trailing newline, fits its space",
        fits.len() == 4 && fits.iter().all(|f| *f),
        || format!("{fits:?}"),
    );
}

/// ED-12: tables with the same rows and column width share one measured
/// height, and every one of them reserves it, not only the first to be
/// measured: the incremental state equals a full restyle.
fn identical_tables(ed: &LiveEditor, r: &mut Report) {
    let t = "| A | B |\n|---|---|\n| 1 | 2 |\n";
    ed.load(&format!("# T\n\n{t}\ntext\n\n{t}\ntext\n\n{t}\nend\n"));
    pump(800);
    settle();
    let differs = differs_from_full(ed);
    r.check(
        "identical tables all reserve their measured height",
        differs.is_none(),
        || format!("first difference from a full restyle at {differs:?}"),
    );
}

/// ED-11: a real image wider than the text
/// column is shown at the column's width with its ratio kept, and the image
/// resolver decides what a source points at (found, missing, remote).
fn wide_image(ed: &LiveEditor, r: &mut Report) {
    use crate::editor::images::Located;
    use gtk::{gdk, glib};
    let path =
        std::env::temp_dir().join(format!("burrow-fidelity-wide-{}.png", std::process::id()));
    let (w, h) = (2000, 300);
    let pixels = glib::Bytes::from_owned(vec![0x80u8; (w * h * 4) as usize]);
    let texture =
        gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8a8, &pixels, (w * 4) as usize);
    if texture.save_to_png(&path).is_err() {
        r.check("a wide test image can be written", false, || {
            format!("{} isn't writable", path.display())
        });
        return;
    }
    let file = path.clone();
    ed.set_image_resolver(Box::new(move |source| {
        use burrow_core::markdown::ImageSource;
        Some(match source {
            ImageSource::Remote(_) => Located::Remote,
            ImageSource::Path(p) | ImageSource::Embed(p) if p.starts_with("gone") => {
                Located::Missing
            }
            _ => Located::File(file.clone()),
        })
    }));
    ed.load("# T\n\n![w](wide.png)\n\ntext\n\n![h|3000](wide.png)\n\n![[gone.png]]\n\n![r](https://e.com/x.png)\n");
    pump(800);
    settle();
    let column = ed.view().width() - 2 * ed.view().column_margin();
    let states = ed.image_states();
    let allocated = ed.image_allocations();
    let capped = (column, (column as i64 * h as i64 / w as i64) as i32);
    let ok = states.len() == 4
        && states[0] == (capped, true)
        && states[1] == (capped, true)
        && states[2] == ((240, 60), false)
        && states[3] == ((240, 60), false)
        && allocated.len() == 4
        && allocated[0] == capped
        && allocated[1] == capped;
    r.check(
        "a real image wider than the column is capped at the column, missing and remote ones are placeholders",
        ok && column < w,
        || format!("column {column}, states {states:?}, allocated {allocated:?}"),
    );
    // Narrow column: the cap follows it.
    ed.view()
        .set_line_width(crate::editor::view::LineWidth::Narrow);
    pump(400);
    settle();
    let column = ed.view().width() - 2 * ed.view().column_margin();
    let states = ed.image_states();
    r.check(
        "the cap follows the column when the line width changes",
        states.first().is_some_and(|s| s.0.0 == column && s.1),
        || format!("column {column}, states {states:?}"),
    );
    ed.view()
        .set_line_width(crate::editor::view::LineWidth::Medium);
    ed.set_image_resolver(Box::new(|_| None));
    let _ = std::fs::remove_file(&path);
    // Let the column go back before the next check loads its note.
    pump(600);
    settle();
}

/// ED-11: an image that failed to decode is decoded again once the vault's
/// files change (the window calls `links_changed` on a catalog change), so
/// a fixed file shows without reopening the note.
fn image_follows_file(ed: &LiveEditor, r: &mut Report) {
    use crate::editor::images::{self, Located};
    use gtk::{gdk, glib};
    let dir = std::env::temp_dir().join(format!("burrow-fidelity-refresh-{}", std::process::id()));
    let path = dir.join("a.png");
    if std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&path, b"not a png"))
        .is_err()
    {
        r.check("a test image can be written", false, || {
            format!("{} isn't writable", path.display())
        });
        return;
    }
    let file = path.clone();
    ed.set_image_resolver(Box::new(move |_| Some(Located::File(file.clone()))));
    // The hint tells a decode in progress (hinted size) from a failed one
    // (the placeholder).
    ed.load("# T\n\n![[a.png|100x50]]\n\ntext\n");
    let failed = wait_for(3000, || ed.image_states() == [(images::PLACEHOLDER, false)]);
    let (w, h) = (40, 30);
    let pixels = glib::Bytes::from_owned(vec![0x80u8; (w * h * 4) as usize]);
    let texture =
        gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8a8, &pixels, (w * 4) as usize);
    let written = texture.save_to_png(&path).is_ok();
    // A catalog change (another file arrived in the vault) reaches the
    // editor as this call; the harness has no vault to watch.
    ed.links_changed();
    let decoded = wait_for(3000, || ed.image_states().first().is_some_and(|s| s.1));
    settle();
    let fits = ed.image_fits();
    r.check(
        "an image that failed to decode shows once its file is fixed and the vault changes",
        failed && written && decoded && fits == [true],
        || {
            format!(
                "failed first {failed}, fixed file written {written}, states {:?}, fits {fits:?}",
                ed.image_states()
            )
        },
    );
    ed.set_image_resolver(Box::new(|_| None));
    let _ = std::fs::remove_dir_all(&dir);
    pump(200);
}

/// ED-16: wikilink autocomplete, driven by key events on a stub vault: `[[`
/// closes the link and opens the popover, the arrow keys and Enter choose,
/// `|` and `#` move on to the alias and the headings, "Create note" makes a
/// note, `]]` steps over the closer, Backspace removes the pair, Esc leaves
/// the text, code gets no pairs, and each choice is one undo step.
fn completion(ed: &LiveEditor, original: &str, r: &mut Report) {
    use crate::editor::complete::{Notes, Source, Suggestion};
    use gtk::gdk::{Key, ModifierType as Mods};
    use std::cell::RefCell;
    use std::rc::Rc;

    let note = |label: &str, detail: &str, insert: &str, alias: Option<&str>| Suggestion {
        label: label.into(),
        positions: vec![0, 1, 2],
        detail: detail.into(),
        insert: insert.into(),
        alias: alias.map(String::from),
    };
    let made: Rc<RefCell<Vec<String>>> = Rc::default();
    let made2 = made.clone();
    ed.set_completion(Source {
        notes: Box::new(move |q| {
            let mut items = vec![
                note("Network notes", "Homelab", "Network notes", None),
                note("Network printer", "Work", "Network printer", None),
            ];
            if q.to_lowercase().starts_with("nic") {
                items = vec![note("Nick", "Aliased · Notes", "Aliased", Some("Nick"))];
            }
            Some(Notes {
                items,
                create: (!q.trim().is_empty()).then(|| q.trim().to_string()),
            })
        }),
        resolves: Box::new(|t| t == "Network notes"),
        headings: Box::new(|t| {
            (t == "Network notes").then(|| vec!["Setup".to_string(), "Wifi".to_string()])
        }),
        create: Box::new(move |t| {
            made2.borrow_mut().push(t.to_string());
            Some(t.to_string())
        }),
    });
    let b = ed.buffer().clone();
    let press = |k: Key| ed.complete_key(k, Mods::empty());
    let fresh = |text: &str| {
        ed.load(text);
        let end = ed.view().iter_at(Pos::new(0, i32::MAX));
        b.place_cursor(&end);
        ed.reparse_now();
        pump(20);
    };
    let rows = || ed.completion_rows();
    let text = || ed.text();

    // `[[` pairs, opens, and lists the notes then "Create note".
    fresh("See ");
    ed.type_text("[[Net");
    let shown = rows();
    r.check(
        "completion: [[ closes the link and opens the list",
        text() == "See [[Net]]"
            && shown.as_ref().is_some_and(|(v, at)| {
                *at == 0
                    && v.len() == 3
                    && v[0].starts_with("Network notes")
                    && v[2] == "Create note “Net”"
            }),
        || format!("text {:?}, rows {shown:?}", text()),
    );
    // The popover is on screen next to the cursor, and keeps the focus off.
    let pop = ed.completion_popover();
    r.check(
        "completion: the popover is up and never takes focus",
        pop.is_visible() && !pop.is_focusable(),
        || "the popover isn't visible".into(),
    );

    // Down, Down, Up: the selection moves and wraps.
    press(Key::Down);
    press(Key::Down);
    let at = rows().map(|(_, a)| a);
    press(Key::Down);
    let wrapped = rows().map(|(_, a)| a);
    r.check(
        "completion: arrow keys move the selection and wrap",
        at == Some(2) && wrapped == Some(0),
        || format!("at {at:?}, after wrap {wrapped:?}"),
    );
    press(Key::Down);
    ed.flush_completion();
    // Enter inserts the second result, the cursor lands after `]]`, one undo.
    let took = press(Key::Return);
    let cursor = b.iter_at_mark(&b.get_insert()).line_index();
    r.check(
        "completion: Enter inserts the target and moves past ]]",
        took && text() == "See [[Network printer]]" && cursor == 23 && rows().is_none(),
        || format!("text {:?}, cursor {cursor}", text()),
    );
    b.undo();
    r.check(
        "completion: a choice is one undo step",
        text() == "See [[Net]]",
        || format!("after one undo: {:?}", text()),
    );

    // Tab fills the target in and stays in the link with the list open
    // (ED-16); `#` then lists the headings, and Enter
    // finishes. Each Tab is one undo step.
    let cursor = || b.iter_at_mark(&b.get_insert()).line_index();
    fresh("See ");
    ed.type_text("[[Net");
    let took = press(Key::Tab);
    ed.flush_completion();
    let tabbed = (text(), cursor(), rows().is_some());
    b.undo();
    let undone = text();
    b.redo();
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 19)));
    ed.flush_completion();
    ed.type_text("#");
    let heads = rows();
    r.check(
        "completion: Tab fills the target in, stays in the link, and # follows",
        took && tabbed == ("See [[Network notes]]".to_string(), 19, true)
            && undone == "See [[Net]]"
            && text() == "See [[Network notes#]]"
            && heads
                .as_ref()
                .is_some_and(|(v, _)| v == &["Setup".to_string(), "Wifi".to_string()]),
        || {
            format!(
                "tab {tabbed:?}, undone {undone:?}, then {:?} {heads:?}",
                text()
            )
        },
    );
    press(Key::Tab);
    ed.flush_completion();
    let heading_tab = (text(), cursor());
    press(Key::Return);
    r.check(
        "completion: Tab fills a heading, then Enter steps past ]]",
        heading_tab == ("See [[Network notes#Setup]]".to_string(), 25)
            && text() == "See [[Network notes#Setup]]"
            && cursor() == 27
            && rows().is_none(),
        || format!("tab {heading_tab:?}, enter {:?} at {}", text(), cursor()),
    );
    fresh("");
    ed.type_text("[[nic");
    press(Key::Tab);
    ed.flush_completion();
    let alias_tab = (text(), cursor());
    fresh("");
    ed.type_text("[[Brand new");
    press(Key::Up);
    let create_tab = press(Key::Tab);
    ed.flush_completion();
    r.check(
        "completion: Tab on an alias fills Target|alias; on Create it leaves the text",
        alias_tab == ("[[Aliased|Nick]]".to_string(), 14)
            && create_tab
            && text() == "[[Brand new]]"
            && made.borrow().is_empty(),
        || format!("alias {alias_tab:?}, create {:?}", text()),
    );

    // Esc leaves the text as it is.
    fresh("See ");
    ed.type_text("[[Net");
    let esc = press(Key::Escape);
    r.check(
        "completion: Esc closes and leaves the text",
        esc && text() == "See [[Net]]" && rows().is_none(),
        || format!("esc {:?}", text()),
    );
    ed.type_text("x");
    r.check(
        "completion: typing after Esc doesn't reopen it",
        rows().is_none(),
        || "the list came back".into(),
    );

    // An alias result writes `[[Target|alias]]`.
    fresh("");
    ed.type_text("[[nic");
    press(Key::Return);
    r.check(
        "completion: an alias result writes [[Target|alias]]",
        text() == "[[Aliased|Nick]]",
        || format!("text {:?}", text()),
    );

    // `|` completes the selected target and moves on to the alias.
    fresh("");
    ed.type_text("[[Net|");
    let piped = text();
    let closed = rows().is_none();
    ed.type_text("my");
    r.check(
        "completion: | completes the target and moves to the alias",
        piped == "[[Network notes|]]" && closed && text() == "[[Network notes|my]]",
        || format!("text {piped:?}, closed {closed}"),
    );

    // `#` after a target lists its headings; choosing one writes it.
    fresh("");
    ed.type_text("[[Net#");
    let headings = rows();
    r.check(
        "completion: # lists the note's headings",
        text() == "[[Network notes#]]"
            && headings
                .as_ref()
                .is_some_and(|(v, _)| v == &["Setup".to_string(), "Wifi".to_string()]),
        || format!("text {:?}, rows {headings:?}", text()),
    );
    ed.type_text("wi");
    press(Key::Return);
    r.check(
        "completion: a heading is written as [[Target#Heading]]",
        text() == "[[Network notes#Wifi]]",
        || format!("text {:?}", text()),
    );

    // Create note: makes it, then writes the link.
    fresh("");
    ed.type_text("[[Brand new");
    press(Key::Up);
    let at_create = rows().map(|(_, a)| a);
    press(Key::Return);
    r.check(
        "completion: Create note makes the note and links it",
        at_create == Some(2)
            && text() == "[[Brand new]]"
            && *made.borrow() == ["Brand new".to_string()],
        || {
            format!(
                "text {:?}, made {:?}, at {at_create:?}",
                text(),
                made.borrow()
            )
        },
    );

    // `]]` over the closer, Backspace after `[[`, no pairs in code.
    fresh("");
    ed.type_text("[[abc]]");
    r.check(
        "completion: typing ]] steps over the closer",
        text() == "[[abc]]" && rows().is_none(),
        || format!("text {:?}", text()),
    );
    fresh("x ");
    ed.type_text("[[");
    press(Key::BackSpace);
    r.check(
        "completion: Backspace after [[ removes both pairs",
        text() == "x " && rows().is_none(),
        || format!("text {:?}", text()),
    );
    fresh("`a b`");
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 3)));
    ed.type_text("[[");
    let in_code = text();
    fresh("```\ncode\n```\n");
    b.place_cursor(&ed.view().iter_at(Pos::new(1, 2)));
    ed.type_text("[[");
    r.check(
        "completion: no pairs or list in inline code or a code block",
        in_code == "`a [[b`" && text() == "```\nco[[de\n```\n" && rows().is_none(),
        || format!("inline {in_code:?}, block {:?}", text()),
    );

    // `]` steps over only the `]]` this session added (ED-16).
    fresh("see [[a]] ");
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 6)));
    ed.type_text("]");
    let old = text();
    fresh("x ");
    ed.type_text("[[Net");
    press(Key::Escape);
    ed.type_text("]]");
    r.check(
        "completion: ] doesn't step over a closer that isn't this session's",
        old == "see [[]a]] " && text() == "x [[Net]]]]",
        || format!("existing {old:?}, after Esc {:?}", text()),
    );

    // Undo of the auto-inserted pair.
    fresh("a ");
    ed.type_text("[[");
    let paired = text();
    b.undo();
    let one = text();
    r.check(
        "completion: one undo takes the typed [[ and the auto-inserted ]] back",
        paired == "a [[]]" && one == "a ",
        || format!("paired {paired:?}, after one undo {one:?}"),
    );

    // An input method's composition owns Enter, Esc, the arrows and
    // Backspace until it commits (ED-16).
    fresh("");
    ed.type_text("[[Net");
    ed.test_preedit("かな");
    let keys = [
        Key::Return,
        Key::Tab,
        Key::Escape,
        Key::Down,
        Key::BackSpace,
    ]
    .map(|k| ed.complete_key(k, Mods::empty()));
    let still = rows().is_some() && text() == "[[Net]]";
    ed.test_preedit("");
    let after = press(Key::Down);
    r.check(
        "completion: keys pass through while an input method is composing",
        keys == [false; 5] && still && after,
        || format!("taken {keys:?}, still open {still}, after {after}"),
    );
    fresh("x ");
    ed.type_text("[[");
    ed.test_preedit("あ");
    let bs = ed.complete_key(Key::BackSpace, Mods::empty());
    ed.test_preedit("");
    r.check(
        "completion: Backspace after [[ leaves the pair alone during a preedit",
        !bs && text() == "x [[]]",
        || format!("taken {bs}, text {:?}", text()),
    );

    // `[[#`: the note's own headings.
    ed.load("# Intro\n\n## Setup\n\nSee ");
    b.place_cursor(&b.end_iter());
    ed.reparse_now();
    ed.type_text("[[#");
    let own = rows();
    r.check(
        "completion: [[# lists this note's own headings",
        text().ends_with("See [[#]]")
            && own
                .as_ref()
                .is_some_and(|(v, _)| v == &["Intro".to_string(), "Setup".to_string()]),
        || format!("text {:?}, rows {own:?}", text()),
    );

    // The list closes when the editor loses focus.
    fresh("See ");
    ed.type_text("[[Net");
    let was = rows().is_some();
    if let Some(win) = ed
        .view()
        .root()
        .and_then(|r| r.downcast::<gtk::Window>().ok())
    {
        gtk::prelude::GtkWindowExt::set_focus(&win, None::<&gtk::Widget>);
    }
    pump(30);
    r.check(
        "completion: the list closes when the editor loses focus",
        was && rows().is_none(),
        || format!("was open {was}, open now {}", rows().is_some()),
    );
    ed.view().grab_focus();

    // Editing a link that is there already opens the list
    // (ED-16); moving the cursor into it doesn't. A choice replaces the
    // whole target and keeps the heading and alias.
    let at = |col: i32| {
        b.place_cursor(&ed.view().iter_at(Pos::new(0, col)));
        ed.flush_completion();
    };
    fresh("See [[Network printer#Setup|the printer]] now");
    at(9);
    let moved = rows().is_none();
    ed.type_text("w");
    let opened = rows();
    press(Key::Return);
    r.check(
        "completion: an edit in a link's target opens the list; Enter replaces the target",
        moved
            && opened
                .as_ref()
                .is_some_and(|(v, _)| v[0].starts_with("Network notes"))
            && text() == "See [[Network notes#Setup|the printer]] now"
            && cursor() == 39
            && rows().is_none(),
        || {
            format!(
                "moved {moved}, rows {opened:?}, text {:?} at {}",
                text(),
                cursor()
            )
        },
    );
    fresh("[[Network notes#Wif]] x");
    at(19);
    press(Key::BackSpace);
    let heads = rows();
    let mut del_from = ed.view().iter_at(Pos::new(0, 18));
    let mut del_to = ed.view().iter_at(Pos::new(0, 19));
    // Backspace as the view does it, after the key controller passed it on.
    b.begin_user_action();
    b.delete(&mut del_from, &mut del_to);
    b.end_user_action();
    ed.flush_completion();
    let heads_after = rows();
    press(Key::Return);
    r.check(
        "completion: a deletion in a link's heading lists the headings; a choice replaces it",
        heads.is_none()
            && heads_after
                .as_ref()
                .is_some_and(|(v, _)| v.contains(&"Wifi".to_string()))
            && text() == "[[Network notes#Wifi]] x",
        || format!("rows {heads_after:?}, text {:?}", text()),
    );
    fresh("[[Network notes|the]] ![[Net]] `[[Net]]`");
    at(19);
    ed.type_text("m");
    let in_alias = rows().is_none();
    at(26);
    ed.type_text("w");
    let in_embed = rows().is_some();
    press(Key::Escape);
    ed.type_text("o");
    let after_esc = rows().is_none();
    at(37);
    ed.type_text("w");
    let in_code = rows().is_none();
    r.check(
        "completion: an edit in an alias or in code opens nothing; an embed is a link; Esc holds",
        in_alias && in_embed && after_esc && in_code,
        || format!("alias {in_alias}, embed {in_embed}, after Esc {after_esc}, code {in_code}"),
    );

    // A session belongs to the link it started in: a click into another
    // link closes the list, even when the key beats the idle update, and
    // Enter is then an ordinary key.
    fresh("[[Network notez]] and [[Network printer]]");
    at(15);
    press(Key::BackSpace);
    let mut del_from = ed.view().iter_at(Pos::new(0, 14));
    let mut del_to = ed.view().iter_at(Pos::new(0, 15));
    b.begin_user_action();
    b.delete(&mut del_from, &mut del_to);
    b.end_user_action();
    ed.flush_completion();
    let opened = rows().is_some();
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 30)));
    ed.flush_completion();
    let closed = rows().is_none();
    let taken = press(Key::Return);
    let kept = text();
    r.check(
        "completion: a click into another link closes the list; Enter rewrites nothing",
        opened && closed && !taken && kept == "[[Network note]] and [[Network printer]]",
        || format!("opened {opened}, closed {closed}, taken {taken}, text {kept:?}"),
    );
    fresh("[[Network notez]] and [[Network printer]]");
    at(15);
    ed.type_text("s");
    let opened = rows().is_some();
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 30)));
    let taken = press(Key::Return);
    let closed = rows().is_none();
    let kept = text();
    r.check(
        "completion: Enter before the update after a click rewrites nothing",
        opened && closed && !taken && kept == "[[Network notezs]] and [[Network printer]]",
        || format!("opened {opened}, closed {closed}, taken {taken}, text {kept:?}"),
    );

    // Esc holds for the link itself, wherever its line goes, and only for it.
    fresh("[[Network notes]]\n[[Network printer]]");
    at(4);
    ed.type_text("x");
    let opened = rows().is_some();
    press(Key::Escape);
    let start = ed.view().iter_at(Pos::new(0, 0));
    b.insert(&mut start.clone(), "\n");
    ed.flush_completion();
    b.place_cursor(&ed.view().iter_at(Pos::new(1, 5)));
    ed.type_text("y");
    let held = rows().is_none();
    b.place_cursor(&ed.view().iter_at(Pos::new(2, 4)));
    ed.type_text("z");
    let other = rows().is_some();
    r.check(
        "completion: Esc holds in its link when the line moves, and not in the next link",
        opened && held && other,
        || format!("opened {opened}, held {held}, other {other}"),
    );

    // A Tab that would write the same text adds no undo step.
    fresh("See ");
    ed.type_text("[[Net");
    press(Key::Tab);
    ed.flush_completion();
    press(Key::Tab);
    ed.flush_completion();
    let twice = text();
    b.undo();
    r.check(
        "completion: a second Tab is no undo step",
        twice == "See [[Network notes]]" && text() == "See [[Net]]",
        || format!("twice {twice:?}, undone {:?}", text()),
    );

    // While indexing: a spinner row, and Enter and Tab pass through.
    ed.set_completion(Source {
        notes: Box::new(|_| None),
        resolves: Box::new(|_| false),
        headings: Box::new(|_| None),
        create: Box::new(|_| None),
    });
    fresh("");
    ed.type_text("[[Net");
    let waiting = rows();
    let took = press(Key::Return);
    r.check(
        "completion: while indexing Enter closes the list and isn't taken",
        waiting.as_ref().is_some_and(|(v, _)| v.len() == 1) && !took && rows().is_none(),
        || format!("rows {waiting:?}, taken {took}"),
    );

    // The list closes when the cursor leaves the brackets.
    fresh("See ");
    ed.type_text("[[Net");
    b.place_cursor(&ed.view().iter_at(Pos::new(0, 1)));
    ed.flush_completion();
    r.check(
        "completion: the list closes when the cursor leaves the link",
        rows().is_none(),
        || "still open".into(),
    );
    ed.load(original);
}

/// ED-07, ED-10, LINK-01, LINK-05: unresolved wikilinks carry their style,
/// and a change of resolution restyles exactly like a full restyle. A click
/// on a link follows it unless it is active; Ctrl+click and middle-click
/// open a new window; Alt+Enter follows the link under the cursor; and a
/// `#Heading` is found.
fn links(ed: &LiveEditor, original: &str, r: &mut Report) {
    use crate::editor::links::{Follow, LinkState};
    use burrow_core::markdown::{LinkKind, LinkRef};
    use gtk::gdk::ModifierType as Mods;
    use std::cell::RefCell;
    use std::rc::Rc;

    let wikis: Vec<LinkRef> = ed.with_model(|m| {
        m.links
            .iter()
            .filter(|l| l.kind == LinkKind::Wiki)
            .cloned()
            .collect()
    });
    if wikis.is_empty() {
        r.skip("links", "no wikilinks in this note");
        return;
    }
    let state = |odd: bool| {
        move |l: &LinkRef| {
            if (l.target.len() % 2 == 1) == odd {
                LinkState::Unresolved
            } else {
                LinkState::Resolved
            }
        }
    };
    let expected = |odd: bool| {
        let mut v: Vec<String> = ed.with_model(|m| {
            m.links
                .iter()
                .filter(|l| l.kind == LinkKind::Wiki && (l.target.len() % 2 == 1) == odd)
                // Links in table cells show as raw text, unstyled (ED-12).
                .filter(|l| {
                    !m.elements.iter().any(|e| {
                        e.kind == ElementKind::Table
                            && e.range.start.line <= l.range.start.line
                            && l.range.start.line <= e.range.end.line
                    })
                })
                .map(|l| l.target.clone())
                .collect()
        });
        v.sort();
        v
    };
    let styled = || {
        let mut v = ed.unresolved_targets();
        v.sort();
        v
    };

    ed.set_link_resolver(Box::new(state(true)));
    ed.load(original);
    settle();
    ed.drain_restyle();
    let bad = ed.style_mismatches_all();
    r.check(
        "unresolved wikilinks carry the style, resolved ones don't",
        bad == 0 && styled() == expected(true),
        || {
            format!(
                "{bad} mismatches; styled {} of {}",
                styled().len(),
                expected(true).len()
            )
        },
    );
    // LINK-05: the index changed, and the other half of the links is now
    // unresolved.
    ed.set_link_resolver(Box::new(state(false)));
    ed.drain_restyle();
    let bad = ed.style_mismatches_all();
    let differs = differs_from_full(ed);
    r.check(
        "a change of resolution restyles like a full restyle",
        bad == 0 && differs.is_none() && styled() == expected(false),
        || format!("{bad} mismatches; first difference from full {differs:?}"),
    );
    // Typing into a wikilink's target changes what it points at.
    let first = wikis[0].range;
    let b = ed.buffer().clone();
    let mut it = ed
        .view()
        .iter_at(Pos::new(first.start.line, first.start.col + 2));
    b.begin_user_action();
    b.insert(&mut it, "x");
    b.end_user_action();
    ed.reparse_now();
    let differs = differs_from_full(ed);
    r.check(
        "typing in a wikilink restyles like a full restyle",
        differs.is_none() && ed.style_mismatches_all() == 0,
        || format!("first difference from full {differs:?}"),
    );
    ed.load(original);
    ed.set_link_resolver(Box::new(state(true)));
    settle();

    // Clicks. The first wikilink, scrolled into view with the cursor away.
    let follows: Rc<RefCell<Vec<Follow>>> = Rc::default();
    let sink = follows.clone();
    ed.connect_follow(move |f| sink.borrow_mut().push(f));
    let w = wikis[0].clone();
    ed.view().scroll_to_pos(w.range.start, 0.3);
    settle();
    let away = Pos::new(
        if w.range.start.line > 4 {
            0
        } else {
            w.range.start.line + 12
        },
        0,
    );
    ed.place_cursor(away);
    settle();
    let centres = ed.link_centres();
    let all_hit = centres
        .iter()
        .all(|(l, (x, y))| ed.link_at(*x, *y).as_ref().map(|h| h.range) == Some(l.range));
    r.check(
        "every visible link is hit at its own centre",
        !centres.is_empty() && all_hit,
        || format!("{} links on screen", centres.len()),
    );
    let at = centres
        .iter()
        .find(|(l, _)| l.range == w.range)
        .map(|(_, p)| *p);
    let Some((x, y)) = at else {
        r.check("the first wikilink is on screen", false, || {
            "link_centres lacks it".into()
        });
        return;
    };
    let none = Mods::empty();
    let click = |button: u32, mods: Mods| {
        follows.borrow_mut().clear();
        let claimed = ed.press_at(button, mods, x, y);
        ed.release(button);
        let got = follows.borrow().clone();
        (claimed, got)
    };
    let (claimed, got) = click(1, none);
    r.check(
        "a click on a link that isn't active follows it",
        !claimed
            && got
                == [Follow {
                    link: w.clone(),
                    new_window: false,
                }],
        || format!("claimed {claimed}, followed {got:?}"),
    );
    let (claimed, got) = click(1, Mods::CONTROL_MASK);
    r.check(
        "Ctrl+click opens a new window",
        claimed && got.len() == 1 && got[0].new_window,
        || format!("claimed {claimed}, followed {got:?}"),
    );
    let (claimed, got) = click(2, none);
    r.check(
        "a middle click opens a new window",
        claimed && got.len() == 1 && got[0].new_window,
        || format!("claimed {claimed}, followed {got:?}"),
    );
    let (_, got) = click(3, none);
    r.check("a right click follows nothing", got.is_empty(), || {
        format!("{got:?}")
    });
    follows.borrow_mut().clear();
    ed.press_at(1, none, 2.0, y);
    ed.release(1);
    r.check(
        "a click beside the link follows nothing",
        follows.borrow().is_empty(),
        || format!("{:?}", follows.borrow()),
    );
    // ED-10: a click on an active link just places the cursor.
    ed.place_cursor(Pos::new(w.range.start.line, w.range.start.col + 3));
    settle();
    let at = ed
        .link_centres()
        .into_iter()
        .find(|(l, _)| l.range == w.range)
        .map(|(_, p)| p)
        .unwrap_or((x, y));
    follows.borrow_mut().clear();
    ed.press_at(1, none, at.0, at.1);
    ed.release(1);
    let active_plain = follows.borrow().len();
    r.check(
        "a click on an active link follows nothing",
        active_plain == 0,
        || format!("{active_plain} follows"),
    );
    // WIN-01: Ctrl+click and middle-click follow an active link too.
    let mut modified = Vec::new();
    for (button, mods) in [(1, Mods::CONTROL_MASK), (2, none)] {
        follows.borrow_mut().clear();
        ed.press_at(button, mods, at.0, at.1);
        ed.release(button);
        modified.push(follows.borrow().iter().filter(|f| f.new_window).count());
    }
    r.check(
        "Ctrl+click and middle-click open an active link in a new window",
        modified == [1, 1],
        || format!("new-window follows {modified:?}"),
    );
    // ED-06: in Show Markdown Syntax mode a plain click places the cursor.
    ed.place_cursor(away);
    ed.set_raw(true);
    settle();
    let at = ed
        .link_centres()
        .into_iter()
        .find(|(l, _)| l.range == w.range)
        .map(|(_, p)| p)
        .unwrap_or((x, y));
    follows.borrow_mut().clear();
    ed.press_at(1, none, at.0, at.1);
    ed.release(1);
    let plain = follows.borrow().len();
    follows.borrow_mut().clear();
    ed.press_at(1, Mods::CONTROL_MASK, at.0, at.1);
    ed.release(1);
    let ctrl = follows.borrow().len();
    ed.set_raw(false);
    settle();
    r.check(
        "in Show Markdown Syntax mode a plain click places the cursor and Ctrl+click follows",
        plain == 0 && ctrl == 1,
        || format!("plain {plain}, ctrl {ctrl}"),
    );
    // ED-10: Alt+Enter and Ctrl+Alt+Enter.
    ed.place_cursor(Pos::new(w.range.start.line, w.range.start.col + 3));
    follows.borrow_mut().clear();
    let plain = ed.follow_at_cursor(false);
    let new = ed.follow_at_cursor(true);
    let got = follows.borrow().clone();
    ed.place_cursor(away);
    let outside = ed.follow_at_cursor(false);
    r.check(
        "Alt+Enter follows the link under the cursor, Ctrl+Alt+Enter in a new window",
        plain
            && new
            && !outside
            && got.len() == 2
            && got[0].link == w
            && !got[0].new_window
            && got[1].new_window,
        || format!("{plain} {new} outside {outside}: {got:?}"),
    );

    // LINK-01: a `#Heading` is found (the first of any with the same text),
    // and the cursor goes to it.
    let headings = ed.with_model(|m| burrow_core::index::headings(&ed.text(), m));
    match headings.get(headings.len() / 2) {
        Some(h) => {
            let texts: Vec<String> = headings.iter().map(|h| h.text.clone()).collect();
            let want = burrow_core::links::find_heading(&texts, &h.text.to_uppercase())
                .map(|i| headings[i].line);
            ed.place_cursor(away);
            let found = ed.go_to_heading(&h.text.to_uppercase());
            let at = ed.cursor_pos();
            let missing = ed.go_to_heading("no such heading in this note");
            r.check(
                "a #Heading link puts the cursor on the heading, ignoring case",
                found && Some(at.line) == want && !missing,
                || format!("found {found}, cursor {at:?}, first heading with that text {want:?}"),
            );
        }
        None => r.skip("heading links", "no headings in this note"),
    }
    ed.connect_follow(|_| {});
    ed.set_link_resolver(Box::new(|_| LinkState::Resolved));
}

/// ED-10, NAV-06: tags in the text are hit-tested on their pills (G1/G2:
/// `pill_segments`, the pill's padding included), and a click routes as a
/// link's does: an inactive tag opens the filter, an active one (or any in
/// Show Markdown Syntax mode) just takes the cursor, and Ctrl+click and a
/// middle click open the filter too (a tag has no new window). Alt+Enter
/// and Ctrl+Alt+Enter open it from the cursor. A tag in a table cell has
/// no pill and takes no click, as a link there.
fn tag_clicks(ed: &LiveEditor, original: &str, r: &mut Report) {
    use burrow_core::markdown::TagRef;
    use gtk::gdk::ModifierType as Mods;
    use std::cell::RefCell;

    let tags: Vec<TagRef> = ed.with_model(|m| m.tags.clone());
    let Some(t) = tags.first().cloned() else {
        r.skip("tag clicks", "no tags in this note");
        return;
    };
    let shown: Rc<RefCell<Vec<String>>> = Rc::default();
    let sink = shown.clone();
    ed.connect_tag(move |name| sink.borrow_mut().push(name));
    // A link's handler too: a tag must never follow as a link.
    let followed = Rc::new(Cell::new(0));
    let f = followed.clone();
    ed.connect_follow(move |_| f.set(f.get() + 1));
    ed.view().scroll_to_pos(t.range.start, 0.3);
    settle();
    let away = Pos::new(
        if t.range.start.line > 4 {
            0
        } else {
            t.range.start.line + 12
        },
        0,
    );
    ed.place_cursor(away);
    settle();
    let pieces = ed.tag_pieces();
    let all_hit = pieces
        .iter()
        .all(|(tag, (a, b, y))| ed.tag_at((a + b) / 2.0, *y).map(|h| h.range) == Some(tag.range));
    r.check(
        "every visible tag is hit at its own centre",
        !pieces.is_empty() && all_hit,
        || format!("{} tags on screen", pieces.len()),
    );
    let Some((left, right, y)) = pieces
        .iter()
        .find(|(tag, _)| tag.range == t.range)
        .map(|(_, p)| *p)
    else {
        r.check("the first tag is on screen", false, || {
            "tag_pieces lacks it".into()
        });
        return;
    };
    let hit = |x: f64, y: f64| ed.tag_at(x, y).map(|h| h.range) == Some(t.range);
    r.check(
        "a tag's pill padding counts as the tag, and beyond it doesn't",
        hit(left - 4.0, y) && hit(right + 4.0, y) && !hit(right + 14.0, y),
        || {
            format!(
                "at -4 {}, +4 {}, +14 {}",
                hit(left - 4.0, y),
                hit(right + 4.0, y),
                hit(right + 14.0, y)
            )
        },
    );
    let (x, none) = ((left + right) / 2.0, Mods::empty());
    let click = |button: u32, mods: Mods, x: f64, y: f64| {
        shown.borrow_mut().clear();
        let claimed = ed.press_at(button, mods, x, y);
        ed.release(button);
        let got = shown.borrow().clone();
        (claimed, got)
    };
    let name = vec![t.name.clone()];
    let (claimed, got) = click(1, none, x, y);
    r.check(
        "a click on a tag that isn't active opens its filter",
        !claimed && got == name,
        || format!("claimed {claimed}, shown {got:?}"),
    );
    let (claimed, got) = click(1, none, left - 4.0, y);
    r.check(
        "a click on a tag's pill padding opens its filter",
        !claimed && got == name,
        || format!("claimed {claimed}, shown {got:?}"),
    );
    let (c1, ctrl) = click(1, Mods::CONTROL_MASK, x, y);
    let (c2, middle) = click(2, none, x, y);
    r.check(
        "Ctrl+click and a middle click on a tag open its filter (claimed)",
        c1 && c2 && ctrl == name && middle == name,
        || format!("ctrl {c1} {ctrl:?}, middle {c2} {middle:?}"),
    );
    let (_, got) = click(3, none, x, y);
    r.check(
        "a right click on a tag opens nothing",
        got.is_empty(),
        || format!("{got:?}"),
    );
    // ED-10: a click on an active tag just places the cursor.
    ed.place_cursor(Pos::new(t.range.start.line, t.range.start.col + 2));
    settle();
    let at = ed
        .tag_pieces()
        .into_iter()
        .find(|(tag, _)| tag.range == t.range)
        .map_or((x, y), |(_, (a, b, y))| ((a + b) / 2.0, y));
    let (_, plain) = click(1, none, at.0, at.1);
    let (_, ctrl) = click(1, Mods::CONTROL_MASK, at.0, at.1);
    r.check(
        "a click on an active tag places the cursor; Ctrl+click still opens the filter",
        plain.is_empty() && ctrl == name,
        || format!("plain {plain:?}, ctrl {ctrl:?}"),
    );
    // ED-06: in Show Markdown Syntax mode a plain click places the cursor.
    ed.place_cursor(away);
    ed.set_raw(true);
    settle();
    let at = ed
        .tag_pieces()
        .into_iter()
        .find(|(tag, _)| tag.range == t.range)
        .map_or((x, y), |(_, (a, b, y))| ((a + b) / 2.0, y));
    let (_, plain) = click(1, none, at.0, at.1);
    ed.set_raw(false);
    settle();
    r.check(
        "in Show Markdown Syntax mode a plain click on a tag places the cursor",
        plain.is_empty(),
        || format!("{plain:?}"),
    );
    // ED-10: Alt+Enter and Ctrl+Alt+Enter, at either end of the tag too.
    shown.borrow_mut().clear();
    let mut keyed = Vec::new();
    for (col, new_window) in [
        (t.range.start.col + 1, false),
        (t.range.end.col, true),
        (t.range.start.col, false),
    ] {
        ed.place_cursor(Pos::new(t.range.start.line, col));
        keyed.push(ed.follow_at_cursor(new_window));
    }
    ed.place_cursor(away);
    let outside = ed.follow_at_cursor(false);
    let got = shown.borrow().clone();
    r.check(
        "Alt+Enter and Ctrl+Alt+Enter in a tag open its filter",
        keyed == [true, true, true]
            && !outside
            && got == [t.name.clone(), t.name.clone(), t.name.clone()],
        || format!("{keyed:?}, outside {outside}: {got:?}"),
    );
    r.check("no tag click followed a link", followed.get() == 0, || {
        format!("{} follows", followed.get())
    });
    // LINK-04: a tag in a table cell has no pill, so no click and no
    // Alt+Enter; the same tag outside the table has both.
    ed.load("| a | b |\n|---|---|\n| #cell | x |\n\nAfter #free here\n");
    settle();
    shown.borrow_mut().clear();
    let names: Vec<String> = ed.tag_pieces().into_iter().map(|(t, _)| t.name).collect();
    ed.place_cursor(Pos::new(2, 4));
    let in_cell = ed.follow_at_cursor(false);
    ed.place_cursor(Pos::new(4, 8));
    let free = ed.follow_at_cursor(false);
    r.check(
        "a tag in a table cell takes no click or Alt+Enter",
        names == ["free"] && !in_cell && free && *shown.borrow() == ["free"],
        || {
            format!(
                "pills {names:?}, cell {in_cell}, free {free}: {:?}",
                shown.borrow()
            )
        },
    );
    ed.load(original);
    ed.connect_tag(|_| {});
    ed.connect_follow(|_| {});
}

/// FILE-01, VLT-08: what autosave writes is `text()`, hidden syntax and
/// all, and reading the file back gives the same bytes, after typing too.
fn save_round_trip(ed: &LiveEditor, original: &str, r: &mut Report) {
    ed.load(original);
    let path = std::env::temp_dir().join(format!("burrow-fidelity-{}.md", std::process::id()));
    let saved = ed.text();
    let ok = burrow_core::fs::write_note(&path, &saved)
        .and_then(|_| std::fs::read(&path))
        .map(|bytes| bytes == original.as_bytes())
        .unwrap_or(false);
    r.check(
        "saving an untouched note writes the file byte for byte",
        ok,
        || "the file read back differs from the original".into(),
    );
    // An edit at the end, then the same trip: only that edit differs.
    let b = ed.buffer().clone();
    b.begin_user_action();
    b.insert(&mut b.end_iter(), "x");
    b.end_user_action();
    ed.reparse_now();
    let typed = ed.text();
    let ok = burrow_core::fs::write_note(&path, &typed)
        .and_then(|_| std::fs::read_to_string(&path))
        .map(|t| t == format!("{original}x"))
        .unwrap_or(false);
    let _ = std::fs::remove_file(&path);
    r.check(
        "saving after typing writes the original plus the edit",
        ok,
        || "the file read back is not the original plus the typed character".into(),
    );
    ed.load(original);
}

/// PERF-01: the bench's mismatch count sees a missing pill room or indent
/// tag, not only body, style and hiding tags.
fn pill_mismatches(ed: &LiveEditor, original: &str, r: &mut Report) {
    ed.load("a `code` b #tag c\n#tag first, `code` `more`\n");
    ed.reparse_now();
    ed.drain_restyle();
    let before = ed.style_mismatches_all();
    let broke = ed.strip_pill_tags();
    let after = ed.style_mismatches_all();
    r.check(
        "style mismatches notice missing pill room and indent tags",
        broke > 0 && before == 0 && after > 0,
        || format!("{broke} tags stripped, mismatches {before} then {after}"),
    );
    ed.load(original);
}

/// The callout icon cache keys on size as well as scale and kind.
fn icon_cache(ed: &LiveEditor, r: &mut Report) {
    let (small, large) = ed.view().callout_icon_sizes(16, 32);
    r.check(
        "callout icons are cached per size",
        small > 0 && large > small,
        || format!("a 16 px icon measures {small}, a 32 px icon {large}"),
    );
}

/// ED-04: what was revealed before the button went down stays revealed
/// through a re-parse that inserts a line above it (the held ranges move
/// past the edit).
fn keep_revealed_through_reparse(ed: &LiveEditor, r: &mut Report) {
    let Some(range) = ed.with_model(|m| {
        m.elements
            .iter()
            .find(|e| e.kind == ElementKind::Inline)
            .map(|e| e.range)
    }) else {
        return; // the caller already skipped for this note
    };
    ed.place_cursor(Pos::new(range.start.line, range.start.col + 3));
    let before = ed.active().iter().filter(|a| **a).count();
    ed.set_pointer_down(true);
    let b = ed.buffer().clone();
    let at = ed.first_body_pos();
    b.begin_user_action();
    b.insert(&mut ed.view().iter_at(Pos::new(at.line, 0)), "\n");
    b.end_user_action();
    ed.reparse_now();
    let kept = ed.active().iter().filter(|a| **a).count();
    ed.set_pointer_down(false);
    r.check(
        "a revealed element stays revealed through a re-parse that adds a line above",
        before > 0 && kept == before,
        || format!("{before} revealed before, {kept} after the re-parse"),
    );
}
