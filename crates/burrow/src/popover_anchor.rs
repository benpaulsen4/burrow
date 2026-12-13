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
//! The rule is enforced three ways:
//!
//! - [`audit`] walks a widget tree at run time and reports any arrowed
//!   popover that is not start-aligned, has an x offset, or (shown) points
//!   at nothing. The fidelity checks (`dev/popovers.rs`) run it over the
//!   editor and the property block, and measure the arrow on each editor
//!   popover. [`point_plain`] on an arrowed popover points it properly
//!   rather than trust the caller.
//! - A source scan below allows popovers to be built only in the files
//!   listed in `POPOVER_FILES`, each with a count and a reason, so a new
//!   popover (which has an arrow by default) fails until it is read against
//!   this rule and added.
//! - The same scan bans pointing, arrows and x offsets set outside this
//!   module, in every spelling (`set_pointing_to`, `pointing_to(`,
//!   `has_arrow(true)`, `has-arrow`, `has_arrow: true`, `set_offset` with
//!   a non-zero x on an arrowed popover).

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

/// Point an arrowless popover at `at`: its own alignment and offset hold. A
/// popover that has an arrow after all is pointed as [`point_at`] would,
/// whatever the caller thought.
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

    /// A line without its comment: a `//` inside a string is not one.
    fn code(line: &str) -> String {
        let (mut out, mut in_str, mut esc) = (String::new(), false, false);
        let chars: Vec<char> = line.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            if !in_str && c == '/' && chars.get(i + 1) == Some(&'/') {
                break;
            }
            out.push(c);
            if in_str && c == '\\' && !esc {
                esc = true;
                continue;
            }
            if c == '"' && !esc {
                in_str = !in_str;
            }
            esc = false;
        }
        out
    }

    /// The files that build popovers: how many each, and how each is placed.
    /// A new popover isn't here until someone has read this module's rule.
    const POPOVER_FILES: [(&str, usize, &str); 14] = [
        ("app/switcher.rs", 1, "MenuButton"),
        ("app/folder_popover.rs", 1, "pointed by Sidebar::popup_over"),
        ("app/context_menu.rs", 1, "popup_menu points it"),
        ("app/window/backlinks.rs", 1, "MenuButton"),
        ("dev/window.rs", 1, "spike, MenuButton"),
        ("editor/complete.rs", 1, "arrowless, point_plain"),
        ("editor/tables.rs", 1, "hint bar, point_span"),
        ("editor/insert_menu.rs", 1, "point_span"),
        ("editor/callout.rs", 1, "point_span"),
        ("properties/add.rs", 1, "point_rect, MenuButton"),
        ("properties/date.rs", 1, "point_rect, MenuButton"),
        ("properties/rename.rs", 1, "point_at"),
        ("properties/row.rs", 1, "MenuButton"),
        ("properties/suggest.rs", 1, "arrowless, point_plain"),
    ];

    /// Files whose popovers have no arrow, so may offset themselves.
    const ARROWLESS: [&str; 2] = ["editor/complete.rs", "properties/suggest.rs"];

    fn builds_popover(code: &str) -> bool {
        if code.contains("->") || code.contains("struct ") || code.contains("impl ") {
            return false;
        }
        // `Popover` or `PopoverMenu`, not part of a longer name, followed by
        // a `view!` block, a constructor or a builder.
        ["PopoverMenu", "Popover"].iter().any(|name| {
            code.match_indices(name).any(|(i, _)| {
                let before = code[..i].chars().next_back();
                let rest = &code[i + name.len()..];
                !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
                    && [" {", "::new(", "::builder(", "::default(", "::from_model"]
                        .iter()
                        .any(|f| rest.starts_with(f))
            })
        })
    }

    /// The first number in `(x, y)` after `at`, if it isn't 0.
    fn offset_x(code: &str) -> Option<String> {
        let i = code.find("set_offset")?;
        let rest = code[i + "set_offset".len()..].trim_start_matches([':', ' ', '(']);
        let x: String = rest.chars().take_while(|c| *c != ',').collect();
        (x.trim() != "0").then(|| x.trim().to_string())
    }

    /// A new popover can't point itself or be placed another way: every
    /// arrowed one goes through this module, or this fails (A1, 2026-12-01).
    #[test]
    fn no_popover_is_placed_outside_the_helper() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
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
                .unwrap_or(path)
                .to_string();
            if rel == "popover_anchor.rs" {
                continue;
            }
            let arrowless = ARROWLESS.contains(&rel.as_str());
            let mut built = 0;
            for (n, line) in text.lines().enumerate() {
                let c = code(line);
                let at = format!("{rel}:{}: {}", n + 1, line.trim());
                if builds_popover(&c) {
                    built += 1;
                }
                let getter = |name: &str| {
                    // `name()` with nothing in it reads the value.
                    c.match_indices(name)
                        .any(|(i, _)| !c[i + name.len()..].starts_with(')'))
                };
                let arrow_on = c.contains("has-arrow")
                    || c.contains("has_arrow: true")
                    || c.match_indices("has_arrow(").any(|(i, _)| {
                        let rest = &c[i + "has_arrow(".len()..];
                        !rest.starts_with(')') && !rest.starts_with("false")
                    });
                if getter("pointing_to(") || arrow_on {
                    bad.push(at.clone());
                }
                if !arrowless && offset_x(&c).is_some() {
                    bad.push(format!("{at} (x offset on an arrowed popover)"));
                }
            }
            let allowed = POPOVER_FILES
                .iter()
                .find(|(f, _, _)| *f == rel)
                .map_or(0, |(_, n, _)| *n);
            if built != allowed {
                bad.push(format!(
                    "{rel}: builds {built} popover(s), POPOVER_FILES allows {allowed}"
                ));
            }
        }
        assert!(
            bad.is_empty(),
            "point popovers with popover_anchor::{{point_at, point_span, point_rect, point_plain}}, \
             and list a new popover in POPOVER_FILES (see docs/editor-notes.md, \"Popover arrows\"):\n{}",
            bad.join("\n")
        );
    }

    #[test]
    fn the_scan_sees_every_way_to_build_a_popover() {
        for c in [
            "popover = gtk::Popover {",
            "popover = PopoverMenu {",
            "let p = gtk::PopoverMenu::builder().build();",
            "let p = Popover::builder().build();",
            "let p = gtk::Popover::default();",
            "let p = Popover::new();",
            "gtk::PopoverMenu::from_model(Some(m))",
        ] {
            assert!(builds_popover(c), "{c}");
        }
        for c in [
            "fn build() -> gtk::Popover {",
            "impl LinkPopover {",
            "let ui = LinkPopover::new();",
            "p.downcast::<gtk::Popover>()",
        ] {
            assert!(!builds_popover(c), "{c}");
        }
    }

    #[test]
    fn the_scan_reads_code_not_comments_or_strings() {
        assert_eq!(code("a(); // set_pointing_to("), "a(); ");
        assert!(code("p.set_pointing_to(r); // x").contains("set_pointing_to("));
        assert!(code("let u = \"http://x\"; p.set_pointing_to(r);").contains("set_pointing_to("));
        assert_eq!(offset_x("set_offset: (-12, 4),").as_deref(), Some("-12"));
        assert_eq!(offset_x("p.set_offset(0, 4)"), None);
    }
}
