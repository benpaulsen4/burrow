//! `burrow --fidelity FILE`: the headless fidelity checks (spec TEST-02).
//! Each check prints `PASS name` or `FAIL name: why`; the process exits 1
//! if any failed. Run it under Xvfb: `tools/xvfb/run.sh --fidelity FILE`.
//!
//! One module per feature; [`CHECKS`] is the list `run` walks.

mod blocks;
mod clipboard;
mod completion;
mod find;
mod front_matter;
mod header;
mod images;
mod links;
mod markers;
mod overlays;
mod properties;
mod round_trip;
mod tables;
mod tasks;

use super::harness::Report;
use crate::editor::LiveEditor;
use crate::note_header::NoteHeader;
use burrow_core::markdown::Pos;
use relm4::gtk;
use sourceview5::prelude::*;

/// What a check is handed: the editor, the note header beside it, and the
/// file under test.
struct Ctx<'a> {
    ed: &'a LiveEditor,
    header: &'a NoteHeader,
    original: &'a str,
}

/// Whether a check reads the fixture file. `run` reloads the fixture before
/// every `Fixture` entry, and runs `Feature` entries on the reference note
/// only.
enum Kind {
    /// Reads the file under test, so starts from a fresh load of it.
    Fixture,
    /// Loads its own text, so another fixture adds nothing to it.
    Feature,
}

/// A check: its name, whether it needs the fixture, and what it runs.
type Check = (&'static str, Kind, fn(&Ctx, &mut Report));

/// Every check, in order. Statements that stay in one entry did not reload
/// in between: the later one reads state the earlier leaves behind.
const CHECKS: &[Check] = &[
    ("open", Kind::Fixture, |c, r| {
        r.check(
            "open keeps the text byte-identical",
            c.ed.text() == c.original,
            || "the buffer differs from the file".into(),
        );
        round_trip::file_line_endings(r);
    }),
    ("pointer sweep", Kind::Fixture, |c, r| {
        markers::pointer_sweep(c.ed, r)
    }),
    ("reveal sweep", Kind::Fixture, |c, r| {
        markers::reveal_sweep(c.ed, c.original, r);
        g11_guard(c.ed, "after the reveal sweep", r);
    }),
    ("reveal pills", Kind::Fixture, |c, r| {
        markers::reveal_pills_match_full(c.ed, r)
    }),
    ("type then undo", Kind::Fixture, |c, r| {
        markers::type_then_undo(c.ed, c.original, r)
    }),
    ("save round trip", Kind::Fixture, |c, r| {
        round_trip::save_round_trip(c.ed, c.original, r)
    }),
    ("pill mismatches", Kind::Fixture, |c, r| {
        round_trip::pill_mismatches(c.ed, c.original, r)
    }),
    ("icon cache", Kind::Fixture, |c, r| {
        round_trip::icon_cache(c.ed, r)
    }),
    ("copy rendered line", Kind::Fixture, |c, r| {
        clipboard::copy_rendered_line(c.ed, c.original, r)
    }),
    ("copy hidden markers", Kind::Fixture, |c, r| {
        clipboard::copy_hidden_markers(c.ed, c.original, r)
    }),
    ("copy and cut whole note", Kind::Fixture, |c, r| {
        clipboard::copy_and_cut_whole_note(c.ed, c.original, r)
    }),
    ("front matter guard", Kind::Fixture, |c, r| {
        front_matter::front_matter_guard(c.ed, c.original, r)
    }),
    ("front matter guard pending", Kind::Fixture, |c, r| {
        front_matter::front_matter_guard_pending(c.ed, c.original, r)
    }),
    ("undo front matter edit", Kind::Fixture, |c, r| {
        front_matter::undo_front_matter_edit(c.ed, c.original, r)
    }),
    // The header checks share one header: each adds a row or handler the
    // next sees, and none reloads in between.
    ("header top", Kind::Fixture, |c, r| {
        front_matter::invalid_front_matter(c.ed, r);
        header::raw_switch_keeps_the_top(c.ed, c.header, r);
        header::kind_change_keeps_the_top(c.ed, c.header, r);
        header::active_row_takes_room(c.ed, c.header, r);
    }),
    ("deferred reveal", Kind::Fixture, |c, r| {
        markers::deferred_reveal(c.ed, r)
    }),
    ("checkbox toggle", Kind::Fixture, |c, r| {
        tasks::checkbox_toggle(c.ed, r)
    }),
    ("stale task toggles", Kind::Fixture, |c, r| {
        tasks::stale_task_toggles(c.ed, r)
    }),
    ("far task overlays", Kind::Fixture, |c, r| {
        tasks::far_task_overlays(c.ed, r)
    }),
    ("images", Kind::Fixture, |c, r| images::images(c.ed, r)),
    ("placeholders", Kind::Fixture, |c, r| {
        images::placeholders(c.ed, r)
    }),
    ("wide image", Kind::Fixture, |c, r| {
        images::wide_image(c.ed, r)
    }),
    ("image follows file", Kind::Fixture, |c, r| {
        images::image_follows_file(c.ed, r)
    }),
    ("links", Kind::Fixture, |c, r| {
        links::links(c.ed, c.original, r)
    }),
    ("tag clicks", Kind::Fixture, |c, r| {
        links::tag_clicks(c.ed, c.original, r)
    }),
    ("completion", Kind::Fixture, |c, r| {
        completion::completion(c.ed, c.original, r)
    }),
    ("tables", Kind::Fixture, |c, r| {
        tables::tables(c.ed, c.original, r)
    }),
    ("table cells raw", Kind::Fixture, |c, r| {
        tables::table_cells_raw(c.ed, r)
    }),
    ("identical tables", Kind::Fixture, |c, r| {
        tables::identical_tables(c.ed, r)
    }),
    ("structural edit", Kind::Fixture, |c, r| {
        overlays::structural_edit(c.ed, c.original, r);
        g11_guard(c.ed, "after the structural edits", r);
    }),
    ("heading toggle", Kind::Fixture, |c, r| {
        blocks::heading_toggle_restyles_next_line(c.ed, r)
    }),
    ("widget after block", Kind::Fixture, |c, r| {
        blocks::widget_after_block_restyles_next_line(c.ed, r)
    }),
    ("gap edits", Kind::Fixture, |c, r| {
        blocks::gap_edits_restyle_neighbours(c.ed, c.original, r)
    }),
    ("code block boxes", Kind::Fixture, |c, r| {
        blocks::code_block_boxes(c.ed, r)
    }),
    ("code highlighting", Kind::Fixture, |c, r| {
        blocks::code_highlighting(c.ed, r)
    }),
    ("code highlighting after edits", Kind::Fixture, |c, r| {
        blocks::code_highlighting_after_edits(c.ed, r)
    }),
    ("typing on the empty last line", Kind::Fixture, |c, r| {
        overlays::typing_on_the_empty_last_line(c.ed, c.original, r)
    }),
    ("edits mid chunk", Kind::Fixture, |c, r| {
        overlays::edits_mid_chunk(c.ed, c.original, r);
        g11_guard(c.ed, "after the edit checks", r);
    }),
    ("overlays after load", Kind::Fixture, |c, r| {
        overlays::overlays_after_load(c.ed, c.original, r)
    }),
    ("scrolled into queue", Kind::Fixture, |c, r| {
        overlays::scrolled_into_queue(c.ed, r)
    }),
    ("properties block", Kind::Fixture, |c, r| {
        properties::properties_block(c.ed, c.header, r)
    }),
    ("search matches", Kind::Fixture, |c, r| {
        find::search_matches(c.ed, c.header, c.original, r)
    }),
    ("find G2 audit", Kind::Fixture, |c, r| {
        find::find_g2_audit(c.ed, r)
    }),
    ("find in note", Kind::Fixture, |c, r| {
        find::find_in_note(c.ed, c.header, c.original, r)
    }),
    ("attach", Kind::Fixture, |c, r| {
        super::attach::fidelity(c.ed, c.original, r)
    }),
    ("spell", Kind::Fixture, |c, r| {
        super::spell::run(c.ed, c.original, r)
    }),
    ("writing", Kind::Feature, |c, r| {
        super::writing::run(c.ed, r)
    }),
    ("code", Kind::Feature, |c, r| super::code::run(c.ed, r)),
    ("tables module", Kind::Feature, |c, r| {
        super::tables::run(c.ed, r)
    }),
    ("callout", Kind::Feature, |c, r| {
        super::callout::run(c.ed, r)
    }),
    ("insert menu", Kind::Feature, |c, r| {
        super::insert_menu::run(c.ed, r)
    }),
    ("popovers", Kind::Feature, |c, r| {
        super::popovers::run(c.ed, r)
    }),
    ("prefs", Kind::Fixture, |c, r| super::prefs::run(c.ed, r)),
];

/// Run every check against a freshly loaded `original`. Leaves the editor
/// holding `original` again.
pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -> Report {
    let mut r = Report::new(strict);
    let ctx = Ctx {
        ed,
        header,
        original,
    };
    if !strict {
        r.note("features run on the reference note only");
    }
    for (_, kind, check) in CHECKS {
        match kind {
            Kind::Fixture => ed.load(original),
            Kind::Feature if !strict => continue,
            Kind::Feature => {}
        }
        check(&ctx, &mut r);
    }
    ed.load(original);
    r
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
