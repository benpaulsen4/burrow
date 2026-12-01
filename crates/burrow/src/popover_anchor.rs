//! Where a popover's arrow points, for every popover in Burrow.
//!
//! A popover with an arrow puts the arrow at the middle of the rectangle it
//! points to, and a popover aligned to the start lines its edge up with that
//! rectangle's. Pointing a thin rectangle (a `/`, a cursor, a table's first
//! column) therefore left the arrow on the popover's rounded corner, and
//! each new menu reintroduced it (Ben's checklists, 2026-11-23 and
//! 2026-12-01). This module is the one place that points popovers:
//!
//! - [`point_at`] and [`point_span`]: an arrowed popover. The anchor is made
//!   [`ARROW_INSET`] px either side of the arrow's tip, and the popover is
//!   aligned to the start, so the arrow sits `ARROW_INSET` px in from the
//!   popover's start edge, whatever the thing pointed at is wide.
//! - [`point_rect`]: the same for a rectangle already made by [`menu_anchor`].
//! - [`point_plain`]: a popover with no arrow (`has_arrow: false`), which
//!   has no corner to clear and keeps its own alignment and offset.
//!
//! The rule is enforced by a test below that reads the crate's sources: no
//! other file may call `set_pointing_to` or turn an arrow on explicitly (a
//! popover has one by default). A fidelity check measures the arrow on each
//! editor popover (`dev/popovers.rs`).

use relm4::gtk::prelude::*;
use relm4::gtk::{self, gdk};

/// How far in from the popover's start edge the arrow's tip sits. A popover's
/// corners are 12 px round and the arrow's base is about 16 px wide, so the
/// tip must be at least [`MIN_ARROW_INSET`] in; this leaves room to spare.
pub const ARROW_INSET: i32 = 32;

/// The least the arrow's tip may sit from a popover's edge: the corner's
/// radius and the arrow's half-width. The fidelity check holds to it.
pub const MIN_ARROW_INSET: i32 = 20;

/// The sidebar's menus' name for [`ARROW_INSET`] (D1, D2, D5).
pub const MENU_ARROW_INSET: i32 = ARROW_INSET;

const _: () = assert!(ARROW_INSET >= MIN_ARROW_INSET);

/// A rectangle `height` tall from `y`, centred on `x`: a popover aligned to
/// the start lines its edge up with it and puts its arrow at `x`.
pub fn menu_anchor(x: i32, y: i32, height: i32) -> gdk::Rectangle {
    gdk::Rectangle::new(x - ARROW_INSET, y, ARROW_INSET * 2, height)
}

/// Point `popover`'s arrow at `at`, a rectangle from [`menu_anchor`].
pub fn point_rect(popover: &impl IsA<gtk::Popover>, at: &gdk::Rectangle) {
    let p = popover.upcast_ref::<gtk::Popover>();
    p.set_halign(gtk::Align::Start);
    p.set_pointing_to(Some(at));
}

/// Point `popover`'s arrow at `x`, on a line `height` tall from `y`.
pub fn point_at(popover: &impl IsA<gtk::Popover>, x: i32, y: i32, height: i32) {
    point_rect(popover, &menu_anchor(x, y, height));
}

/// Point `popover`'s arrow at the middle of the span `x` to `x + width`.
pub fn point_span(popover: &impl IsA<gtk::Popover>, x: i32, y: i32, width: i32, height: i32) {
    point_at(popover, x + width.max(1) / 2, y, height);
}

/// Point an arrowless popover at `at`: its own alignment and offset hold.
pub fn point_plain(popover: &impl IsA<gtk::Popover>, at: &gdk::Rectangle) {
    debug_assert!(
        !popover.upcast_ref::<gtk::Popover>().has_arrow(),
        "an arrowed popover points through point_at"
    );
    popover
        .upcast_ref::<gtk::Popover>()
        .set_pointing_to(Some(at));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_anchor_puts_the_arrow_at_x_and_clear_of_the_corner() {
        let at = menu_anchor(100, 7, 20);
        assert_eq!(at.x() + at.width() / 2, 100);
        assert_eq!((at.y(), at.height()), (7, 20));
        assert_eq!(100 - at.x(), ARROW_INSET);
    }

    fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|x| x == "rs") {
                out.push((
                    path.to_string_lossy().into_owned(),
                    std::fs::read_to_string(&path).unwrap(),
                ));
            }
        }
    }

    /// A new popover can't point itself: every arrowed one goes through
    /// this module, or this fails (A1, 2026-12-01).
    #[test]
    fn no_popover_points_itself_outside_the_helper() {
        let mut files = Vec::new();
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        assert!(
            files.len() > 20,
            "the scan found only {} files",
            files.len()
        );
        let banned = [
            ".set_pointing_to(",
            "set_has_arrow(true)",
            "set_has_arrow: true",
            "has_arrow: true",
        ];
        let mut bad = Vec::new();
        for (path, text) in &files {
            if path.ends_with("src/popover_anchor.rs") {
                continue;
            }
            for (n, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                if banned.iter().any(|b| code.contains(b)) {
                    bad.push(format!("{path}:{}: {}", n + 1, line.trim()));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "point popovers with popover_anchor::{{point_at, point_span, point_rect, point_plain}} \
             (see docs/editor-notes.md, \"Popover arrows\"):\n{}",
            bad.join("\n")
        );
    }
}
