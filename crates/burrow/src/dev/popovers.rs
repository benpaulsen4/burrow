//! The editor popovers' arrows (A1, 2026-12-01) and the table hint bar on
//! existing tables (A3, ED-14), run by `--fidelity` after the insert menu's
//! checks.
//!
//! - Each editor popover that has an arrow (the insert menu, the Callout
//!   Type picker, the table hint bar) is opened at several places and its
//!   arrow's tip measured against the popover's surface: it must be at least
//!   `MIN_ARROW_INSET` px from either edge, so the arrow never sits on a
//!   rounded corner.
//! - The hint bar shows whenever the cursor is in a table, whether it was
//!   just inserted or not, and goes when the cursor leaves it.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use crate::popover_anchor::MIN_ARROW_INSET;
use burrow_core::markdown::Pos;
use relm4::gtk::gdk::{Key, ModifierType as Mods};
use relm4::gtk::{self, prelude::*};

/// A visible popover with `class` among the view's children.
fn popover(ed: &LiveEditor, class: &str) -> Option<gtk::Popover> {
    let mut child = ed.view().first_child();
    while let Some(w) = child {
        if let Ok(p) = w.clone().downcast::<gtk::Popover>()
            && p.has_css_class(class)
            && p.is_visible()
        {
            return Some(p);
        }
        child = w.next_sibling();
    }
    None
}

/// How far in from its nearer edge the arrow's tip is, in px, of the popover
/// with `class`. The tip is the middle of the rectangle it points to (a
/// proxy: GTK may clamp the real arrow); an error says what couldn't be measured.
fn arrow_clearance(ed: &LiveEditor, class: &str) -> Result<i32, String> {
    let p = popover(ed, class).ok_or("the popover isn't visible")?;
    let (set, at) = p.pointing_to();
    if !set {
        return Err("it points at nothing".into());
    }
    let tip_in_view = f64::from(at.x() + at.width() / 2);
    let parent = p.parent().ok_or("no parent")?;
    let native = parent.native().ok_or("the parent has no native")?;
    let root: gtk::Widget = native.clone().upcast();
    let (ox, _) = native.surface_transform();
    let tip_x = parent
        .compute_point(&root, &gtk::graphene::Point::new(tip_in_view as f32, 0.0))
        .ok_or("no transform")?
        .x();
    let tip = (f64::from(tip_x) + ox) as i32;
    let surface = p
        .native()
        .and_then(|n| n.surface())
        .ok_or("the popover has no surface")?;
    let popup = surface
        .downcast::<gtk::gdk::Popup>()
        .map_err(|_| "its surface isn't a popup")?;
    let (left, width) = (popup.position_x(), popup.width());
    Ok((tip - left).min(left + width - tip))
}

fn check(r: &mut Report, ed: &LiveEditor, name: &str, class: &str) {
    pump(150);
    let got = arrow_clearance(ed, class);
    r.check(
        &format!("the {name}'s arrow is clear of its rounded corners (A1)"),
        got.as_ref().is_ok_and(|c| *c >= MIN_ARROW_INSET),
        || format!("clearance {got:?}, need {MIN_ARROW_INSET} px"),
    );
}

fn fresh(ed: &LiveEditor, note: &str, at: Pos) {
    ed.load(note);
    ed.place_cursor(at);
    ed.reparse_now();
    pump(60);
}

/// `/` typed at the cursor, as the view would.
fn slash(ed: &LiveEditor) {
    if !ed.key_press(Key::slash, Mods::empty()) {
        let b = ed.buffer();
        b.begin_user_action();
        b.insert_at_cursor("/");
        b.end_user_action();
    }
    ed.reparse_now();
    pump(30);
    ed.flush_insert_menu();
}

pub fn run(ed: &LiveEditor, r: &mut Report) {
    ed.view().grab_focus();
    // The insert menu: a `/` at the start of a line (the thinnest anchor,
    // nearest the left edge), and Ctrl+/ at the end of a line of text.
    fresh(ed, "text\n\n", Pos::new(1, 0));
    slash(ed);
    check(r, ed, "insert menu", "insert-menu");
    ed.key_press(Key::Escape, Mods::empty());
    fresh(ed, "A line of text\n\n", Pos::new(0, 14));
    ed.key_press(Key::slash, Mods::CONTROL_MASK);
    check(r, ed, "insert menu (Ctrl+/)", "insert-menu");
    ed.key_press(Key::Escape, Mods::empty());

    // The Callout Type picker, pointing at the one-word title "Note".
    fresh(ed, "text\n\n", Pos::new(1, 0));
    ed.insert_callout(None);
    check(r, ed, "callout type picker", "callout-picker");
    ed.key_press(Key::Escape, Mods::empty());

    // The table hint bar, under a table's first column.
    fresh(ed, "text\n\n", Pos::new(1, 0));
    ed.insert_table();
    check(r, ed, "table hint bar", "table-hints");

    hint_on_existing_tables(ed, r);
    hint_after_another_popover(ed, r);
    hint_needs_an_editable_view(ed, r);

    let bad = crate::popover_anchor::audit(ed.view().upcast_ref());
    r.check(
        "every arrowed popover in the editor is start-aligned with no x offset, and points somewhere when shown (A1)",
        bad.is_empty(),
        || bad.join("; "),
    );
}

/// ED-14: another popover over a table hides the bar, and it comes back
/// when that popover closes while the cursor is still in the table.
fn hint_after_another_popover(ed: &LiveEditor, r: &mut Report) {
    const NOTE: &str = "intro\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\nafter\n";
    fresh(ed, NOTE, Pos::new(0, 0));
    ed.view().grab_focus();
    ed.place_cursor(Pos::new(4, 3));
    ed.reparse_now();
    pump(300);
    let before = ed.table_hint_shown();
    ed.type_text("[[");
    pump(300);
    let completing = ed.completion_rows().is_some();
    let hidden = !ed.table_hint_shown();
    ed.complete_key(Key::Escape, Mods::empty());
    pump(300);
    let back = ed.table_hint_shown();
    r.check(
        "the hint bar hides under the link popup and returns when it closes with the cursor still in the table (ED-14)",
        before && completing && hidden && back,
        || format!("before {before}, completing {completing}, hidden {hidden}, back {back}"),
    );
}

/// ED-14: a view that can't be edited takes none of the table keys, so it
/// shows no bar that lists them.
fn hint_needs_an_editable_view(ed: &LiveEditor, r: &mut Report) {
    const NOTE: &str = "intro\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\nafter\n";
    fresh(ed, NOTE, Pos::new(0, 0));
    ed.view().grab_focus();
    ed.view().set_editable(false);
    ed.place_cursor(Pos::new(4, 2));
    ed.reparse_now();
    pump(300);
    let read_only = ed.table_hint_shown();
    ed.view().set_editable(true);
    ed.place_cursor(Pos::new(0, 0));
    ed.reparse_now();
    pump(100);
    ed.place_cursor(Pos::new(4, 2));
    ed.reparse_now();
    pump(300);
    let editable = ed.table_hint_shown();
    r.check(
        "no hint bar in a view that can't be edited, one in a view that can (ED-14)",
        !read_only && editable,
        || format!("read-only {read_only}, editable {editable}"),
    );
}

/// ED-14 (Ben, 2026-12-01): the hint bar shows for any table the cursor is
/// in, and goes when it leaves.
fn hint_on_existing_tables(ed: &LiveEditor, r: &mut Report) {
    const NOTE: &str = "intro\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\nafter\n";
    fresh(ed, NOTE, Pos::new(0, 0));
    ed.view().grab_focus();
    ed.place_cursor(Pos::new(4, 2));
    ed.reparse_now();
    pump(300);
    let inside = ed.table_hint_shown();
    let clearance = arrow_clearance(ed, "table-hints");
    ed.place_cursor(Pos::new(6, 0));
    ed.reparse_now();
    pump(150);
    let outside = ed.table_hint_shown();
    ed.place_cursor(Pos::new(2, 1));
    ed.reparse_now();
    pump(300);
    let back = ed.table_hint_shown();
    r.check(
        "the hint bar shows when the cursor is in an existing table, goes when it leaves, and returns when it comes back (ED-14)",
        inside && !outside && back && clearance.as_ref().is_ok_and(|c| *c >= MIN_ARROW_INSET),
        || format!("inside {inside}, outside {outside}, back {back}, clearance {clearance:?}"),
    );
}
