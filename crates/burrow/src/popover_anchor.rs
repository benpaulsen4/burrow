//! Where a popover's arrow points, for every popover in Burrow.
//!
//! A popover with an arrow puts the arrow at the middle of the rectangle it
//! points to, and a popover aligned to the start lines its edge up with that
//! rectangle's. Pointing a thin rectangle (a `/`, a cursor, a table's first
//! column) therefore left the arrow on the popover's rounded corner, and
//! each new menu reintroduced it. This module is the one place that points popovers:
//!
//! - [`point_at`] and [`point_span`]: an arrowed popover. The anchor is made
//!   [`ARROW_INSET`] px either side of the arrow's tip, and the popover is
//!   aligned to the start, so the arrow sits `ARROW_INSET` px in from the
//!   popover's start edge, whatever the thing pointed at is wide.
//! - [`point_rect`]: the same for a rectangle already made by [`menu_anchor`].
//! - [`point_plain`]: a popover with no arrow (`has_arrow: false`), which
//!   has no corner to clear and keeps its own alignment and offset.
//!
//! The rule is enforced three ways:
//!
//! - [`audit`] walks a widget tree at run time and reports any arrowed
//!   popover that is not start-aligned, has an x offset, or (shown) points
//!   at nothing. The fidelity checks (`dev/popovers.rs`) run it over the
//!   editor and the property block, and measure the arrow on each editor
//!   popover. [`point_plain`] on an arrowed popover points it properly
//!   rather than trust the caller.
//! - `clippy.toml` (`disallowed-methods`) bans, outside this module,
//!   `set_pointing_to`, `set_has_arrow`, `set_offset` and the builder's
//!   `pointing_to` and `has_arrow` (a `view!` spelling of any of them is
//!   the same call), and the explicit popover constructors. A site with a
//!   reason carries `#[expect(clippy::disallowed_methods, reason = "...")]`,
//!   so a new popover is read against this rule at review.
//! - The test `no_new_file_declares_a_popover_unread` scans the sources for
//!   a `gtk::Popover { .. }` in `view!`, which clippy can't see (it expands
//!   to `Default::default()`). A file that declares one must be listed in
//!   `VIEW_POPOVER_FILES`, so a new one is read against this rule too.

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
#[expect(
    clippy::disallowed_methods,
    reason = "the sanctioned place that points an arrowed popover (spec 6.1)"
)]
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

/// Point an arrowless popover at `at`: its own alignment and offset hold. A
/// popover that has an arrow after all is pointed as [`point_at`] would,
/// whatever the caller thought.
#[expect(
    clippy::disallowed_methods,
    reason = "the sanctioned place that points an arrowless popover (spec 6.1)"
)]
pub fn point_plain(popover: &impl IsA<gtk::Popover>, at: &gdk::Rectangle) {
    let p = popover.upcast_ref::<gtk::Popover>();
    if p.has_arrow() {
        point_span(p, at.x(), at.y(), at.width(), at.height());
    } else {
        p.set_pointing_to(Some(at));
    }
}

/// Every popover under `root` (parked or shown) whose arrow can land on a
/// rounded corner, as one line each. A popover opened from a `GtkMenuButton`
/// is placed by the button, so is left alone unless it was pointed by hand.
#[cfg(feature = "dev")]
pub fn audit(root: &gtk::Widget) -> Vec<String> {
    let mut bad = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(w) = stack.pop() {
        let mut child = w.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            stack.push(c);
        }
        let Ok(p) = w.clone().downcast::<gtk::Popover>() else {
            continue;
        };
        if !p.has_arrow() {
            continue;
        }
        let pointed = p.pointing_to().0;
        let by_button = p.parent().is_some_and(|b| b.is::<gtk::MenuButton>());
        if by_button && !pointed {
            continue;
        }
        let name = format!("{} {:?}", p.css_name(), p.css_classes());
        if p.halign() != gtk::Align::Start {
            bad.push(format!("{name}: halign {:?}, not Start", p.halign()));
        }
        if p.offset().0 != 0 {
            bad.push(format!("{name}: x offset {}", p.offset().0));
        }
        if p.is_visible() && !pointed && !by_button {
            bad.push(format!("{name}: shown, pointing at its whole parent"));
        }
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_anchor_puts_the_arrow_at_x_and_clear_of_the_corner() {
        let at = menu_anchor(100, 7, 20);
        assert_eq!(at.x() + at.width() / 2, 100);
        assert_eq!((at.y(), at.height()), (7, 20));
        assert_eq!(100 - at.x(), ARROW_INSET);
    }

    /// The files that declare a popover in `view!` (`gtk::Popover { .. }`,
    /// which clippy can't see: it expands to `Default::default()`), and how
    /// each is placed. A new file isn't here until someone has read this
    /// module's rule and `docs/editor-notes.md`, "Popover arrows".
    const VIEW_POPOVER_FILES: [(&str, &str); 11] = [
        ("app/switcher.rs", "MenuButton places it"),
        ("app/folder_popover.rs", "pointed by Sidebar::popup_over"),
        ("app/window/backlinks.rs", "MenuButton places it"),
        ("editor/complete.rs", "arrowless, point_plain"),
        ("editor/tables.rs", "hint bar, point_span"),
        ("editor/insert_menu.rs", "point_span"),
        ("editor/callout.rs", "point_span"),
        ("properties/add.rs", "point_rect, MenuButton"),
        ("properties/date/mod.rs", "point_rect, MenuButton"),
        ("properties/rename.rs", "point_at"),
        ("properties/suggest.rs", "arrowless, point_plain"),
    ];

    fn sources(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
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

    /// Whether a line of code declares `Popover { .. }` or `PopoverMenu { .. }`
    /// (with or without a `gtk::` path), as `view!` does. A `//` comment is
    /// cut off at the first `//`.
    fn declares_popover(line: &str) -> bool {
        let code = line.split("//").next().unwrap_or("");
        if code.contains("->") || code.contains("struct ") || code.contains("impl ") {
            return false;
        }
        ["PopoverMenu {", "Popover {"].iter().any(|name| {
            code.match_indices(name).any(|(i, _)| {
                !code[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_')
            })
        })
    }

    /// A new popover has an arrow by default, and clippy can't see `view!`
    /// build one, so a file that declares one must be listed above (A1,
    /// 2026-12-01).
    #[test]
    fn no_new_file_declares_a_popover_unread() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&src, &mut files);
        assert!(
            files.len() > 20,
            "the scan found only {} files",
            files.len()
        );
        let mut bad = Vec::new();
        for (path, text) in &files {
            let rel = path
                .strip_prefix(&format!("{}/", src.display()))
                .unwrap_or(path);
            if rel == "popover_anchor.rs" || VIEW_POPOVER_FILES.iter().any(|(f, _)| *f == rel) {
                continue;
            }
            for (n, line) in text.lines().enumerate() {
                if declares_popover(line) {
                    bad.push(format!("{rel}:{}: {}", n + 1, line.trim()));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "read popover_anchor.rs's rule, point the popover with popover_anchor, and list the \
             file in VIEW_POPOVER_FILES:\n{}",
            bad.join("\n")
        );
    }

    #[test]
    fn the_scan_sees_a_popover_in_view_and_not_a_type_or_comment() {
        for c in [
            "popover = gtk::Popover {",
            "set_popover = &gtk::Popover {",
            "popover = PopoverMenu {",
            "m = gtk::PopoverMenu {",
        ] {
            assert!(declares_popover(c), "{c}");
        }
        for c in [
            "fn build() -> gtk::Popover {",
            "impl LinkPopover {",
            "pub struct LinkPopover {",
            "// popover = gtk::Popover {",
            "let x = 1; // gtk::Popover {",
        ] {
            assert!(!declares_popover(c), "{c}");
        }
    }
}
