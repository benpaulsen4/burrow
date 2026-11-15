# Burrow Milestone 2: Live Editor Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The live Markdown editor, working on a single file passed to the
developer mode `burrow --dev-open FILE`. It renders board R1 faithfully in
light and dark, keeps the buffer byte-identical to the file, and meets the
performance targets in spec §6.2.

**Architecture:**
- `burrow-core` gains the pure parts, test-driven:
  - caret and selection semantics
  - element parent links and the reveal set (ED-03)
  - per-line model signatures for diffing (PERF-01)
  - parser fixes for nested containers, setext headings and fences
  - fixture notes for the benchmarks.
- `burrow` gains:
  - the note header, layered over the editor (ED-24)
  - `LiveView`, a GtkSourceView subclass that draws decorations
  - the palette
  - `LiveEditor`, the controller: tags, reveal, overlays, incremental
    restyle
  - developer modes: `--dev-open`, `--fidelity`, `--nav` and `--bench`.
- All GUI checks run in a Podman container under Xvfb (`tools/xvfb/`).

**Tech Stack:** Rust 2024, Relm4 0.11 (`libadwaita`, `gnome_49`), gtk4-rs
0.11, libadwaita-rs 0.9 (`v1_8` via Relm4), sourceview5 0.11 (`v5_22`),
comrak 0.59. GNOME 51 runtime (GTK 4.24, libadwaita 1.10, GtkSourceView
5.22).

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`
(revision 3). Read §6, §6.1, §6.2, §13, §14, §17 and §18 first. Also read
`docs/spike/FINDINGS.md` and the spike's code in `docs/spike/src/` (see its
README for what not to copy).

**Roadmap:** `docs/superpowers/plans/2026-11-08-burrow-v1.md`, milestone 2.
This plan expands that outline. It also resolves or defers every item in
milestone 1's "Carried into the milestone 2 plan" list (see the table at the
end).

## Global Constraints

- App ID `tech.benpaulsen.Burrow`; licence `GPL-3.0-or-later`; Rust edition
  2024; `rust-version = "1.93"`.
- Minimum platform: GNOME 51 runtime (GTK 4.24, libadwaita 1.10,
  GtkSourceView 5.22).
- Crate versions: `relm4 = { version = "0.11.0", features = ["libadwaita",
  "gnome_49"] }`, `sourceview5 = { version = "0.11.2", features = ["v5_22"] }`,
  `comrak = { version = "0.59.0", default-features = false }`.
- The buffer holds **exactly** the file's text (ED-01). Opening, revealing,
  hiding and moving through a note never change it (FILE-03). The fidelity
  runner (TEST-02) proves this on every task from Task 12 on.
- The buffer has no `GtkSourceLanguage`, and syntax highlighting is off
  (ED-01). Never chain up to GtkSourceView's `snapshot_layer` (G2).
- Never call `gtk_text_view_get_iter_at_location` or `get_iter_location`
  (G1, G2). Use `cursor_locations`, `line_yrange`, `line_at_y` or
  `iter_at_position`. Clamp every `Pos` to `TextIter` conversion through
  `LiveView::iter_at` (G3).
- Overlay children are never removed: pool them, and pool their
  space-reserving tags (G4).
- No colour literals in widget code (THEME-01). Editor colours come from
  `editor::palette`; widget CSS uses libadwaita named colours only.
- Every GTK workaround cites spec §6.1 (G1–G7) in a comment.
- **Never launch the GUI on Ben's desktop session.** Every run that opens a
  window goes through `tools/xvfb/` (a Podman container with Xvfb).
  `cargo build`, `cargo test` and `cargo clippy` on the host are fine: the
  `burrow` crate's unit tests never open a display.
- `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D
  warnings` and `cargo fmt --check` pass at every commit.
- Commit messages name the requirement IDs, and end with the
  `Co-Authored-By` line your harness specifies.

## How the GUI checks run

`tools/xvfb/` (Task 1) wraps a long-lived Podman container named
`burrow-xvfb`. It's built from the existing local image
`localhost/burrow-spike-run`, which has GTK 4.24, GtkSourceView 5.22, Xvfb,
xdotool and ImageMagick. `tools/xvfb/Containerfile` rebuilds an equivalent
image from `localhost/punchcard-build` if that one is gone. The repository is
mounted at `/src`, and the container builds into `/src/target-container`.

| Script | What it does |
|---|---|
| `tools/xvfb/run.sh [--release] MODE FILE [opts]` | Builds, runs a developer mode headless, prints its output |
| `tools/xvfb/shot.sh NAME MODE FILE [opts]` | Opens a note, screenshots the window to `shots/NAME.png` |
| `tools/xvfb/drive.sh NAME "ACTIONS" MODE FILE [opts]` | Opens a note, clicks, types and presses keys with xdotool, then screenshots |
| `tools/xvfb/down.sh` | Removes the container |

**Keyboard input works under Xvfb** once the window has X input focus
(`xdotool windowfocus --sync`), even with no window manager. `drive.sh` does
that, so typing and key presses can be tested for real. This corrects the
spike's finding that keys never arrive.

Look at every screenshot you take, with the Read tool, next to the mockup.

## Verification status of this plan's code

Each task says how its code was checked while the plan was written:
- **container-verified:** compiled, unit-tested, and run under Xvfb in the
  container, with the output shown
- **unit-tested:** compiled and its tests pass on the host
- **compiled:** builds and passes clippy, not run
- **unverified: <why>:** expect to debug it.

## File structure

| File | Responsibility | Task |
|---|---|---|
| `tools/xvfb/{common.sh,run.sh,shot.sh,drive.sh,down.sh,Containerfile}` | Headless GUI runs in a container (TEST-04) | 1, 13, 19 |
| `tools/xvfb/{a11y-probe.sh,a11y-walk.py}` | What AT-SPI exposes of the editor (ED-23) | 20 |
| `crates/burrow/src/main.rs` | Entry point: parses the developer command line, starts the app | 1 |
| `crates/burrow/src/dev/args.rs` | The developer command line (pure, unit-tested) | 1, 19 |
| `crates/burrow/src/dev/window.rs` | The developer window: header bar, note header, editor, modes | 1, 10–12, 17, 19 |
| `crates/burrow/src/note_header.rs` | The note header over the scrolled editor (ED-24) | 1 |
| `crates/burrow/src/style.css` | Widget CSS (named colours only) | 1, 11, 15, 16 |
| `crates/burrow-core/src/markdown/pos.rs` | `Caret`, `touches`, `overlaps` | 2 |
| `crates/burrow-core/src/markdown/model.rs` | Model types: derives, `Element::parent`, `ImageSource::Remote` | 3 |
| `crates/burrow-core/src/markdown/parse.rs` | Parent links, container-relative markers, setext headings, fences | 3, 4, 5 |
| `crates/burrow-core/src/markdown/reveal.rs` | Which elements are active for a cursor or selection (ED-03) | 6 |
| `crates/burrow-core/src/markdown/diff.rs` | Edits, per-line signatures, dirty and shifted spans (PERF-01) | 7, 18 |
| `crates/burrow-core/src/fixture.rs`, `crates/burrow-core/examples/fixtures.rs` | Generated notes for fidelity and benchmarks (TEST-02, TEST-03) | 8 |
| `crates/burrow/src/editor/palette.rs` | Light and dark editor colours, plus the accent (THEME-01, THEME-02) | 9 |
| `crates/burrow/src/editor/view.rs` | `LiveView`: clamped iterators, text column, decorations, callout icons (ED-01, ED-08, ED-09) | 10, 11, 14 |
| `crates/burrow/src/editor/tags.rs` | One `TextTag` per style, coloured from the palette (ED-07, THEME-03) | 11 |
| `crates/burrow/src/editor/mod.rs` | `LiveEditor`: load, reveal, guards, modes, rooms (ED-03 to ED-06) | 11, 13, 14–18, 21 |
| `crates/burrow/src/editor/overlays.rs` | Checkboxes, images and grids near the screen, routed clicks, space tags (G4, G5, G7) | 14, 15, 16, 18 |
| `crates/burrow/src/editor/images.rs` | Image paths, sizes and percent-decoding (ED-11) | 15 |
| `crates/burrow/src/editor/restyle.rs` | Incremental restyle: dirty spans, visible first, idle chunks (PERF-01, PERF-03) | 18 |
| `crates/burrow/src/dev/fidelity.rs`, `crates/burrow/src/dev/nav.rs` | TEST-02 checks and cursor walks | 12–18, 21 |
| `crates/burrow/src/dev/bench.rs` | TEST-03 timings against PERF-01 to PERF-04 | 17, 18, 21 |
| `crates/burrow/src/dev/bindings.rs` | The §14 binding dump | 19 |
| `docs/editor-notes.md` | Key-binding and G2 audits; GTK findings | 19, 20 |
| `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` | Decision log entries (§20) | 1, 20 |

---

### Task 1: Note-header spike, Xvfb tools and the developer command line (ED-24, TEST-04)

The roadmap requires this spike before anything else. If it fails, the
fallback is a header that's always visible above the editor (spec §18).

**Verification:** container-verified. Every probe line below was printed by
this code under Xvfb, and the screenshots were checked by eye.

**Files:**
- Create: `tools/xvfb/Containerfile`, `tools/xvfb/common.sh`,
  `tools/xvfb/run.sh`, `tools/xvfb/shot.sh`, `tools/xvfb/drive.sh`,
  `tools/xvfb/down.sh`
- Create: `crates/burrow/src/dev/mod.rs`, `crates/burrow/src/dev/args.rs`,
  `crates/burrow/src/dev/window.rs`, `crates/burrow/src/note_header.rs`,
  `crates/burrow/src/style.css`
- Modify: `crates/burrow/Cargo.toml`, `crates/burrow/src/main.rs`,
  `.gitignore`, `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§20)

**Interfaces:**
- Produces:
  - `dev::args::{Mode, DevArgs, parse, USAGE}`. `Mode` is `Open`, `Bench`,
    `Nav` or `Fidelity`. `DevArgs { mode, file, raw, cursor:
    Option<(i32, i32)>, scroll: Option<i32>, dark: Option<bool>,
    header_spike }`.
  - `note_header::NoteHeader::new(&gtk::ScrolledWindow, &impl
    IsA<gtk::TextView>) -> NoteHeader`, with `widget() -> &gtk::Overlay`,
    `title() -> &gtk::Entry` and `append_row(&impl IsA<gtk::Widget>)`.
    Also `HEADER_TOP` and `HEADER_GAP`.
  - `dev::window::DevWindow`, a Relm4 `SimpleComponent` with
    `Init = DevArgs`.
  - The `tools/xvfb/*.sh` scripts, as in "How the GUI checks run" above.

**How the header works:**
- **Layering:** a `gtk::Overlay` holds the `ScrolledWindow` as its main
  child and the header as an overlay child.
- **Position:** `get-child-position` places the header at
  `HEADER_TOP - vadjustment.value`, over the text column. The column is the
  view's width minus its left and right margins. `value-changed` queues a
  re-allocation, so the header moves in the same frame as the text.
- **Space:** the view's top margin is set to `HEADER_TOP + height +
  HEADER_GAP`. This happens from an idle callback whenever the measured
  height changes, never during allocation.
- **Alignment:** the header must use `halign`/`valign` `Fill`. With any other
  value GTK shrinks it to its natural width inside the rectangle. (The first
  run of the spike showed exactly that.)
- **Tab order:** GTK sorts Tab focus by position, and the header overlaps the
  top of the view, so the body would come first. `HeaderBox` overrides
  `focus()`: once the header has no further focusable child in the
  `TabForward` direction, it gives focus to the text view.

- [x] **Step 1: Add GtkSourceView to the app crate**

`crates/burrow/Cargo.toml`:
```toml
[package]
name = "burrow"
description = "A native GNOME notes app for plain Markdown vaults"
version.workspace = true
edition.workspace = true
license.workspace = true
rust-version.workspace = true

[dependencies]
burrow-core = { path = "../burrow-core" }
relm4 = { version = "0.11.0", features = ["libadwaita", "gnome_49"] }
sourceview5 = { version = "0.11.2", features = ["v5_22"] }
```

- [x] **Step 2: Write the failing tests for the developer command line**

Create `crates/burrow/src/dev/args.rs` with the module's tests first. Its
`#[cfg(test)] mod tests` is the block at the end of the file below. Then
create `crates/burrow/src/dev/mod.rs` containing only `pub mod args;`, and
add `mod dev;` to `main.rs`.

Run: `cargo test -p burrow dev::args`
Expected: FAIL to compile (`parse` not found).

- [x] **Step 3: Implement the command line**

`crates/burrow/src/dev/args.rs`:
```rust
//! Developer command line (milestone 2 only; milestone 3 replaces it with
//! the vault UI). Pure, so it is unit-tested without a display.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `--dev-open FILE`: show one note in the live editor.
    Open,
    /// `--bench FILE`: print timings (TEST-03) and quit.
    Bench,
    /// `--nav FILE`: drive cursor movement and copy via GTK signals, print
    /// the path the cursor took, and quit.
    Nav,
    /// `--fidelity FILE`: run the TEST-02 checks, print PASS/FAIL, and exit
    /// non-zero on any failure.
    Fidelity,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevArgs {
    pub mode: Mode,
    pub file: PathBuf,
    /// Start with Show Markdown Syntax on (ED-06).
    pub raw: bool,
    /// Place the cursor at `LINE:COL` (GTK line, byte in line).
    pub cursor: Option<(i32, i32)>,
    /// Scroll so this line is at the top, after layout.
    pub scroll: Option<i32>,
    /// Force the dark (`Some(true)`) or light style instead of the system's.
    pub dark: Option<bool>,
    /// Add the ED-24 spike's fake properties row to the note header.
    pub header_spike: bool,
}

pub const USAGE: &str = "usage: burrow (--dev-open | --bench | --nav | --fidelity) FILE \
[--raw] [--cursor LINE:COL] [--scroll LINE] [--dark | --light] [--header-spike]";

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<DevArgs, String> {
    let mut mode = None;
    let mut file = None;
    let mut out = DevArgs {
        mode: Mode::Open,
        file: PathBuf::new(),
        raw: false,
        cursor: None,
        scroll: None,
        dark: None,
        header_spike: false,
    };
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let m = match a.as_str() {
            "--dev-open" => Some(Mode::Open),
            "--bench" => Some(Mode::Bench),
            "--nav" => Some(Mode::Nav),
            "--fidelity" => Some(Mode::Fidelity),
            _ => None,
        };
        if let Some(m) = m {
            if mode.replace(m).is_some() {
                return Err("only one mode may be given".into());
            }
            file = Some(it.next().ok_or_else(|| format!("{a} needs a FILE"))?);
            continue;
        }
        match a.as_str() {
            "--raw" => out.raw = true,
            "--dark" => out.dark = Some(true),
            "--light" => out.dark = Some(false),
            "--header-spike" => out.header_spike = true,
            "--scroll" => {
                let v = it.next().ok_or("--scroll needs LINE")?;
                out.scroll = Some(v.parse().map_err(|_| format!("bad line {v:?}"))?);
            }
            "--cursor" => {
                let v = it.next().ok_or("--cursor needs LINE:COL")?;
                let (l, c) = v.split_once(':').ok_or("--cursor needs LINE:COL")?;
                let l = l.parse().map_err(|_| format!("bad line {l:?}"))?;
                let c = c.parse().map_err(|_| format!("bad column {c:?}"))?;
                out.cursor = Some((l, c));
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    out.mode = mode.ok_or("no mode given")?;
    out.file = PathBuf::from(file.ok_or("no FILE given")?);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Result<DevArgs, String> {
        parse(s.split_whitespace().map(String::from))
    }

    #[test]
    fn dev_open_with_options() {
        let a = p("--dev-open n.md --cursor 3:4 --raw --scroll 10 --dark --header-spike").unwrap();
        assert_eq!(a.mode, Mode::Open);
        assert_eq!(a.file, PathBuf::from("n.md"));
        assert_eq!(a.cursor, Some((3, 4)));
        assert!(a.raw && a.header_spike);
        assert_eq!(a.scroll, Some(10));
        assert_eq!(a.dark, Some(true));
    }

    #[test]
    fn each_mode_takes_a_file() {
        assert_eq!(p("--bench b.md").unwrap().mode, Mode::Bench);
        assert_eq!(p("--nav b.md").unwrap().mode, Mode::Nav);
        assert_eq!(p("--fidelity b.md").unwrap().mode, Mode::Fidelity);
        assert!(p("--bench").is_err());
    }

    #[test]
    fn rejects_nonsense() {
        assert!(p("").is_err());
        assert!(p("--dev-open a.md --bench b.md").is_err());
        assert!(p("--dev-open a.md --cursor 3").is_err());
        assert!(p("--dev-open a.md --frobnicate").is_err());
    }
}
```

Run: `cargo test -p burrow dev::args`
Expected: `test result: ok. 3 passed`.

- [x] **Step 4: Write the note header**

`crates/burrow/src/note_header.rs`:
```rust
//! The note header (spec ED-24): the title field and, from milestone 5, the
//! properties block. It is an ordinary widget layered over the editor's
//! `ScrolledWindow` with a `GtkOverlay`, not a text-view overlay, so its
//! entries get focus, keys and clicks normally (overlays can't: §6.1 G5).
//!
//! - It follows the vertical adjustment, so it scrolls away with the text.
//! - The text view reserves room for it with its top margin, updated
//!   whenever the header's height changes.
//! - The text view stays the `ScrolledWindow`'s direct child, so large notes
//!   stay virtualised (PERF-03).

use relm4::gtk::{self, glib, prelude::*, subclass::prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Space above the title, and between the header and the first body line.
pub const HEADER_TOP: i32 = 40;
pub const HEADER_GAP: i32 = 16;

mod imp {
    use super::*;

    /// A vertical box whose Tab chain continues into the text view.
    #[derive(Default)]
    pub struct HeaderBox {
        pub next: RefCell<Option<gtk::Widget>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for HeaderBox {
        const NAME: &'static str = "BurrowHeaderBox";
        type Type = super::HeaderBox;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for HeaderBox {}
    impl BoxImpl for HeaderBox {}

    impl WidgetImpl for HeaderBox {
        fn focus(&self, direction: gtk::DirectionType) -> bool {
            if self.parent_focus(direction) {
                return true;
            }
            // GTK sorts Tab order by position, and the header overlaps the
            // top of the text view, so the body would come first. Tab off
            // the last header field goes to the body explicitly (ED-24).
            if direction == gtk::DirectionType::TabForward
                && let Some(next) = self.next.borrow().as_ref()
            {
                return next.grab_focus();
            }
            false
        }
    }
}

glib::wrapper! {
    pub struct HeaderBox(ObjectSubclass<imp::HeaderBox>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl HeaderBox {
    fn new() -> Self {
        glib::Object::builder()
            .property("orientation", gtk::Orientation::Vertical)
            .build()
    }
}

/// The overlay holding the scrolled editor and the header above it.
#[derive(Clone)]
pub struct NoteHeader {
    overlay: gtk::Overlay,
    header: HeaderBox,
    title: gtk::Entry,
}

impl NoteHeader {
    /// Wrap `scroller`, whose direct child must be `view`.
    pub fn new(scroller: &gtk::ScrolledWindow, view: &impl IsA<gtk::TextView>) -> Self {
        let view: gtk::TextView = view.clone().upcast();
        debug_assert!(scroller.child().as_ref() == Some(view.upcast_ref()));
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(scroller));
        // Keep the header from drawing over the header bar when scrolled.
        overlay.set_overflow(gtk::Overflow::Hidden);

        let header = HeaderBox::new();
        header.add_css_class("note-header");
        // Fill: the rectangle from `get-child-position` is exact, and any
        // other alignment would shrink the header to its natural width.
        header.set_valign(gtk::Align::Fill);
        header.set_halign(gtk::Align::Fill);
        *header.imp().next.borrow_mut() = Some(view.clone().upcast());

        let title = gtk::Entry::builder()
            .has_frame(false)
            .css_classes(["note-title"])
            .build();
        header.append(&title);
        header.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        overlay.add_overlay(&header);

        let reserved = Rc::new(Cell::new(-1));
        let adj = scroller.vadjustment();
        let (v, a, r) = (view.clone(), adj.clone(), reserved.clone());
        overlay.connect_get_child_position(move |_, child| {
            let x = v.left_margin();
            let width = (v.width() - x - v.right_margin()).max(1);
            let (_, height, _, _) = child.measure(gtk::Orientation::Vertical, width);
            let want = HEADER_TOP + height + HEADER_GAP;
            if r.get() != want {
                r.set(want);
                // Changing the margin re-lays out the view; never do that from
                // inside an allocation.
                let v = v.clone();
                glib::idle_add_local_once(move || v.set_top_margin(want));
            }
            let y = HEADER_TOP - a.value().round() as i32;
            Some(gtk::gdk::Rectangle::new(x, y, width, height))
        });
        let o = overlay.clone();
        adj.connect_value_changed(move |_| o.queue_allocate());
        Self {
            overlay,
            header,
            title,
        }
    }

    pub fn widget(&self) -> &gtk::Overlay {
        &self.overlay
    }

    pub fn title(&self) -> &gtk::Entry {
        &self.title
    }

    /// Add a row under the title (the properties block, from milestone 5).
    pub fn append_row(&self, row: &impl IsA<gtk::Widget>) {
        let sep = self.header.last_child();
        match sep {
            Some(sep) => {
                row.as_ref().insert_before(&self.header, Some(&sep));
            }
            None => self.header.append(row),
        }
    }
}
```

- [x] **Step 5: Write the developer window, CSS and entry point**

The window shows the file in a plain `sourceview5::View` for now (Task 11
swaps in the live editor). With `--header-spike` it adds a fake properties
row, a key and a value button with a popover, and runs a probe. The probe
prints the Tab order, typing into the title, whether the popover opened,
and the header's drift from the text while scrolling.

`crates/burrow/src/dev/mod.rs`:
```rust
//! Developer modes for milestone 2 (`burrow --dev-open FILE`, …). Milestone 3
//! replaces `--dev-open` with the vault UI; the others stay as test tools.

pub mod args;
pub mod window;
```

`crates/burrow/src/dev/window.rs`:
```rust
//! The developer window: one note in the editor, under a header bar.

use super::args::{DevArgs, Mode};
use crate::note_header::NoteHeader;
use relm4::adw::prelude::*;
use relm4::prelude::*;
use relm4::{adw, gtk};
use sourceview5::prelude::*;
use std::time::Duration;

pub struct DevWindow;

#[relm4::component(pub)]
impl SimpleComponent for DevWindow {
    type Init = DevArgs;
    type Input = ();
    type Output = ();

    view! {
        adw::ApplicationWindow {
            set_default_size: (900, 1000),
            set_title: Some("Burrow"),

            #[name = "toolbar"]
            adw::ToolbarView {
                add_top_bar = &adw::HeaderBar {},
            },
        }
    }

    fn init(
        args: DevArgs,
        root: Self::Root,
        _sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let widgets = view_output!();
        if let Some(dark) = args.dark {
            adw::StyleManager::default().set_color_scheme(if dark {
                adw::ColorScheme::ForceDark
            } else {
                adw::ColorScheme::ForceLight
            });
        }
        let text = std::fs::read_to_string(&args.file).unwrap_or_else(|e| {
            eprintln!("burrow: can't read {}: {e}", args.file.display());
            std::process::exit(2)
        });

        let buffer = sourceview5::Buffer::new(None::<&gtk::TextTagTable>);
        buffer.set_highlight_syntax(false);
        buffer.set_text(&text);
        let view = sourceview5::View::with_buffer(&buffer);
        view.set_wrap_mode(gtk::WrapMode::WordChar);
        view.set_left_margin(56);
        view.set_right_margin(56);
        view.set_bottom_margin(120);
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&view)
            .build();
        let header = NoteHeader::new(&scroller, &view);
        let stem = args.file.file_stem().unwrap_or_default().to_string_lossy();
        header.title().set_text(&stem);
        if args.header_spike {
            header.append_row(&spike_properties_row());
        }
        widgets.toolbar.set_content(Some(header.widget()));
        buffer.place_cursor(&buffer.start_iter());
        view.grab_focus();

        if let Some(line) = args.scroll {
            let v = view.clone();
            gtk::glib::timeout_add_local_once(Duration::from_millis(300), move || {
                if let Some(mut it) = v.buffer().iter_at_line(line) {
                    v.scroll_to_iter(&mut it, 0.0, true, 0.0, 0.0);
                }
            });
        }
        if args.mode == Mode::Open && args.header_spike {
            let (v, h) = (view.clone(), header.clone());
            gtk::glib::timeout_add_local_once(Duration::from_millis(800), move || {
                header_spike_probe(&v, &h);
            });
        }
        ComponentParts {
            model: DevWindow,
            widgets,
        }
    }
}

/// A stand-in for one properties row (ED-24 spike): a key, and a value
/// button that opens a popover.
fn spike_properties_row() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("spike-row");
    let key = gtk::Label::new(Some("Due"));
    key.add_css_class("key");
    key.set_width_chars(14);
    key.set_xalign(0.0);
    let popover = gtk::Popover::builder().child(&gtk::Calendar::new()).build();
    let value = gtk::MenuButton::builder()
        .label("14 Nov 2026")
        .popover(&popover)
        .css_classes(["flat"])
        .build();
    row.append(&key);
    row.append(&value);
    row
}

/// Prints what the ED-24 spike must show, for the Xvfb run to check:
/// focus order, typing into the title, and the popover opening.
fn header_spike_probe(view: &sourceview5::View, header: &NoteHeader) {
    let window = view.root().and_downcast::<gtk::Window>().expect("window");
    let focused = |w: &gtk::Window| {
        gtk::prelude::GtkWindowExt::focus(w)
            .map(|f| {
                let mut name = f.type_().name().to_string();
                if f.is_ancestor(header.title()) || &f == header.title().upcast_ref::<gtk::Widget>()
                {
                    name = "title".into();
                } else if f.ancestor(gtk::MenuButton::static_type()).is_some() {
                    name = "property".into();
                } else if &f == view.upcast_ref::<gtk::Widget>() {
                    name = "body".into();
                }
                name
            })
            .unwrap_or_else(|| "none".into())
    };
    header.title().grab_focus();
    let mut order = vec![focused(&window)];
    for _ in 0..2 {
        window.child_focus(gtk::DirectionType::TabForward);
        order.push(focused(&window));
    }
    println!("spike tab order: {}", order.join(" -> "));

    header.title().grab_focus();
    let mut at = header.title().text().chars().count() as i32;
    header.title().insert_text(" typed", &mut at);
    println!("spike title text: {}", header.title().text());

    let mut child = header.widget().first_child();
    let mut button = None;
    while let Some(c) = child {
        if let Some(b) = find_menu_button(&c) {
            button = Some(b);
            break;
        }
        child = c.next_sibling();
    }
    if let Some(b) = button {
        b.popup();
        let shown = b.popover().is_some_and(|p| p.is_visible());
        println!("spike popover shown: {shown}");
    }
    println!("spike view top margin: {}", view.top_margin());

    // Scroll in steps; after each frame, the header's top must sit exactly
    // HEADER_TOP above where the text view's top margin starts.
    let adj = view.vadjustment().expect("vadjustment");
    let ctx = gtk::glib::MainContext::default();
    let mut drift = Vec::new();
    for value in [0.0, 37.0, 120.0, 400.0, 0.0] {
        adj.set_value(value);
        for _ in 0..3 {
            while ctx.pending() {
                ctx.iteration(false);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let start = view.buffer().start_iter();
        let (line_y, _) = view.line_yrange(&start);
        let (_, text_top) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, line_y);
        let header_top = header
            .title()
            .compute_bounds(header.widget())
            .map(|b| b.y() as i32)
            .unwrap_or(i32::MIN);
        let expect = text_top - view.top_margin() + crate::note_header::HEADER_TOP;
        drift.push(header_top - expect);
    }
    println!("spike scroll drift px: {drift:?}");
}

fn find_menu_button(w: &gtk::Widget) -> Option<gtk::MenuButton> {
    if let Some(b) = w.downcast_ref::<gtk::MenuButton>() {
        return Some(b.clone());
    }
    let mut c = w.first_child();
    while let Some(x) = c {
        if let Some(b) = find_menu_button(&x) {
            return Some(b);
        }
        c = x.next_sibling();
    }
    None
}
```

`crates/burrow/src/style.css`:
```css
/* Burrow's widget CSS. Colours are libadwaita named colours only (THEME-01). */
.note-title {
  font-size: 30px;
  font-weight: 800;
  padding: 0;
  margin-bottom: 10px;
  background: none;
  min-height: 0;
}
.note-header separator { margin-bottom: 0; }
.spike-row { padding: 6px 0; }
.spike-row label.key { color: alpha(@view_fg_color, 0.62); }
```

`crates/burrow/src/main.rs`:
```rust
//! Burrow: a native GNOME notes app for plain Markdown vaults.
//!
//! Milestone 2 runs the live editor on a single file through developer
//! modes (`burrow --dev-open FILE`, see `dev::args`). Milestone 3 brings the
//! vault and sidebar.

mod dev;
mod note_header;

use relm4::prelude::*;

pub const APP_ID: &str = "tech.benpaulsen.Burrow";

fn main() {
    let args = match dev::args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("burrow: {e}\n{}", dev::args::USAGE);
            std::process::exit(2);
        }
    };
    let app = RelmApp::new(APP_ID).with_args(Vec::new());
    relm4::set_global_css(include_str!("style.css"));
    app.run::<dev::window::DevWindow>(args);
}
```

Run: `cargo build -p burrow && cargo clippy --workspace --all-targets -- -D warnings`
Expected: both succeed with no warnings. **Don't run the binary on the
host.**

- [x] **Step 6: Add the Xvfb tools**

`tools/xvfb/Containerfile`:
```dockerfile
# Throwaway image for running Burrow under Xvfb, isolated from the desktop
# (AGENTS.md, spec TEST-04). Derived from Ben's GTK build image; the local
# image `localhost/burrow-spike-run` is the same thing, already built.
#   podman build -t localhost/burrow-xvfb tools/xvfb
FROM localhost/punchcard-build
RUN pacman -Sy --noconfirm --needed gtksourceview5 xdotool imagemagick xorg-server-xvfb \
    && pacman -Scc --noconfirm
```

`tools/xvfb/common.sh`:
```sh
# Shared by the tools/xvfb scripts. Sourced, not run.
# Everything GUI runs inside the container $C on display :99, never on the
# host session (AGENTS.md: launching and killing a GUI there crashed it).
set -eu
cd "$(dirname "$0")/../.."
C=${BURROW_XVFB_CONTAINER:-burrow-xvfb}
IMAGE=${BURROW_XVFB_IMAGE:-localhost/burrow-spike-run}
PROFILE=debug
CARGO_FLAG=""
mkdir -p shots

up() {
  if ! podman container exists "$C"; then
    podman run -d --name "$C" -v "$PWD":/src -v "$HOME/.cargo/registry":/root/.cargo/registry \
      -e CARGO_TARGET_DIR=/src/target-container \
      -e TZ="$(timedatectl show -p Timezone --value 2>/dev/null || echo UTC)" \
      "$IMAGE" sleep infinity >/dev/null
    podman exec "$C" sh -c 'mkdir -p /root/.config/gtk-4.0 && printf "[Settings]\ngtk-decoration-layout=:close\n" > /root/.config/gtk-4.0/settings.ini'
  fi
  if [ "$(podman inspect -f '{{.State.Running}}' "$C")" != true ]; then
    podman start "$C" >/dev/null
  fi
  podman exec "$C" sh -c 'pgrep -x Xvfb >/dev/null || (Xvfb :99 -screen 0 1100x1100x24 >/dev/null 2>&1 &)'
}

build() {
  podman exec "$C" sh -c "cd /src && cargo build -q -p burrow $CARGO_FLAG 2>&1 | grep -E '^error' -A12 || true"
}

# The environment every Burrow run in the container gets.
RUN_ENV="DISPLAY=:99 GDK_BACKEND=x11 NO_AT_BRIDGE=1 GSK_RENDERER=cairo"
```

`tools/xvfb/run.sh`:
```sh
#!/bin/sh
# Run a Burrow developer mode headless and print its output.
# Usage: tools/xvfb/run.sh [--release] --bench|--nav|--fidelity|--dev-open FILE [opts]
# FILE is relative to the repository root.
. "$(dirname "$0")/common.sh"
if [ "${1:-}" = "--release" ]; then PROFILE=release; CARGO_FLAG="--release"; shift; fi
up
build
podman exec "$C" sh -c 'pkill -x burrow || true'
podman exec "$C" sh -c "cd /src && $RUN_ENV timeout 300 dbus-run-session -- ./target-container/$PROFILE/burrow $* 2>&1"
```

`tools/xvfb/shot.sh`:
```sh
#!/bin/sh
# Open a note in the container and screenshot the window to shots/NAME.png.
# Usage: tools/xvfb/shot.sh NAME [--release] FILE-AND-OPTIONS...
#   e.g. tools/xvfb/shot.sh bold --dev-open tests/fixtures/r1.md --cursor 14:19
. "$(dirname "$0")/common.sh"
NAME=$1; shift
if [ "${1:-}" = "--release" ]; then PROFILE=release; CARGO_FLAG="--release"; shift; fi
up
build
podman exec "$C" sh -c 'pkill -x burrow || true'
podman exec -d "$C" sh -c "cd /src && $RUN_ENV dbus-run-session -- ./target-container/$PROFILE/burrow $* > /src/shots/$NAME.log 2>&1"
podman exec "$C" sh -c "export DISPLAY=:99
W=\$(timeout 40 xdotool search --sync --onlyvisible --name '^Burrow$' | head -1); [ -n \"\$W\" ] || { echo 'no window' >&2; exit 1; }
timeout 2 tail -f /dev/null || true
if pgrep -x burrow >/dev/null; then timeout 10 import -window \$W /src/shots/$NAME.png; else echo CRASHED >&2; cat /src/shots/$NAME.log >&2; exit 1; fi"
podman exec "$C" sh -c 'pkill -x burrow || true'
echo "shots/$NAME.png"
```

`tools/xvfb/drive.sh`:
```sh
#!/bin/sh
# Open a note in the container, drive it with xdotool, then screenshot.
# Usage: tools/xvfb/drive.sh NAME "ACTION; ACTION; ..." FILE-AND-OPTIONS...
# Actions: click X,Y | type TEXT | key KEYS... | wait SECONDS
#   e.g. tools/xvfb/drive.sh title "click 300,110; type XYZ; key Tab; type QQ" \
#          --dev-open docs/spike/home-server.md
# Keys arrive only because the window is given X input focus first
# (`xdotool windowfocus`); there is no window manager in the container.
. "$(dirname "$0")/common.sh"
NAME=$1; ACTIONS=$2; shift 2
up
build
podman exec "$C" sh -c 'pkill -x burrow || true'
podman exec -d "$C" sh -c "cd /src && $RUN_ENV BURROW_TRACE=1 dbus-run-session -- ./target-container/debug/burrow $* > /src/shots/$NAME.log 2>&1"
podman exec -e ACTIONS="$ACTIONS" -e NAME="$NAME" "$C" sh -c '
export DISPLAY=:99
W=$(timeout 40 xdotool search --sync --onlyvisible --name "^Burrow\$" | head -1); [ -n "$W" ] || exit 1
xdotool windowfocus --sync "$W"
timeout 1.5 tail -f /dev/null || true
echo "$ACTIONS" | tr ";" "\n" | while read -r verb rest; do
  case "$verb" in
    click) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 1 ;;
    type) xdotool type --delay 40 "$rest" ;;
    key) xdotool key --delay 40 $rest ;;
    wait) timeout "$rest" tail -f /dev/null || true ;;
    "") ;;
    *) echo "unknown action $verb" >&2; exit 1 ;;
  esac
  timeout 0.4 tail -f /dev/null || true
done
timeout 1 tail -f /dev/null || true
if pgrep -x burrow >/dev/null; then timeout 10 import -window "$W" "/src/shots/$NAME.png"
else echo CRASHED >&2; cat "/src/shots/$NAME.log" >&2; exit 1; fi'
podman exec "$C" sh -c 'pkill -x burrow || true'
echo "shots/$NAME.png"
```

`tools/xvfb/down.sh`:
```sh
#!/bin/sh
# Remove the Xvfb container (the next script run recreates it).
. "$(dirname "$0")/common.sh"
podman rm -f "$C" >/dev/null 2>&1 || true
```

Then run `chmod +x tools/xvfb/*.sh`, and set `.gitignore` to:
```
/target
/target-container
/shots
*.swp
```

- [x] **Step 7: Run the spike under Xvfb**

Make a long note, then run the probe on it:

```bash
mkdir -p shots && for i in 1 2 3 4 5 6; do cat docs/spike/home-server.md; done > shots/long.md
tools/xvfb/shot.sh spike --dev-open shots/long.md --header-spike
grep '^spike' shots/spike.log
```
Expected (the first run builds the debug binary in the container, which takes
a few minutes):
```
spike tab order: title -> property -> body
spike title text: long typed
spike popover shown: true
spike view top margin: 150
spike scroll drift px: [0, 0, 0, 0, 0]
```
Look at `shots/spike.png`. The title and the "Due" row should sit above the
text, the full width of the text column, with a separator under them.

- [x] **Step 8: Check real typing and Tab with xdotool**

```bash
tools/xvfb/drive.sh keys "click 300,110; type XYZ; key Tab; type QQ" --dev-open docs/spike/home-server.md
```
Expected: in `shots/keys.png` the title reads `home-serverXYZ` and the first
body line starts with `QQ---`. Tab moved focus from the title into the body,
and the keys arrived.

- [x] **Step 9: Show Ben, then record the outcome**

Ask Ben to scroll a long note with the header himself (the `--dev-open`
command is in Task 21's checklist). If scrolling feels wrong to him, switch to
the fallback instead: put the header in a `gtk::Box` above the
`ScrolledWindow`, set the top margin to 28, and change the §20 entry to say
the fallback was taken.

Add under §20's decision log, in a new group after "Decided after milestone 1":
```markdown
**Decided in milestone 2 (editor):**
- **The note header spike passed (ED-24).** The header is an overlay child of
  a `GtkOverlay` that wraps the editor's `ScrolledWindow`, placed through
  `get-child-position` at the vertical adjustment's offset; the view reserves
  its height as top margin. Tab from the last header field moves to the body
  through a `focus()` override, because GTK sorts Tab order by position.
```

- [x] **Step 10: Commit**

```bash
git add .gitignore tools/xvfb crates/burrow docs/superpowers/specs/2026-11-08-burrow-v1-design.md
git commit -m "feat(editor): note header over the scrolled editor, Xvfb tools (ED-24, TEST-04)"
```

### Task 2: Caret and selection semantics (ED-03, §6.1 G6)

**Resolves** the milestone 1 finding "`Range::touches` and `overlaps`
semantics at line edges and for triple-click selections". There were three
defects:
- `touches` used ±1 *byte*, so a multi-byte character beside an element (`é**b**`)
  didn't reveal it.
- `overlaps` counted edges that only meet. A triple-click selection, which
  ends at (n + 1, 0), revealed the element starting the next line.
- An empty selection counted as overlapping.

`touches` now takes a `Caret`: the cursor plus the whole characters either
side of it on its own line. `overlaps` now needs a shared character.

**Verification:** unit-tested (all burrow-core tests pass).

**Files:**
- Modify: `crates/burrow-core/src/markdown/pos.rs`,
  `crates/burrow-core/src/markdown/mod.rs`
- Test: `crates/burrow-core/src/markdown/pos_tests.rs`,
  `crates/burrow-core/tests/markdown.rs`

**Interfaces:**
- Produces:
  - `pub struct Caret { pub at: Pos, pub before: Pos, pub after: Pos }`, with
    `Caret::new(at: Pos, line: &str) -> Caret`. `line` is the cursor line's
    text without its line break.
  - `Range::contains_inclusive(Pos) -> bool`
  - `Range::touches(Caret) -> bool` (changed: it used to take `Pos`)
  - `Range::overlaps(Pos, Pos) -> bool` (changed: it now needs a shared
    character)
  - `burrow_core::markdown::Caret` is re-exported.

- [x] **Step 1: Write the failing tests**

Append to `crates/burrow-core/src/markdown/pos_tests.rs`, and update the two
callers in `tests/markdown.rs`:
```diff
--- a/crates/burrow-core/src/markdown/pos_tests.rs
+++ b/crates/burrow-core/src/markdown/pos_tests.rs
@@ -56,3 +56,62 @@ fn overlaps_works_in_either_direction() {
     assert!(r.overlaps(Pos::new(0, 12), Pos::new(0, 8)));
     assert!(!r.overlaps(Pos::new(0, 11), Pos::new(0, 20)));
 }
+
+#[test]
+fn overlaps_needs_a_shared_character() {
+    let r = Range::new(Pos::new(1, 0), Pos::new(1, 4));
+    // Triple-click on line 0 selects (0,0)..(1,0): it only meets line 1.
+    assert!(!r.overlaps(Pos::new(0, 0), Pos::new(1, 0)));
+    assert!(!r.overlaps(Pos::new(1, 4), Pos::new(2, 0)));
+    assert!(r.overlaps(Pos::new(0, 0), Pos::new(1, 1)));
+    assert!(r.overlaps(Pos::new(1, 3), Pos::new(1, 9)));
+    // A selection inside the range, and one covering it.
+    assert!(r.overlaps(Pos::new(1, 1), Pos::new(1, 2)));
+    assert!(r.overlaps(Pos::new(0, 0), Pos::new(9, 0)));
+    // An empty selection is a caret, not a selection.
+    assert!(!r.overlaps(Pos::new(1, 2), Pos::new(1, 2)));
+}
+
+#[test]
+fn caret_neighbours_are_whole_characters_on_the_same_line() {
+    let c = Caret::new(Pos::new(3, 2), "é**b**");
+    assert_eq!(c.before, Pos::new(3, 0));
+    assert_eq!(c.after, Pos::new(3, 3));
+    let start = Caret::new(Pos::new(3, 0), "ab");
+    assert_eq!(
+        (start.before, start.after),
+        (Pos::new(3, 0), Pos::new(3, 1))
+    );
+    let end = Caret::new(Pos::new(3, 2), "ab");
+    assert_eq!((end.before, end.after), (Pos::new(3, 1), Pos::new(3, 2)));
+    // Past the end, or inside a character, clamps back to a boundary.
+    assert_eq!(Caret::new(Pos::new(0, 9), "ab").at, Pos::new(0, 2));
+    assert_eq!(Caret::new(Pos::new(0, 1), "é").at, Pos::new(0, 0));
+}
+
+#[test]
+fn touches_reaches_one_character_either_side() {
+    let line = "日**b**日x";
+    // `**b**` is bytes 3..8; the CJK characters are 3 bytes each.
+    let r = Range::new(Pos::new(0, 3), Pos::new(0, 8));
+    assert!(
+        r.touches(Caret::new(Pos::new(0, 0), line)),
+        "one character before"
+    );
+    assert!(
+        r.touches(Caret::new(Pos::new(0, 11), line)),
+        "one character after"
+    );
+    assert!(!r.touches(Caret::new(Pos::new(0, 12), line)));
+}
+
+#[test]
+fn touches_never_crosses_a_line_break() {
+    // A range ending at the start of the next line (a whole-line marker)
+    // reaches one character into that line, and no further.
+    let r = Range::new(Pos::new(0, 0), Pos::new(1, 0));
+    assert!(r.touches(Caret::new(Pos::new(1, 1), "abc")));
+    assert!(!r.touches(Caret::new(Pos::new(1, 2), "abc")));
+    let heading = Range::new(Pos::new(2, 0), Pos::new(2, 4));
+    assert!(!heading.touches(Caret::new(Pos::new(1, 3), "abc")));
+}
```
```diff
--- a/crates/burrow-core/tests/markdown.rs
+++ b/crates/burrow-core/tests/markdown.rs
@@ -418,12 +418,13 @@ fn crlf_text_parses_with_the_same_positions() {
 }
 
 #[test]
-fn touches_has_one_position_of_slack() {
+fn touches_has_one_character_of_slack() {
+    let line = "0123456789abcdef";
     let r = Range::new(Pos::new(0, 5), Pos::new(0, 10));
-    assert!(r.touches(Pos::new(0, 4)));
-    assert!(r.touches(Pos::new(0, 11)));
-    assert!(!r.touches(Pos::new(0, 3)));
-    assert!(!r.touches(Pos::new(0, 12)));
+    assert!(r.touches(Caret::new(Pos::new(0, 4), line)));
+    assert!(r.touches(Caret::new(Pos::new(0, 11), line)));
+    assert!(!r.touches(Caret::new(Pos::new(0, 3), line)));
+    assert!(!r.touches(Caret::new(Pos::new(0, 12), line)));
 }
 
 // ---- Positions follow GTK's line breaking (spec ED-02) ----
@@ -465,10 +466,10 @@ fn list_item_reveals_only_around_its_marker() {
     let e = find(&parse(s), ElementKind::ListItem).clone();
     assert_eq!(e.range, Range::new(Pos::new(0, 0), Pos::new(0, 1)));
     assert!(
-        e.range.touches(Pos::new(0, 2)),
+        e.range.touches(Caret::new(Pos::new(0, 2), s)),
         "cursor at the start of the text reveals the marker"
     );
-    assert!(!e.range.touches(Pos::new(0, 5)));
+    assert!(!e.range.touches(Caret::new(Pos::new(0, 5), s)));
 }
 
 // ---- Fix round 1 ----
```

Run: `cargo test -p burrow-core`
Expected: FAIL to compile (`Caret` not found).

- [x] **Step 2: Implement `Caret`, `touches` and `overlaps`**

In `crates/burrow-core/src/markdown/pos.rs`, replace `touches` and
`overlaps`, and add `Caret` above `BOM`:
```diff
--- a/crates/burrow-core/src/markdown/pos.rs
+++ b/crates/burrow-core/src/markdown/pos.rs
@@ -33,21 +33,30 @@ impl Range {
         Self { start, end }
     }
 
-    /// True when a collapsed cursor at `p` should activate this element:
-    /// anywhere inside it, or one position either side (spec ED-03; GTK skips
-    /// invisible text, so the element must reveal *before* the cursor would
-    /// jump over its markers).
-    pub fn touches(&self, p: Pos) -> bool {
-        let before = Pos::new(self.start.line, self.start.col - 1);
-        let after = Pos::new(self.end.line, self.end.col + 1);
-        before <= p && p <= after
-    }
-
-    /// True when the selection between `a` and `b` (either order) overlaps
-    /// this range, ends included.
+    /// True when `p` is inside the range or on either edge of it.
+    pub fn contains_inclusive(&self, p: Pos) -> bool {
+        self.start <= p && p <= self.end
+    }
+
+    /// True when a collapsed cursor should activate this element: the cursor,
+    /// or the character position either side of it on its line, is inside the
+    /// range or on its edge (spec ED-03; GTK skips invisible text, so the
+    /// element must reveal *before* the cursor would jump over its markers,
+    /// §6.1 G6). Neighbours are whole characters, never bytes, and never on
+    /// another line.
+    pub fn touches(&self, c: Caret) -> bool {
+        self.contains_inclusive(c.before)
+            || self.contains_inclusive(c.at)
+            || self.contains_inclusive(c.after)
+    }
+
+    /// True when the selection between `a` and `b` (either order) shares at
+    /// least one character with this range. Edges that only meet don't count,
+    /// so a triple-click selection that ends at (n + 1, 0) doesn't reveal the
+    /// next line (§6.1 G6). An empty selection overlaps nothing.
     pub fn overlaps(&self, a: Pos, b: Pos) -> bool {
         let (a, b) = if a <= b { (a, b) } else { (b, a) };
-        a <= self.end && self.start <= b
+        a < b && a < self.end && self.start < b
     }
 
     pub fn is_empty(&self) -> bool {
@@ -55,6 +64,41 @@ impl Range {
     }
 }
 
+/// A collapsed cursor, with the character positions either side of it on
+/// its own line (equal to `at` at the start or end of the line).
+#[derive(Clone, Copy, Debug, PartialEq, Eq)]
+pub struct Caret {
+    pub at: Pos,
+    pub before: Pos,
+    pub after: Pos,
+}
+
+impl Caret {
+    /// The caret at `at`, given the text of its line (without the line
+    /// break). A column past the end or inside a character is clamped back
+    /// to the nearest character boundary.
+    pub fn new(at: Pos, line: &str) -> Self {
+        let mut col = (at.col.max(0) as usize).min(line.len());
+        while !line.is_char_boundary(col) {
+            col -= 1;
+        }
+        let before = line[..col]
+            .chars()
+            .next_back()
+            .map_or(col, |c| col - c.len_utf8());
+        let after = line[col..]
+            .chars()
+            .next()
+            .map_or(col, |c| col + c.len_utf8());
+        let p = |c: usize| Pos::new(at.line, c as i32);
+        Self {
+            at: p(col),
+            before: p(before),
+            after: p(after),
+        }
+    }
+}
+
 pub(crate) const BOM: &str = "\u{feff}";
 const PARAGRAPH_SEPARATOR: &str = "\u{2029}";
 
```
In `crates/burrow-core/src/markdown/mod.rs`:
```diff
--- a/crates/burrow-core/src/markdown/mod.rs
+++ b/crates/burrow-core/src/markdown/mod.rs
@@ -6,7 +6,7 @@ mod pos;
 
 pub use model::*;
 pub use parse::parse;
-pub use pos::{Pos, Range};
+pub use pos::{Caret, Pos, Range};
 
 pub(crate) use parse::front_matter_close;
 pub(crate) use pos::{BOM, Src};
```

- [x] **Step 3: Run the tests**

Run: `cargo test -p burrow-core && cargo clippy --workspace --all-targets -- -D warnings`
Expected: all pass (lib 11, fs 14, markdown 51, properties 3, title 24).

- [x] **Step 4: Commit**

```bash
git add crates/burrow-core
git commit -m "fix(core): caret touches whole characters, selections need a shared character (ED-03, G6)"
```

### Task 3: Model identity, parent links and remote images (ED-03, ED-11, PERF-01)

**Resolves** three milestone 1 findings:
- "derive `Eq` and `Hash` on model types for diffing (PERF-01)": every model
  type is now `Eq + Hash`, and Task 7 hashes them per line.
- "`Element` has no parent link for ED-03's ancestor rule": `Element::parent`
  is the nearest enclosing element. Parents always come before their
  children, because comrak's `descendants()` is pre-order.
- "remote images need an explicit `ImageSource` variant (ED-11)":
  `![a](http(s)://…)` is now `ImageSource::Remote`.

**Verification:** unit-tested.

**Files:**
- Modify: `crates/burrow-core/src/markdown/model.rs`,
  `crates/burrow-core/src/markdown/parse.rs`
- Test: `crates/burrow-core/tests/markdown.rs`,
  `crates/burrow-core/tests/markdown_props.rs`

**Interfaces:**
- Produces:
  - `Element { kind, range, markers, never_reveal, parent: Option<usize> }`
  - `ImageSource::{Path(String), Remote(String), Embed(String)}`
  - `Model` and every type in it derive `PartialEq, Eq, Hash`
    (`ElementKind`, `SizeHint`, `BlockKind`, `PillKind`, `LinkKind` gain
    `Hash` too).
- Consumes: nothing new.

- [x] **Step 1: Write the failing tests**

Append to `crates/burrow-core/tests/markdown.rs`, and add the parent-order
check to the property test's `check`:
```diff
--- a/crates/burrow-core/tests/markdown.rs
+++ b/crates/burrow-core/tests/markdown.rs
@@ -698,3 +698,80 @@ fn two_images_on_one_line_stay_inline() {
     let m = parse("![a](x.png) ![b](y.png)");
     assert!(m.widgets.is_empty());
 }
+
+// ---- Milestone 2: parents, remote images, hashing ----
+
+#[test]
+fn bold_in_a_link_in_a_callout_has_both_as_ancestors() {
+    let s = "> [!tip] T\n> see [**b**](u)";
+    let m = parse(s);
+    let bold = m
+        .elements
+        .iter()
+        .position(|e| e.kind == ElementKind::Inline)
+        .unwrap();
+    let link = m.elements[bold].parent.expect("bold has a parent");
+    assert_eq!(m.elements[link].kind, ElementKind::Link);
+    let callout = m.elements[link].parent.expect("link has a parent");
+    assert_eq!(m.elements[callout].kind, ElementKind::Callout);
+    assert_eq!(m.elements[callout].parent, None);
+}
+
+#[test]
+fn inline_in_a_list_item_points_at_the_item() {
+    let m = parse("- a **b**");
+    let bold = find(&m, ElementKind::Inline);
+    let item = bold.parent.expect("parent");
+    assert_eq!(m.elements[item].kind, ElementKind::ListItem);
+}
+
+#[test]
+fn top_level_elements_and_front_matter_have_no_parent() {
+    let m = parse("---\na: b\n---\n# H **x**\n\n**y**");
+    assert_eq!(find(&m, ElementKind::FrontMatter).parent, None);
+    assert_eq!(find(&m, ElementKind::Heading).parent, None);
+    let inlines: Vec<_> = m
+        .elements
+        .iter()
+        .filter(|e| e.kind == ElementKind::Inline)
+        .collect();
+    assert_eq!(
+        inlines[0].parent.map(|p| m.elements[p].kind),
+        Some(ElementKind::Heading)
+    );
+    assert_eq!(inlines[1].parent, None);
+}
+
+#[test]
+fn web_images_are_remote() {
+    let m = parse("![a](https://example.com/x.png)\n\n![b](HTTP://e.com/y.png)\n\n![c](local.png)");
+    let sources: Vec<_> = m
+        .widgets
+        .iter()
+        .filter_map(|w| match w {
+            Widget::Image { source, .. } => Some(source.clone()),
+            _ => None,
+        })
+        .collect();
+    assert_eq!(
+        sources,
+        [
+            ImageSource::Remote("https://example.com/x.png".into()),
+            ImageSource::Remote("HTTP://e.com/y.png".into()),
+            ImageSource::Path("local.png".into()),
+        ]
+    );
+}
+
+#[test]
+fn models_hash_and_compare_by_value() {
+    use std::collections::HashSet;
+    let a = parse("# H\n\n- [ ] t **b** #tag\n\n|a|\n|-|\n|1|");
+    let set: HashSet<Model> = [
+        a.clone(),
+        parse("# H\n\n- [ ] t **b** #tag\n\n|a|\n|-|\n|1|"),
+    ]
+    .into();
+    assert_eq!(set.len(), 1);
+    assert_ne!(a, parse("# H2"));
+}
```
```diff
--- a/crates/burrow-core/tests/markdown_props.rs
+++ b/crates/burrow-core/tests/markdown_props.rs
@@ -54,7 +54,10 @@ fn check(text: &str) {
     for (_, r) in &m.styles {
         check_range(text, *r, "style");
     }
-    for e in &m.elements {
+    for (i, e) in m.elements.iter().enumerate() {
+        if let Some(p) = e.parent {
+            assert!(p < i, "parent {p} of element {i} isn't earlier in {text:?}");
+        }
         check_range(text, e.range, "element");
         for mk in &e.markers {
             check_range(text, *mk, "marker");
```

Run: `cargo test -p burrow-core`
Expected: FAIL to compile (no field `parent`, no variant `Remote`, `Model`
isn't `Hash`).

- [x] **Step 2: Derive, and add the fields**

`crates/burrow-core/src/markdown/model.rs`:
```diff
--- a/crates/burrow-core/src/markdown/model.rs
+++ b/crates/burrow-core/src/markdown/model.rs
@@ -48,7 +48,7 @@ pub enum Style {
     FrontMatter,
 }
 
-#[derive(Clone, Copy, Debug, PartialEq, Eq)]
+#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
 pub enum ElementKind {
     Heading,
     Inline,
@@ -66,31 +66,37 @@ pub enum ElementKind {
 }
 
 /// Something whose syntax `markers` hide unless it is active (spec ED-03).
-#[derive(Clone, Debug, PartialEq)]
+#[derive(Clone, Debug, PartialEq, Eq, Hash)]
 pub struct Element {
     pub kind: ElementKind,
     pub range: Range,
     pub markers: Vec<Range>,
     /// Front matter is never revealed by the cursor (spec ED-05).
     pub never_reveal: bool,
+    /// The nearest enclosing element, as an index into `Model::elements`
+    /// (always smaller than this element's own index). ED-03: an active
+    /// element's ancestors are active too.
+    pub parent: Option<usize>,
 }
 
-#[derive(Clone, Debug, PartialEq)]
+#[derive(Clone, Debug, PartialEq, Eq, Hash)]
 pub enum ImageSource {
     /// `![alt](path)`: path as written (may be URL-encoded).
     Path(String),
+    /// `![alt](http(s)://…)`: never fetched, for privacy (spec ED-11).
+    Remote(String),
     /// `![[name.png]]`: resolved by filename (spec ED-11).
     Embed(String),
 }
 
 /// Obsidian size hint: `|300` or `|300x200`.
-#[derive(Clone, Copy, Debug, PartialEq, Eq)]
+#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
 pub struct SizeHint {
     pub width: u32,
     pub height: Option<u32>,
 }
 
-#[derive(Clone, Debug, PartialEq)]
+#[derive(Clone, Debug, PartialEq, Eq, Hash)]
 pub enum Widget {
     Task {
         element: usize,
@@ -125,20 +131,20 @@ impl Widget {
     }
 }
 
-#[derive(Clone, Copy, Debug, PartialEq, Eq)]
+#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
 pub enum BlockKind {
     Quote,
     Callout(CalloutKind),
     Code,
 }
 
-#[derive(Clone, Copy, Debug, PartialEq, Eq)]
+#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
 pub enum PillKind {
     Tag,
     Code,
 }
 
-#[derive(Clone, Debug, PartialEq)]
+#[derive(Clone, Debug, PartialEq, Eq, Hash)]
 pub enum Deco {
     /// Rounded box behind lines `first..=last`.
     Block {
@@ -156,7 +162,7 @@ pub enum Deco {
     CodeLang { line: i32, lang: String },
 }
 
-#[derive(Clone, Copy, Debug, PartialEq, Eq)]
+#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
 pub enum LinkKind {
     Wiki,
     Markdown,
@@ -164,7 +170,7 @@ pub enum LinkKind {
 }
 
 /// A link found in the note, for the index and for clicks (spec §8).
-#[derive(Clone, Debug, PartialEq)]
+#[derive(Clone, Debug, PartialEq, Eq, Hash)]
 pub struct LinkRef {
     pub kind: LinkKind,
     pub range: Range,
@@ -174,14 +180,16 @@ pub struct LinkRef {
     pub alias: Option<String>,
 }
 
-#[derive(Clone, Debug, PartialEq)]
+#[derive(Clone, Debug, PartialEq, Eq, Hash)]
 pub struct TagRef {
     pub range: Range,
     /// Without the leading `#`.
     pub name: String,
 }
 
-#[derive(Clone, Debug, Default, PartialEq)]
+/// Every model type is `Eq + Hash`, so the editor can diff models line by
+/// line (PERF-01).
+#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
 pub struct Model {
     pub styles: Vec<(Style, Range)>,
     pub elements: Vec<Element>,
```

- [x] **Step 3: Record parents and remote images in the parser**

`crates/burrow-core/src/markdown/parse.rs`. `element()` takes the parent;
`parse` remembers which node produced which element; and `visit` passes the
parent through:
```diff
--- a/crates/burrow-core/src/markdown/parse.rs
+++ b/crates/burrow-core/src/markdown/parse.rs
@@ -5,6 +5,7 @@ use super::pos::{Pos, Range, Src};
 use comrak::nodes::{AstNode, ListType, NodeValue};
 use comrak::{Arena, Options, parse_document};
 use regex::Regex;
+use std::collections::HashMap;
 use std::sync::LazyLock;
 
 static TASK_RE: LazyLock<Regex> =
@@ -43,8 +44,19 @@ pub fn parse(text: &str) -> Model {
 
     let arena = Arena::new();
     let root = parse_document(&arena, src.comrak_input(), &options());
+    // The element each AST node produced, keyed by node address, so every
+    // element can point at its nearest enclosing element (ED-03).
+    let mut owners: HashMap<*const AstNode, usize> = HashMap::new();
     for node in root.descendants() {
-        visit(node, &src, &mut m, &mut no_tags);
+        let parent = node
+            .ancestors()
+            .skip(1)
+            .find_map(|a| owners.get(&std::ptr::from_ref(a)).copied());
+        let before = m.elements.len();
+        visit(node, &src, &mut m, &mut no_tags, parent);
+        if m.elements.len() > before {
+            owners.insert(std::ptr::from_ref(node), before);
+        }
     }
     tags(&src, &mut m, &no_tags);
     m
@@ -77,6 +89,7 @@ fn front_matter(src: &Src, m: &mut Model, no_tags: &mut Vec<Range>) {
         range: r,
         markers: vec![r],
         never_reveal: true,
+        parent: None,
     });
     m.front_matter = Some(r);
     no_tags.push(r);
@@ -87,6 +100,7 @@ fn front_matter(src: &Src, m: &mut Model, no_tags: &mut Vec<Range>) {
 fn element(
     src: &Src,
     m: &mut Model,
+    parent: Option<usize>,
     kind: ElementKind,
     range: Range,
     markers: Vec<Range>,
@@ -99,6 +113,7 @@ fn element(
         range,
         markers,
         never_reveal: false,
+        parent,
     });
     Some(m.elements.len() - 1)
 }
@@ -154,7 +169,13 @@ fn standalone_image<'a>(node: &'a AstNode<'a>, src: &Src, r: Range) -> bool {
     })
 }
 
-fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<Range>) {
+fn visit<'a>(
+    node: &'a AstNode<'a>,
+    src: &Src,
+    m: &mut Model,
+    no_tags: &mut Vec<Range>,
+    parent: Option<usize>,
+) {
     let ast = node.data.borrow();
     let r = src.range(ast.sourcepos);
     if !src.valid(r) {
@@ -184,7 +205,7 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
                 ));
             }
             m.styles.push((Style::Heading(h.level), whole));
-            let _ = element(src, m, ElementKind::Heading, whole, markers);
+            let _ = element(src, m, parent, ElementKind::Heading, whole, markers);
         }
         NodeValue::Strong | NodeValue::Emph | NodeValue::Strikethrough | NodeValue::Highlight => {
             let (style, n) = match &ast.value {
@@ -200,7 +221,7 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
                 }
             };
             m.styles.push((style, r));
-            let _ = element(src, m, ElementKind::Inline, r, delimited(r, n));
+            let _ = element(src, m, parent, ElementKind::Inline, r, delimited(r, n));
         }
         NodeValue::Code(c) => {
             m.styles.push((Style::InlineCode, r));
@@ -211,6 +232,7 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
             let _ = element(
                 src,
                 m,
+                parent,
                 ElementKind::Inline,
                 r,
                 delimited(r, c.num_backticks as i32),
@@ -233,7 +255,7 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
                     Range::new(r.start, Pos::new(r.start.line, r.start.col + 1)),
                     Range::new(text_end, r.end),
                 ];
-                let _ = element(src, m, ElementKind::Link, r, markers);
+                let _ = element(src, m, parent, ElementKind::Link, r, markers);
                 m.links.push(LinkRef {
                     kind: LinkKind::Markdown,
                     range: r,
@@ -284,7 +306,8 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
                 if is_image_name(&target) {
                     let size = alias.as_deref().and_then(|a| size_hint(&format!("|{a}")));
                     let standalone = standalone_image(node, src, r);
-                    if standalone && let Some(el) = element(src, m, ElementKind::Image, r, vec![r])
+                    if standalone
+                        && let Some(el) = element(src, m, parent, ElementKind::Image, r, vec![r])
                     {
                         m.widgets.push(Widget::Image {
                             element: el,
@@ -309,7 +332,7 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
                 Range::new(r.start, Pos::new(r.start.line, open_end)),
                 Range::new(Pos::new(r.end.line, r.end.col - 2), r.end),
             ];
-            let _ = element(src, m, ElementKind::WikiLink, r, markers);
+            let _ = element(src, m, parent, ElementKind::WikiLink, r, markers);
             m.links.push(LinkRef {
                 kind: LinkKind::Wiki,
                 range: r,
@@ -327,13 +350,20 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
                     .and_then(|s| s.split_once("]("))
                     .map(|(a, _)| a)
                     .unwrap_or("");
-                let Some(el) = element(src, m, ElementKind::Image, r, vec![r]) else {
+                let Some(el) = element(src, m, parent, ElementKind::Image, r, vec![r]) else {
                     return;
                 };
+                let url = link.url.clone();
+                let lower = url.to_ascii_lowercase();
+                let source = if lower.starts_with("http://") || lower.starts_with("https://") {
+                    ImageSource::Remote(url)
+                } else {
+                    ImageSource::Path(url)
+                };
                 m.widgets.push(Widget::Image {
                     element: el,
                     line: r.start.line,
-                    source: ImageSource::Path(link.url.clone()),
+                    source,
                     size: size_hint(alt),
                 });
             } else {
@@ -381,7 +411,7 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
                 first,
                 last,
             });
-            let _ = element(src, m, kind, whole, markers);
+            let _ = element(src, m, parent, kind, whole, markers);
         }
         NodeValue::CodeBlock(cb) => {
             let (first, last) = (r.start.line, r.end.line);
@@ -429,7 +459,7 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
                     lang: lang.to_string(),
                 });
             }
-            let _ = element(src, m, ElementKind::CodeBlock, whole, markers);
+            let _ = element(src, m, parent, ElementKind::CodeBlock, whole, markers);
         }
         NodeValue::Item(list) => {
             let l = r.start.line;
@@ -446,7 +476,7 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
                         at: marker.start,
                         depth: list_depth(node),
                     });
-                    let _ = element(src, m, ElementKind::ListItem, bullet, vec![bullet]);
+                    let _ = element(src, m, parent, ElementKind::ListItem, bullet, vec![bullet]);
                 }
                 ListType::Ordered => {
                     m.styles.push((Style::ListMarker, marker));
@@ -464,7 +494,8 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
                 );
                 let sym = c.get(1).unwrap();
                 let checked = sym.as_str() != " ";
-                let Some(el) = element(src, m, ElementKind::Task, marker, vec![marker]) else {
+                let Some(el) = element(src, m, parent, ElementKind::Task, marker, vec![marker])
+                else {
                     return;
                 };
                 if checked {
@@ -488,6 +519,7 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
             let _ = element(
                 src,
                 m,
+                parent,
                 ElementKind::Rule,
                 src.text_range(l),
                 vec![src.text_range(l)],
@@ -505,7 +537,7 @@ fn visit<'a>(node: &'a AstNode<'a>, src: &Src, m: &mut Model, no_tags: &mut Vec<
             // grid's space (spec §6.1 G7).
             let mut markers: Vec<Range> = (first..last).map(|l| src.whole_line(l)).collect();
             markers.push(src.text_range(last));
-            let Some(el) = element(src, m, ElementKind::Table, whole, markers) else {
+            let Some(el) = element(src, m, parent, ElementKind::Table, whole, markers) else {
                 return;
             };
             m.widgets.push(Widget::Table {
```

- [x] **Step 4: Run the tests**

Run: `cargo test -p burrow-core && cargo clippy --workspace --all-targets -- -D warnings`
Expected: all pass (markdown now 56).

- [x] **Step 5: Commit**

```bash
git add crates/burrow-core
git commit -m "feat(core): element parents, remote image source, hashable model (ED-03, ED-11, PERF-01)"
```

### Task 4: Markers inside containers (ED-03, ED-07)

**Resolves** two milestone 1 findings:
- "nested quote, quote-in-list and heading-in-quote markers". The block
  quote and heading arms assumed their syntax starts at column 0:
  - in `> > x`, the inner quote hid the outer `> ` again, and its own `>`
    stayed visible
  - in `- > x`, the first line's `>` was never found
  - in `> # H`, the hashes weren't hidden at all.
- "tables inside callouts get a spurious `>` column".

Each now reads its line from the node's own start column. A new helper,
`tail`, clamps that column to the line and to a character boundary.

**Verification:** unit-tested. The four new tests failed against Task 3's
parser and pass with this change.

**Files:**
- Modify: `crates/burrow-core/src/markdown/parse.rs`
- Test: `crates/burrow-core/tests/markdown.rs`

**Interfaces:**
- Produces: no API change. The model's marker positions change for nested
  containers, and a heading's style range now starts at the heading's own
  column.

- [x] **Step 1: Write the failing tests**

Append to `crates/burrow-core/tests/markdown.rs`:
```diff
--- a/crates/burrow-core/tests/markdown.rs
+++ b/crates/burrow-core/tests/markdown.rs
@@ -775,3 +775,73 @@ fn models_hash_and_compare_by_value() {
     assert_eq!(set.len(), 1);
     assert_ne!(a, parse("# H2"));
 }
+
+// ---- Milestone 2: markers inside containers ----
+
+fn all(m: &Model, kind: ElementKind) -> Vec<&Element> {
+    m.elements.iter().filter(|e| e.kind == kind).collect()
+}
+
+#[test]
+fn nested_quote_hides_its_own_marker() {
+    let s = "> > nested\n> > two";
+    let m = parse(s);
+    let quotes = all(&m, ElementKind::Quote);
+    assert_eq!(markers(s, quotes[0]), ["> ", "> "]);
+    assert_eq!(
+        quotes[1].markers[0],
+        Range::new(Pos::new(0, 2), Pos::new(0, 4))
+    );
+    assert_eq!(
+        quotes[1].markers[1],
+        Range::new(Pos::new(1, 2), Pos::new(1, 4))
+    );
+}
+
+#[test]
+fn quote_in_a_list_item_hides_its_marker_on_every_line() {
+    let s = "- > quote\n  > more";
+    let m = parse(s);
+    let q = find(&m, ElementKind::Quote);
+    assert_eq!(
+        q.markers,
+        [
+            Range::new(Pos::new(0, 2), Pos::new(0, 4)),
+            Range::new(Pos::new(1, 2), Pos::new(1, 4)),
+        ]
+    );
+}
+
+#[test]
+fn heading_in_a_quote_hides_its_hashes() {
+    let s = "> # Heading";
+    let m = parse(s);
+    let h = find(&m, ElementKind::Heading);
+    assert_eq!(markers(s, h), ["# "]);
+    let style = m
+        .styles
+        .iter()
+        .find(|(st, _)| *st == Style::Heading(1))
+        .unwrap()
+        .1;
+    assert_eq!(
+        text_of(s, style),
+        "# Heading",
+        "the quote's `> ` isn't heading text"
+    );
+}
+
+#[test]
+fn table_in_a_callout_has_no_quote_column() {
+    let s = "> [!note] T\n> |a|b|\n> |-|-|\n> |1|2|";
+    let m = parse(s);
+    let rows = m
+        .widgets
+        .iter()
+        .find_map(|w| match w {
+            Widget::Table { rows, .. } => Some(rows.clone()),
+            _ => None,
+        })
+        .unwrap();
+    assert_eq!(rows, [["a", "b"], ["1", "2"]]);
+}
```

Run: `cargo test -p burrow-core --test markdown`
Expected: 4 failures: `nested_quote_hides_its_own_marker`,
`quote_in_a_list_item_hides_its_marker_on_every_line`,
`heading_in_a_quote_hides_its_hashes` and
`table_in_a_callout_has_no_quote_column`.

- [x] **Step 2: Read each container line from the node's column**

`crates/burrow-core/src/markdown/parse.rs`:
```diff
--- a/crates/burrow-core/src/markdown/parse.rs
+++ b/crates/burrow-core/src/markdown/parse.rs
@@ -185,15 +185,18 @@ fn visit<'a>(
         NodeValue::Heading(h) if !h.setext => {
             let l = r.start.line;
             let line = src.line(l);
-            let lead = line.len() - line.trim_start().len();
+            // Inside a quote or list, the heading starts after the
+            // container's prefix (`> # H`), not at column 0.
+            let (from, rest) = tail(src, l, r.start.col);
+            let lead = from + rest.len() - rest.trim_start().len();
             let hashes = line[lead..].bytes().take_while(|&b| b == b'#').count();
             let spaces = line[lead + hashes..]
                 .bytes()
                 .take_while(|&b| b == b' ' || b == b'\t')
                 .count();
-            let whole = src.text_range(l);
+            let whole = Range::new(Pos::new(l, from as i32), Pos::new(l, src.len(l)));
             let mut markers = vec![Range::new(
-                Pos::new(l, 0),
+                Pos::new(l, from as i32),
                 Pos::new(l, (lead + hashes + spaces) as i32),
             )];
             if let Some(c) = CLOSING_HASHES_RE.find(line)
@@ -376,22 +379,25 @@ fn visit<'a>(
             let mut markers = Vec::new();
             let mut callout = None;
             for l in first..=last {
-                let line = src.line(l);
+                // Each `>` sits at the quote's own column: after an outer
+                // `> ` for a nested quote, or after a list item's indent.
+                let (from, rest) = tail(src, l, r.start.col);
+                let at = |n: usize| Pos::new(l, (from + n) as i32);
                 if l == first
-                    && let Some(c) = CALLOUT_RE.captures(line)
+                    && let Some(c) = CALLOUT_RE.captures(rest)
                 {
                     let kind = CalloutKind::from_type(&c[2]);
                     callout = Some(kind);
-                    let end = c.get(0).unwrap().end() as i32;
-                    markers.push(Range::new(Pos::new(l, 0), Pos::new(l, end)));
+                    let end = c.get(0).unwrap().end();
+                    markers.push(Range::new(at(0), at(end)));
                     m.styles.push((
                         Style::CalloutTitle(kind),
-                        Range::new(Pos::new(l, end), Pos::new(l, src.len(l))),
+                        Range::new(at(end), Pos::new(l, src.len(l))),
                     ));
                     continue;
                 }
-                if let Some(q) = QUOTE_RE.find(line) {
-                    markers.push(Range::new(Pos::new(l, 0), Pos::new(l, q.end() as i32)));
+                if let Some(q) = QUOTE_RE.find(rest) {
+                    markers.push(Range::new(at(0), at(q.end())));
                 }
             }
             let whole = Range::new(Pos::new(first, 0), Pos::new(last, src.len(last)));
@@ -529,7 +535,8 @@ fn visit<'a>(
             let (first, last) = (r.start.line, r.end.line);
             let rows = (first..=last)
                 .filter(|&l| l != first + 1) // the delimiter row
-                .map(|l| src.line(l))
+                // Skip a container's prefix, such as a callout's `> `.
+                .map(|l| tail(src, l, r.start.col).1)
                 .map(split_row)
                 .collect();
             let whole = Range::new(Pos::new(first, 0), Pos::new(last, src.len(last)));
@@ -553,6 +560,18 @@ fn visit<'a>(
     }
 }
 
+/// Line `l` from byte `col` on, with `col` clamped to the line and moved
+/// back to a character boundary (a container's column only holds exactly on
+/// the line its node starts on).
+fn tail<'a>(src: &Src<'a>, l: i32, col: i32) -> (usize, &'a str) {
+    let line = src.line(l);
+    let mut from = (col.max(0) as usize).min(line.len());
+    while !line.is_char_boundary(from) {
+        from -= 1;
+    }
+    (from, &line[from..])
+}
+
 /// Width of a list marker plus the spaces after it, starting at `col`.
 fn marker_width(src: &Src, line: i32, col: i32) -> i32 {
     let rest = &src.line(line)[(col as usize).min(src.len(line) as usize)..];
```

- [x] **Step 3: Run the tests**

Run: `cargo test -p burrow-core && cargo clippy --workspace --all-targets -- -D warnings`
Expected: all pass (markdown 60).

- [x] **Step 4: Commit**

```bash
git add crates/burrow-core
git commit -m "fix(core): container-relative quote, heading and table markers (ED-03, ED-07)"
```

### Task 5: Setext headings and fence closing (ED-07)

**Resolves** two milestone 1 findings:
- "setext headings unstyled". `Title` over `=====` rendered as plain text
  with a visible underline.
- "fence close ignores fence length". In ```` ````\ncode\n``` ````, the
  shorter fence was treated as a closing one. Fences inside a quote
  (`> ```…`) were never treated as closed at all.

A setext heading now hides its underline, and the line break before it, so
the heading collapses to one line (§6.1 G7). Fences use comrak's own
`NodeCodeBlock::closed`.

**Verification:** unit-tested. The four new tests failed against Task 4's
parser.

**Files:**
- Modify: `crates/burrow-core/src/markdown/parse.rs`
- Test: `crates/burrow-core/tests/markdown.rs`

**Interfaces:**
- Produces: setext headings become `ElementKind::Heading` elements, with
  `range` running from the text start to the end of the underline. Their one
  marker runs from the end of the last text line to the end of the
  underline. There's also a `Style::Heading(level)` over the text lines.

- [x] **Step 1: Write the failing tests**

Append to `crates/burrow-core/tests/markdown.rs`:
```diff
--- a/crates/burrow-core/tests/markdown.rs
+++ b/crates/burrow-core/tests/markdown.rs
@@ -845,3 +845,41 @@ fn table_in_a_callout_has_no_quote_column() {
         .unwrap();
     assert_eq!(rows, [["a", "b"], ["1", "2"]]);
 }
+
+// ---- Milestone 2: setext headings and fences ----
+
+#[test]
+fn setext_heading_hides_its_underline_and_the_break_before_it() {
+    let s = "Title\n=====\n\npara";
+    let m = parse(s);
+    let h = find(&m, ElementKind::Heading);
+    assert_eq!(h.range, Range::new(Pos::new(0, 0), Pos::new(1, 5)));
+    assert_eq!(h.markers, [Range::new(Pos::new(0, 5), Pos::new(1, 5))]);
+    let (style, r) = m
+        .styles
+        .iter()
+        .find(|(st, _)| matches!(st, Style::Heading(_)))
+        .unwrap();
+    assert_eq!(*style, Style::Heading(1));
+    assert_eq!(text_of(s, *r), "Title");
+}
+
+#[test]
+fn setext_level_two_uses_dashes() {
+    let m = parse("Sub\n---");
+    assert!(m.styles.iter().any(|(st, _)| *st == Style::Heading(2)));
+}
+
+#[test]
+fn a_shorter_fence_inside_a_long_fence_doesnt_close_it() {
+    let s = "````\ncode\n```";
+    let e = find(&parse(s), ElementKind::CodeBlock).clone();
+    assert_eq!(markers(s, &e), ["````\n"], "only the opening fence hides");
+}
+
+#[test]
+fn fence_in_a_quote_closes_after_the_quote_marker() {
+    let s = "> ```sh\n> code\n> ```";
+    let e = find(&parse(s), ElementKind::CodeBlock).clone();
+    assert_eq!(e.markers.len(), 2, "both fence lines hide");
+}
```

Run: `cargo test -p burrow-core --test markdown`
Expected: 4 failures, the new tests.

- [x] **Step 2: Implement**

`crates/burrow-core/src/markdown/parse.rs`. The new `Heading` arm goes after
the ATX one (`if !h.setext`), so it only sees setext headings:
```diff
--- a/crates/burrow-core/src/markdown/parse.rs
+++ b/crates/burrow-core/src/markdown/parse.rs
@@ -210,6 +210,22 @@ fn visit<'a>(
             m.styles.push((Style::Heading(h.level), whole));
             let _ = element(src, m, parent, ElementKind::Heading, whole, markers);
         }
+        NodeValue::Heading(h) => {
+            // Setext: text lines, then an `===` or `---` underline. Hide the
+            // underline *and the line break before it*, so the two lines
+            // render as one (§6.1 G7: the underline's own newline stays).
+            let (first, last) = (r.start.line, r.end.line);
+            if last <= first {
+                return;
+            }
+            let text_end = Pos::new(last - 1, src.len(last - 1));
+            let start = Pos::new(first, tail(src, first, r.start.col).0 as i32);
+            m.styles
+                .push((Style::Heading(h.level), Range::new(start, text_end)));
+            let whole = Range::new(start, Pos::new(last, src.len(last)));
+            let underline = Range::new(text_end, whole.end);
+            let _ = element(src, m, parent, ElementKind::Heading, whole, vec![underline]);
+        }
         NodeValue::Strong | NodeValue::Emph | NodeValue::Strikethrough | NodeValue::Highlight => {
             let (style, n) = match &ast.value {
                 NodeValue::Strong => (Style::Strong, 2),
@@ -432,8 +448,9 @@ fn visit<'a>(
                 });
                 return;
             }
-            let fence = src.line(last).trim_start();
-            let closed = last > first && (fence.starts_with("```") || fence.starts_with("~~~"));
+            // comrak knows whether a closing fence (of the right character
+            // and at least the opening length) ended the block.
+            let closed = cb.closed && last > first;
             let mut markers = vec![src.whole_line(first)];
             if closed {
                 markers.push(src.whole_line(last));
```

- [x] **Step 3: Run the tests**

Run: `cargo test -p burrow-core && cargo clippy --workspace --all-targets -- -D warnings`
Expected: all pass (markdown 64).

- [x] **Step 4: Commit**

```bash
git add crates/burrow-core
git commit -m "fix(core): setext headings, fences close by comrak's rule (ED-07)"
```

### Task 6: The reveal set (ED-03)

The pure rule for which elements show their markers, so the editor only
applies it. The editor calls it on every cursor move (PERF-04 budget: under
1 ms).

**Verification:** unit-tested.

**Files:**
- Create: `crates/burrow-core/src/markdown/reveal.rs`
- Modify: `crates/burrow-core/src/markdown/mod.rs`
- Test: `crates/burrow-core/tests/reveal.rs`

**Interfaces:**
- Consumes: `Caret`, `Range::touches`, `Range::overlaps` (Task 2), and
  `Element::parent` (Task 3).
- Produces:
  - `pub enum Cursor { Caret(Caret), Selection(Pos, Pos) }`
  - `pub fn active_elements(model: &Model, cursor: Cursor) -> Vec<bool>`,
    with one flag per `model.elements` entry
  - both re-exported from `burrow_core::markdown`.

- [x] **Step 1: Write the failing tests**

`crates/burrow-core/tests/reveal.rs`:
```rust
//! The reveal rules (spec ED-03), from the model alone.

use burrow_core::markdown::*;

/// The text lines, split the way GTK splits them for these inputs.
fn caret(text: &str, line: i32, col: i32) -> Cursor {
    let l = text.split('\n').nth(line as usize).unwrap_or("");
    Cursor::Caret(Caret::new(Pos::new(line, col), l))
}

fn active_kinds(text: &str, cursor: Cursor) -> Vec<ElementKind> {
    let m = parse(text);
    let a = active_elements(&m, cursor);
    m.elements
        .iter()
        .zip(a)
        .filter(|(_, on)| *on)
        .map(|(e, _)| e.kind)
        .collect()
}

#[test]
fn bold_in_a_link_in_a_callout_reveals_all_three() {
    let s = "> [!tip] T\n> see [**bold**](u)";
    // Line 1: "> see [**bold**](u)"; the caret sits inside "bold".
    let kinds = active_kinds(s, caret(s, 1, 11));
    assert_eq!(
        kinds,
        [ElementKind::Callout, ElementKind::Link, ElementKind::Inline]
    );
}

#[test]
fn bold_in_a_list_item_doesnt_reveal_the_bullet() {
    let s = "- an **item**";
    assert_eq!(active_kinds(s, caret(s, 0, 9)), [ElementKind::Inline]);
}

#[test]
fn bold_in_a_task_doesnt_reveal_the_checkbox_marker() {
    let s = "- [ ] a **task**";
    assert_eq!(active_kinds(s, caret(s, 0, 11)), [ElementKind::Inline]);
}

#[test]
fn a_list_inside_a_quote_still_reveals_the_quote() {
    let s = "> - an **item**";
    assert_eq!(
        active_kinds(s, caret(s, 0, 11)),
        [ElementKind::Quote, ElementKind::Inline]
    );
}

#[test]
fn front_matter_never_reveals() {
    let s = "---\na: b\n---\nbody";
    assert!(active_kinds(s, caret(s, 1, 1)).is_empty());
    assert!(active_kinds(s, Cursor::Selection(Pos::new(0, 0), Pos::new(3, 4))).is_empty());
}

#[test]
fn several_elements_can_be_active_at_once() {
    let s = "**a**_b_";
    // The caret between them touches both.
    assert_eq!(
        active_kinds(s, caret(s, 0, 5)),
        [ElementKind::Inline, ElementKind::Inline]
    );
}

#[test]
fn a_selection_reveals_everything_it_shares_characters_with() {
    let s = "Backups go to the [[NAS]] every night.\n# Next";
    let sel = Cursor::Selection(Pos::new(0, 11), Pos::new(0, 31));
    assert_eq!(active_kinds(s, sel), [ElementKind::WikiLink]);
    // A triple-click selection of line 0 ends at (1, 0): the heading only
    // meets it, so it stays hidden (§6.1 G6).
    let triple = Cursor::Selection(Pos::new(0, 0), Pos::new(1, 0));
    assert_eq!(active_kinds(s, triple), [ElementKind::WikiLink]);
}

#[test]
fn caret_far_from_everything_reveals_nothing() {
    let s = "plain words **bold**";
    assert!(active_kinds(s, caret(s, 0, 2)).is_empty());
}
```

Run: `cargo test -p burrow-core --test reveal`
Expected: FAIL to compile (`Cursor` and `active_elements` not found).

- [x] **Step 2: Implement**

`crates/burrow-core/src/markdown/reveal.rs`:
```rust
//! Which elements are active, so their syntax markers show (spec ED-03).

use super::model::{ElementKind, Model};
use super::pos::{Caret, Pos};

/// Where the user is: a collapsed cursor, or a selection (either order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Caret(Caret),
    Selection(Pos, Pos),
}

/// One flag per element in `model.elements`: true when its markers show.
///
/// - An element is active when the caret touches it (`Range::touches`), or
///   the selection overlaps it (`Range::overlaps`).
/// - Every active element's ancestors are active too, except list and task
///   items, which reveal only at their own marker (§20, rev 3). The walk
///   carries on past them, so a quote holding a list still reveals.
/// - Front matter (`never_reveal`) is never active (ED-05).
pub fn active_elements(model: &Model, cursor: Cursor) -> Vec<bool> {
    let els = &model.elements;
    let mut active = vec![false; els.len()];
    for (i, e) in els.iter().enumerate() {
        if e.never_reveal {
            continue;
        }
        let hit = match cursor {
            Cursor::Caret(c) => e.range.touches(c),
            Cursor::Selection(a, b) => e.range.overlaps(a, b),
        };
        if !hit {
            continue;
        }
        active[i] = true;
        let mut p = e.parent;
        while let Some(j) = p {
            let anc = &els[j];
            let marker_only = matches!(anc.kind, ElementKind::ListItem | ElementKind::Task);
            if !marker_only && !anc.never_reveal {
                active[j] = true;
            }
            p = anc.parent;
        }
    }
    active
}
```

`crates/burrow-core/src/markdown/mod.rs`:
```diff
--- a/crates/burrow-core/src/markdown/mod.rs
+++ b/crates/burrow-core/src/markdown/mod.rs
@@ -3,10 +3,12 @@
 mod model;
 mod parse;
 mod pos;
+mod reveal;
 
 pub use model::*;
 pub use parse::parse;
 pub use pos::{Caret, Pos, Range};
+pub use reveal::{Cursor, active_elements};
 
 pub(crate) use parse::front_matter_close;
 pub(crate) use pos::{BOM, Src};
```

- [x] **Step 3: Run the tests**

Run: `cargo test -p burrow-core && cargo clippy --workspace --all-targets -- -D warnings`
Expected: all pass (reveal 8).

- [x] **Step 4: Commit**

```bash
git add crates/burrow-core
git commit -m "feat(core): reveal set with ancestors, list and task exception (ED-03, ED-05)"
```

### Task 7: Line signatures and dirty spans (PERF-01)

The pure half of incremental restyling.
- **Signatures:** each line's signature hashes every model item on it,
  with line numbers relative to the line.
- **Comparison:** lines after an edit are compared with the old line they
  came from, so inserting a line dirties nothing below it.
- **Structural edits:** an edit that changes structure dirties everything it
  changes, for example typing ```` ``` ````. Task 18 then restyles the
  visible part first, and the rest in idle chunks.

**Verification:** unit-tested.

**Files:**
- Create: `crates/burrow-core/src/markdown/diff.rs`
- Modify: `crates/burrow-core/src/markdown/mod.rs`
- Test: `crates/burrow-core/tests/diff.rs`

**Interfaces:**
- Consumes: `Model: Hash` (Task 3).
- Produces:
  - `pub struct Edit { pub first: i32, pub last: i32, pub delta: i32 }`,
    with `Edit::insert(line, newlines)`, `Edit::delete(first_old_line,
    last_old_line)` and `Edit::then(next) -> Edit`.
  - `pub struct LineSpan { pub first: i32, pub last: i32 }`, inclusive.
  - `pub fn line_signatures(m: &Model, line_count: i32) -> Vec<u64>`
  - `pub fn dirty_spans(old: &[u64], new: &[u64], edit: Edit) ->
    Vec<LineSpan>`
  - all re-exported from `burrow_core::markdown`.

- [x] **Step 1: Write the failing tests**

`crates/burrow-core/tests/diff.rs`:
```rust
//! Line diffing for incremental restyle (spec PERF-01).

use burrow_core::markdown::*;

fn lines(text: &str) -> i32 {
    text.split('\n').count() as i32
}

fn spans(old: &str, new: &str, edit: Edit) -> Vec<(i32, i32)> {
    let a = line_signatures(&parse(old), lines(old));
    let b = line_signatures(&parse(new), lines(new));
    dirty_spans(&a, &b, edit)
        .into_iter()
        .map(|s| (s.first, s.last))
        .collect()
}

#[test]
fn typing_a_letter_dirties_only_its_line() {
    let old = "# H\n\npara one\n\n- item\n\n**b**";
    let new = "# H\n\npara onex\n\n- item\n\n**b**";
    assert_eq!(spans(old, new, Edit::insert(2, 0)), [(2, 2)]);
}

#[test]
fn closing_bold_dirties_only_that_line() {
    let old = "a\n**b\nc";
    let new = "a\n**b**\nc";
    assert_eq!(spans(old, new, Edit::insert(1, 0)), [(1, 1)]);
}

#[test]
fn inserting_a_line_shifts_without_dirtying_what_follows() {
    let old = "# H\n\npara\n\n- item\n- [ ] task\n\n|a|\n|-|\n|1|";
    let new = "# H\n\npara\nmore\n\n- item\n- [ ] task\n\n|a|\n|-|\n|1|";
    // The paragraph grew a line: lines 2 and 3 are dirty, nothing after.
    assert_eq!(spans(old, new, Edit::insert(2, 1)), [(2, 3)]);
}

#[test]
fn deleting_a_line_shifts_back() {
    let old = "a\nb\nc\n# H\n**x**";
    let new = "a\nc\n# H\n**x**";
    // "b\n" deleted: old lines 1..=2 joined into new line 1.
    assert_eq!(spans(old, new, Edit::delete(1, 2)), [(1, 1)]);
}

#[test]
fn opening_a_fence_dirties_everything_after_it() {
    let old = "a\n\nb **c**\n\n# d";
    let new = "a\n```\nb **c**\n\n# d";
    assert_eq!(spans(old, new, Edit::insert(1, 0)), [(1, 4)]);
}

#[test]
fn a_callout_type_change_dirties_the_whole_callout() {
    let old = "x\n\n> [!note] T\n> one\n> two\n\ny";
    let new = "x\n\n> [!tip] T\n> one\n> two\n\ny";
    assert_eq!(spans(old, new, Edit::insert(2, 0)), [(2, 4)]);
}

#[test]
fn edits_merge_in_order() {
    // Insert two lines at line 5, then type on line 1.
    let e = Edit::insert(5, 2).then(Edit::insert(1, 0));
    assert_eq!(
        e,
        Edit {
            first: 1,
            last: 7,
            delta: 2
        }
    );
    // Type on line 9 (old line 7 after the insert), then delete lines 2..=3.
    let e = Edit::insert(9, 0).then(Edit::delete(2, 3));
    assert_eq!(
        e,
        Edit {
            first: 2,
            last: 8,
            delta: -1
        }
    );
}
```

Run: `cargo test -p burrow-core --test diff`
Expected: FAIL to compile.

- [x] **Step 2: Implement**

`crates/burrow-core/src/markdown/diff.rs`:
```rust
//! Which lines need restyling after an edit (spec PERF-01).
//!
//! The editor re-parses the whole note, then compares the new model with the
//! old one line by line. Each line gets a signature: a hash of every style,
//! element, widget and decoration on it, with line numbers made relative to
//! that line. Lines after the edit are compared with the old line they came
//! from, so inserting a line shifts nothing. A line whose signature changed
//! (or that the edit touched) is dirty.

use super::model::{Deco, Model, Widget};
use super::pos::Range;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Lines an edit touched. New lines `first..=last` replace old lines
/// `first..=last - delta`; old lines after that move by `delta`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub first: i32,
    pub last: i32,
    pub delta: i32,
}

impl Edit {
    /// Text with `newlines` line breaks inserted on line `line`.
    pub fn insert(line: i32, newlines: i32) -> Self {
        Self {
            first: line,
            last: line + newlines,
            delta: newlines,
        }
    }

    /// Text deleted from old line `first` to old line `last`.
    pub fn delete(first: i32, last: i32) -> Self {
        Self {
            first,
            last: first,
            delta: first - last,
        }
    }

    /// This edit followed by `next` (whose lines are after this edit).
    pub fn then(self, next: Edit) -> Self {
        let next_old_last = next.last - next.delta;
        let mapped_last = if self.last < next.first {
            self.last
        } else if self.last > next_old_last {
            self.last + next.delta
        } else {
            next.last
        };
        Self {
            first: self.first.min(next.first),
            last: mapped_last.max(next.last),
            delta: self.delta + next.delta,
        }
    }
}

/// A run of lines, both ends included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineSpan {
    pub first: i32,
    pub last: i32,
}

fn rel(r: Range, l: i32) -> (i32, i32, i32, i32) {
    (r.start.line - l, r.start.col, r.end.line - l, r.end.col)
}

/// One signature per line, for a note with `line_count` lines.
pub fn line_signatures(m: &Model, line_count: i32) -> Vec<u64> {
    let n = line_count.max(0) as usize;
    let mut hs: Vec<DefaultHasher> = (0..n).map(|_| DefaultHasher::new()).collect();
    let mut each = |first: i32, last: i32, f: &dyn Fn(&mut DefaultHasher, i32)| {
        for l in first.max(0)..=last.min(n as i32 - 1) {
            f(&mut hs[l as usize], l);
        }
    };
    for (style, r) in &m.styles {
        each(r.start.line, r.end.line, &|h, l| {
            (0u8, style, rel(*r, l)).hash(h)
        });
    }
    for e in &m.elements {
        each(e.range.start.line, e.range.end.line, &|h, l| {
            (1u8, e.kind, rel(e.range, l), e.never_reveal).hash(h);
            for mk in &e.markers {
                rel(*mk, l).hash(h);
            }
        });
    }
    for w in &m.widgets {
        // Element indices are left out: they shift whenever an element is
        // added earlier in the note.
        match w {
            Widget::Task {
                line,
                text_start,
                symbol,
                checked,
                ..
            } => each(*line, *line, &|h, l| {
                (
                    2u8,
                    text_start.col,
                    symbol.col,
                    checked,
                    text_start.line - l,
                )
                    .hash(h)
            }),
            Widget::Image {
                line, source, size, ..
            } => each(*line, *line, &|h, _| (3u8, source, size).hash(h)),
            Widget::Table {
                first_line,
                last_line,
                rows,
                ..
            } => each(*first_line, *last_line, &|h, l| {
                (4u8, first_line - l, last_line - l, rows).hash(h)
            }),
        }
    }
    for d in &m.decos {
        match d {
            Deco::Block { kind, first, last } => each(*first, *last, &|h, l| {
                (5u8, kind, first - l, last - l).hash(h)
            }),
            Deco::Pill { kind, range } => each(range.start.line, range.end.line, &|h, l| {
                (6u8, kind, rel(*range, l)).hash(h)
            }),
            Deco::Bullet { at, depth } => {
                each(at.line, at.line, &|h, _| (7u8, at.col, depth).hash(h))
            }
            Deco::Rule { line } => each(*line, *line, &|h, _| 8u8.hash(h)),
            Deco::CodeLang { line, lang } => each(*line, *line, &|h, _| (9u8, lang).hash(h)),
        }
    }
    hs.into_iter().map(|h| h.finish()).collect()
}

/// The lines to restyle, as merged spans in the new text's lines.
pub fn dirty_spans(old: &[u64], new: &[u64], edit: Edit) -> Vec<LineSpan> {
    let mut spans: Vec<LineSpan> = Vec::new();
    for (i, sig) in new.iter().enumerate() {
        let l = i as i32;
        let dirty = if l >= edit.first && l <= edit.last {
            true
        } else {
            let o = if l < edit.first { l } else { l - edit.delta };
            o < 0 || o as usize >= old.len() || old[o as usize] != *sig
        };
        if !dirty {
            continue;
        }
        match spans.last_mut() {
            Some(s) if s.last + 1 == l => s.last = l,
            _ => spans.push(LineSpan { first: l, last: l }),
        }
    }
    spans
}
```

`crates/burrow-core/src/markdown/mod.rs`:
```diff
--- a/crates/burrow-core/src/markdown/mod.rs
+++ b/crates/burrow-core/src/markdown/mod.rs
@@ -1,10 +1,12 @@
 //! Markdown → render model (spec §6, ED-02, ED-07).
 
+mod diff;
 mod model;
 mod parse;
 mod pos;
 mod reveal;
 
+pub use diff::{Edit, LineSpan, dirty_spans, line_signatures};
 pub use model::*;
 pub use parse::parse;
 pub use pos::{Caret, Pos, Range};
```

- [x] **Step 3: Run the tests**

Run: `cargo test -p burrow-core && cargo clippy --workspace --all-targets -- -D warnings`
Expected: all pass (diff 7).

- [x] **Step 4: Commit**

```bash
git add crates/burrow-core
git commit -m "feat(core): per-line model signatures and dirty spans (PERF-01)"
```

### Task 8: Fixture notes (TEST-02, TEST-03)

Spec §6.2 calls for "a 5,000-line note made of repeated R1 content", and
PERF-03 needs a 1 MB note. Both are generated from one R1 note, which holds
every element on board R1, including a remote image.

**Verification:** unit-tested. The example writes the files: `long-5000.md`
has 5,000 GTK lines, and `big-1mb.md` is 1,048,665 bytes.

**Files:**
- Create: `crates/burrow-core/src/fixture.rs`,
  `crates/burrow-core/examples/fixtures.rs`
- Modify: `crates/burrow-core/src/lib.rs` (`pub mod fixture;`)
- Test: `crates/burrow-core/tests/fixture.rs`

**Interfaces:**
- Produces:
  - `burrow_core::fixture::{R1_FRONT_MATTER, R1_BODY}: &str`
  - `r1_note() -> String`
  - `long_note(lines: usize) -> String`, with exactly `lines` lines
  - `sized_note(bytes: usize) -> String`, at least `bytes` long
  - the example `cargo run -p burrow-core --example fixtures -- DIR`,
    which writes `DIR/{r1.md,long-5000.md,big-1mb.md}` and creates
    `DIR/attachments/`.

- [x] **Step 1: Write the failing tests**

`crates/burrow-core/tests/fixture.rs`:
```rust
//! The benchmark fixtures are what the spec says they are (§6.2).

use burrow_core::fixture::{long_note, r1_note, sized_note};
use burrow_core::markdown::{ElementKind, ImageSource, Widget, parse};

#[test]
fn r1_note_has_every_element_kind() {
    let m = parse(&r1_note());
    for kind in [
        ElementKind::Heading,
        ElementKind::Inline,
        ElementKind::Link,
        ElementKind::WikiLink,
        ElementKind::Quote,
        ElementKind::Callout,
        ElementKind::CodeBlock,
        ElementKind::ListItem,
        ElementKind::Task,
        ElementKind::Table,
        ElementKind::Image,
        ElementKind::Rule,
        ElementKind::FrontMatter,
    ] {
        assert!(m.elements.iter().any(|e| e.kind == kind), "no {kind:?}");
    }
    let remote = m.widgets.iter().any(|w| {
        matches!(
            w,
            Widget::Image {
                source: ImageSource::Remote(_),
                ..
            }
        )
    });
    assert!(remote, "a remote image");
    assert_eq!(m.tags.len(), 2);
}

#[test]
fn long_note_has_exactly_the_lines_asked_for() {
    for n in [1, 7, 5000] {
        let s = long_note(n);
        assert_eq!(s.matches('\n').count() + 1, n, "{n} lines");
    }
    let m = parse(&long_note(5000));
    assert_eq!(m.front_matter.map(|r| r.start.line), Some(0));
    assert!(m.widgets.len() > 300, "the copies all render");
}

#[test]
fn sized_note_is_at_least_a_megabyte() {
    let s = sized_note(1 << 20);
    assert!(s.len() >= 1 << 20);
    assert!(s.len() < (1 << 20) + 200);
}
```

Run: `cargo test -p burrow-core --test fixture`
Expected: FAIL to compile (no module `fixture`).

- [x] **Step 2: Implement the generator**

`crates/burrow-core/src/fixture.rs`:
```rust
//! Generated notes for the editor's fidelity checks and benchmarks
//! (spec §6.2, TEST-02, TEST-03). The 5,000-note vault generator is
//! milestone 4's.

/// Front matter, as on board R1.
pub const R1_FRONT_MATTER: &str =
    "---\nstatus: In progress\ntags: [homelab, linux]\ndue: 2026-11-14\nordered parts: true\n---\n";

/// Every element on board R1, in its order, as Markdown. No front matter,
/// so it can be repeated.
pub const R1_BODY: &str = r#"# Heading 1

## Heading 2

### Heading 3

Some **bold**, *italic*, ~~struck~~, ==highlighted== and `inline code`.

[[Network notes]] · [[Network notes|the network notes]] · [[Router manual]] · [Podman docs](https://docs.podman.io)

#homelab #todo/later

- Router
- Server
  - Jellyfin
  - Syncthing

1. Back up
2. Update

- [x] Set up Tailscale
- [ ] Move Jellyfin to Podman

> The best time to make a backup was yesterday.

> [!note] Note
> Jellyfin runs as a rootless container.

> [!tip] Tip
> Use a long passphrase for the restic repository.

> [!warning] Warning
> The router forgets DHCP reservations after updates.

> [!danger] Danger
> Never prune without a fresh snapshot.

```bash
restic snapshots --latest 3
```

| Service  | Port |
|----------|------|
| Jellyfin | 8096 |
| Pi-hole  | 53   |

![Network diagram|380](attachments/network.png)

![[network.png|200]]

![Remote](https://example.com/diagram.png)

---

Backups go to the [[NAS]] every night.
"#;

/// The R1 reference note: front matter, then every R1 element once.
pub fn r1_note() -> String {
    format!("{R1_FRONT_MATTER}{R1_BODY}")
}

/// A note of exactly `lines` lines (`lines - 1` line breaks): R1's front
/// matter, then R1's body repeated (PERF-01's 5,000-line fixture).
pub fn long_note(lines: usize) -> String {
    let mut s = build(|_, newlines| newlines >= lines);
    // Cut just before the `lines`-th line break.
    if let Some((cut, _)) = s.match_indices('\n').nth(lines.saturating_sub(1)) {
        s.truncate(cut);
    }
    s
}

/// A note of at least `bytes` bytes, built the same way (PERF-03's 1 MB
/// fixture).
pub fn sized_note(bytes: usize) -> String {
    build(|s, _| s.len() >= bytes)
}

/// Front matter, then body lines (a blank line between copies, so a table
/// or list never runs into the next copy), until `done(text, newlines)`.
fn build(done: impl Fn(&str, usize) -> bool) -> String {
    let mut s = String::from(R1_FRONT_MATTER);
    let body = R1_BODY.split_inclusive('\n').chain(std::iter::once("\n"));
    // Every body piece ends with exactly one line break.
    for (newlines, line) in (s.matches('\n').count()..).zip(body.cycle()) {
        if done(&s, newlines) {
            break;
        }
        s.push_str(line);
    }
    s
}
```

In `crates/burrow-core/src/lib.rs`, add `pub mod fixture;` above
`pub mod fs;`.

- [x] **Step 3: Add the example that writes the files**

`crates/burrow-core/examples/fixtures.rs`:
```rust
//! Write the editor fixtures: `cargo run -p burrow-core --example fixtures -- DIR`.
//! Writes `r1.md`, `long-5000.md` and `big-1mb.md` into DIR (TEST-02, TEST-03).

use burrow_core::fixture::{long_note, r1_note, sized_note};

fn main() -> std::io::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or("target/fixtures".into()));
    std::fs::create_dir_all(dir.join("attachments"))?;
    std::fs::write(dir.join("r1.md"), r1_note())?;
    std::fs::write(dir.join("long-5000.md"), long_note(5000))?;
    std::fs::write(dir.join("big-1mb.md"), sized_note(1 << 20))?;
    println!("wrote {}", dir.display());
    Ok(())
}
```

- [x] **Step 4: Run the tests and write the fixtures**

```bash
cargo test -p burrow-core && cargo clippy --workspace --all-targets -- -D warnings
cargo run -q -p burrow-core --example fixtures -- target/fixtures
wc -l target/fixtures/*.md
```
Expected: the tests pass (fixture 3), and `wc` reports 60,663, 4,999 and 61
newline characters. `long-5000.md` ends in a line break, so its 5,000th line
is empty.

The R1 note embeds `attachments/network.png`. Make that image with the
container image's ImageMagick, in a throwaway container with no display
(Task 15 uses it):
```bash
podman run --rm -v "$PWD":/src localhost/burrow-spike-run \
  magick -size 380x140 'gradient:#3584e4-#2ec27e' /src/target/fixtures/attachments/network.png
cp target/fixtures/attachments/network.png target/fixtures/network.png   # for the ![[network.png]] embed
```

- [x] **Step 5: Commit**

```bash
git add crates/burrow-core
git commit -m "test(core): R1, 5,000-line and 1 MB fixture notes (TEST-02, TEST-03)"
```

### Task 9: The palette (THEME-01, THEME-02)

**Verification:** unit-tested on the host. The tests build `gdk::RGBA`
values only, and never touch a display.

**Files:**
- Create: `crates/burrow/src/editor/palette.rs`,
  `crates/burrow/src/editor/mod.rs`
- Modify: `crates/burrow/src/main.rs` (`mod editor;`)

**Interfaces:**
- Produces:
  - `editor::palette::Palette { dark, dim, faint, syntax, code_bg, pill_bg,
    highlight_bg, quote_bg, border, image_bg, accent_text, tag_bg, .. }`,
    all `gdk::RGBA`
  - `Palette::new(dark: bool, accent: RGBA, accent_text: RGBA) -> Palette`
  - `Palette::callout(CalloutKind) -> CalloutColors { bg, fg }`
  - `editor::palette::current() -> Palette`, read from
    `adw::StyleManager`: `is_dark()`, `accent_color_rgba()` and
    `accent_color().to_standalone_rgba(dark)`.

**Deviation from the mockups, on purpose:** the mockups' tag text
(`--tag-fg`) is a fixed blue. Here it's the accent's text colour, because
THEME-01 says the tag pill's tint and text follow the accent. With the
default blue accent the two are within a shade of each other.

- [x] **Step 1: Write the module with its tests**

`crates/burrow/src/editor/palette.rs`. The tests are the `#[cfg(test)]`
block at the end; write them first, and run them against an empty
`Palette::new` to see them fail.
```rust
//! The editor's colours (spec THEME-01, THEME-02).
//!
//! GTK can't read CSS custom properties, so text tags and `snapshot_layer`
//! drawing take their colours from here: one light table and one dark table,
//! with values copied from the mockup generator
//! (`design/generator/components.py`, the `.t-light` and `.t-dark` blocks).
//! This is the only place in the app with colour values.
//!
//! The accent-coloured parts (links, wikilinks, the tag pill's tint and
//! text) follow the system accent colour from `AdwStyleManager`.

use burrow_core::markdown::CalloutKind;
use relm4::gtk::gdk::RGBA;

const fn rgb(hex: u32) -> RGBA {
    rgba(hex, 1.0)
}

const fn rgba(hex: u32, alpha: f32) -> RGBA {
    RGBA::new(
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
        alpha,
    )
}

/// Background and title colour of one callout kind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalloutColors {
    pub bg: RGBA,
    pub fg: RGBA,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// Secondary text: struck text, done tasks, quotes, list numbers.
    pub dim: RGBA,
    pub faint: RGBA,
    /// Revealed syntax markers and raw front matter (`--syn`).
    pub syntax: RGBA,
    pub code_bg: RGBA,
    /// Inline code pill (`--pill`).
    pub pill_bg: RGBA,
    pub highlight_bg: RGBA,
    pub quote_bg: RGBA,
    /// Rules and table borders (`--border`).
    pub border: RGBA,
    /// Behind images while loading, and behind placeholders (`--img-bg`).
    pub image_bg: RGBA,
    /// Links and wikilinks, and tag text: the accent as a text colour.
    pub accent_text: RGBA,
    /// Tag pill tint: the accent at low alpha.
    pub tag_bg: RGBA,
    callouts: [CalloutColors; 4],
}

impl Palette {
    /// The palette for a light or dark style. `accent` is
    /// `AdwStyleManager::accent_color_rgba()`, and `accent_text` is the
    /// accent's standalone (text) variant for this style.
    pub fn new(dark: bool, accent: RGBA, accent_text: RGBA) -> Self {
        let tag_alpha = if dark { 0.30 } else { 0.14 };
        let tag_bg = RGBA::new(accent.red(), accent.green(), accent.blue(), tag_alpha);
        if dark {
            Self {
                dark,
                dim: rgb(0xa2a2a8),
                faint: rgb(0x7c7c82),
                syntax: rgb(0x9a9aa0),
                code_bg: rgba(0xffffff, 0.06),
                pill_bg: rgba(0xffffff, 0.10),
                highlight_bg: rgba(0xf6d32d, 0.32),
                quote_bg: rgba(0xffffff, 0.05),
                border: rgba(0xffffff, 0.10),
                image_bg: rgb(0x2a2a2e),
                accent_text,
                tag_bg,
                callouts: [
                    CalloutColors {
                        bg: rgba(0x3584e4, 0.17),
                        fg: rgb(0xa8cdf5),
                    },
                    CalloutColors {
                        bg: rgba(0x2ec27e, 0.15),
                        fg: rgb(0x8ff0a4),
                    },
                    CalloutColors {
                        bg: rgba(0xe5a50a, 0.15),
                        fg: rgb(0xf8e45c),
                    },
                    CalloutColors {
                        bg: rgba(0xe01b24, 0.18),
                        fg: rgb(0xff8a80),
                    },
                ],
            }
        } else {
            Self {
                dark,
                dim: rgb(0x62626a),
                faint: rgb(0x8b8b91),
                syntax: rgb(0x77767b),
                code_bg: rgb(0xf0f0f2),
                pill_bg: rgba(0x000006, 0.07),
                highlight_bg: rgba(0xf8e45c, 0.60),
                quote_bg: rgb(0xf4f4f5),
                border: rgba(0x000006, 0.09),
                image_bg: rgb(0xf4f4f5),
                accent_text,
                tag_bg,
                callouts: [
                    CalloutColors {
                        bg: rgb(0xe6effb),
                        fg: rgb(0x0457ad),
                    },
                    CalloutColors {
                        bg: rgb(0xe0f5e9),
                        fg: rgb(0x1b6b42),
                    },
                    CalloutColors {
                        bg: rgb(0xfdf3d8),
                        fg: rgb(0x7a4d00),
                    },
                    CalloutColors {
                        bg: rgb(0xfce8e8),
                        fg: rgb(0xa51d2d),
                    },
                ],
            }
        }
    }

    pub fn callout(&self, kind: CalloutKind) -> CalloutColors {
        self.callouts[match kind {
            CalloutKind::Note => 0,
            CalloutKind::Tip => 1,
            CalloutKind::Warning => 2,
            CalloutKind::Danger => 3,
        }]
    }
}

/// The palette for the current style and accent (needs GTK initialised).
pub fn current() -> Palette {
    let sm = relm4::adw::StyleManager::default();
    let dark = sm.is_dark();
    Palette::new(
        dark,
        sm.accent_color_rgba(),
        sm.accent_color().to_standalone_rgba(dark),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLUE: RGBA = rgb(0x3584e4);
    const BLUE_TEXT: RGBA = rgb(0x0461be);

    #[test]
    fn hex_values_convert_exactly() {
        let c = rgb(0xfdf3d8);
        assert_eq!(
            (c.red(), c.green(), c.blue(), c.alpha()),
            (253.0 / 255.0, 243.0 / 255.0, 216.0 / 255.0, 1.0)
        );
    }

    #[test]
    fn light_values_match_the_mockup_generator() {
        let p = Palette::new(false, BLUE, BLUE_TEXT);
        assert_eq!(p.code_bg, rgb(0xf0f0f2));
        assert_eq!(p.quote_bg, rgb(0xf4f4f5));
        assert_eq!(p.callout(CalloutKind::Warning).bg, rgb(0xfdf3d8));
        assert_eq!(p.callout(CalloutKind::Warning).fg, rgb(0x7a4d00));
        assert_eq!(p.highlight_bg, rgba(0xf8e45c, 0.6));
    }

    #[test]
    fn dark_values_match_the_mockup_generator() {
        let p = Palette::new(true, BLUE, rgb(0x81d0ff));
        assert_eq!(p.code_bg, rgba(0xffffff, 0.06));
        assert_eq!(p.callout(CalloutKind::Danger).bg, rgba(0xe01b24, 0.18));
        assert_eq!(p.callout(CalloutKind::Tip).fg, rgb(0x8ff0a4));
    }

    #[test]
    fn accent_colours_follow_the_accent() {
        let green = rgb(0x3a944a);
        let p = Palette::new(false, green, rgb(0x15772e));
        assert_eq!(p.accent_text, rgb(0x15772e));
        assert_eq!(p.tag_bg, rgba(0x3a944a, 0.14));
        assert_eq!(Palette::new(true, green, green).tag_bg.alpha(), 0.30);
    }
}
```

`crates/burrow/src/editor/mod.rs`:
```rust
//! The live Markdown editor (spec §6).

// Task 11 wires the editor into the window; until then nothing calls it.
#![allow(dead_code)]

pub mod palette;
```

In `crates/burrow/src/main.rs`, add `mod editor;` after `mod dev;`.

- [x] **Step 2: Run the tests**

Run: `cargo test -p burrow && cargo clippy --workspace --all-targets -- -D warnings`
Expected: `test result: ok. 7 passed` (3 args, 4 palette); clippy is clean.

- [x] **Step 3: Commit**

```bash
git add crates/burrow
git commit -m "feat(editor): light and dark palette with the system accent (THEME-01, THEME-02)"
```

### Task 10: `LiveView`: clamped positions, text column, decorations (ED-01, ED-07, ED-08, ED-09, G1–G3)

**Verification:** container-verified. Under Xvfb, `r1.md` renders with
these correct:
- rounded quote, callout and code boxes, in the palette's light colours
- tag and code pills
- bullets, with "◦" when nested
- the code block's language label
- the column centred at 760 px.

There's no GTK warning in the log. (The text is still raw; Task 11 styles
it.)

**Files:**
- Create: `crates/burrow/src/editor/view.rs`
- Modify: `crates/burrow/src/editor/mod.rs`, `crates/burrow/src/dev/window.rs`

**Interfaces:**
- Consumes: `Palette` (Task 9), `Deco` (core).
- Produces:
  - `editor::view::LiveView`, subclassing `sourceview5::View`. It has:
    - `new(&sourceview5::Buffer)`
    - `set_decos(Vec<Deco>)`, `set_palette(Palette)` and
      `set_line_width(LineWidth)`
    - `column_margin() -> i32` and `connect_margin_changed(Fn(i32))`
    - `iter_at(Pos) -> gtk::TextIter`, clamped (G3)
    - `pos_rect(&TextIter) -> gdk::Rectangle`, via `cursor_locations` (G1)
    - `visible_lines() -> (i32, i32)`, via `line_at_y` (G2-safe).
  - `LineWidth::{Narrow, Medium, Wide, Full}`, and
    `column_margin(width, LineWidth) -> i32`.
  - Constants `BLOCK_INSET = 16`, `RADIUS = 10.0` and `NARROW_WIDTH = 600`.
- **Decorations:**
  - They're drawn only for visible lines.
  - Boxes span the column plus `BLOCK_INSET` on each side.
  - A bullet is drawn centred over its `-`, which Task 11 makes transparent
    rather than hidden, so list text never shifts.

- [x] **Step 1: Write the view, with the column tests**

`crates/burrow/src/editor/view.rs` (the tests are at the end):
```rust
//! `LiveView`: the GtkSourceView subclass the editor draws into (spec ED-01).
//!
//! - Positions convert through [`LiveView::iter_at`], which clamps, because
//!   GTK aborts on a byte index past the end of a line (§6.1 G3).
//! - Screen positions come from `cursor_locations` (§6.1 G1), never from
//!   `iter_location` or `iter_at_location` (G2).
//! - Rounded backgrounds, bullets, rules and code-language labels are drawn
//!   in `snapshot_layer`, which never chains up to GtkSourceView's (G2).
//! - The text column is centred, with a maximum width (ED-09).

use super::palette::Palette;
use burrow_core::markdown::{BlockKind, Deco, PillKind, Pos};
use relm4::gtk::{self, gdk, glib, graphene, gsk, pango, prelude::*, subclass::prelude::*};
use sourceview5::subclass::prelude::*;
use std::cell::{Cell, RefCell};

/// Horizontal padding inside quote, callout and code boxes (ED-08: 16 px).
pub const BLOCK_INSET: i32 = 16;
/// Corner radius of boxes (ED-08: 10 px).
pub const RADIUS: f32 = 10.0;
/// Below this width the minimum margin is the narrow one (ED-09).
pub const NARROW_WIDTH: i32 = 600;

/// The Line Width preference (spec ED-09, §12). Milestone 2 uses `Medium`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineWidth {
    Narrow,
    #[default]
    Medium,
    Wide,
    Full,
}

impl LineWidth {
    pub fn max(self) -> Option<i32> {
        match self {
            Self::Narrow => Some(640),
            Self::Medium => Some(760),
            Self::Wide => Some(960),
            Self::Full => None,
        }
    }
}

/// The left and right margin for a view `width` wide: the text column is
/// centred and at most `line_width` wide, with at least 18 px of margin at
/// narrow sizes and 56 px on the desktop (ED-09).
pub fn column_margin(width: i32, line_width: LineWidth) -> i32 {
    let min = if width < NARROW_WIDTH { 18 } else { 56 };
    match line_width.max() {
        Some(max) => ((width - max) / 2).max(min),
        None => min,
    }
}

type MarginCallback = Box<dyn Fn(i32)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct LiveView {
        pub decos: RefCell<Vec<Deco>>,
        pub palette: RefCell<Option<Palette>>,
        pub line_width: Cell<LineWidth>,
        pub margin: Cell<i32>,
        pub on_margin: RefCell<Option<MarginCallback>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LiveView {
        const NAME: &'static str = "BurrowLiveView";
        type Type = super::LiveView;
        type ParentType = sourceview5::View;
    }

    impl ObjectImpl for LiveView {}

    impl WidgetImpl for LiveView {
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let m = column_margin(width, self.line_width.get());
            if m != self.margin.get() {
                self.margin.set(m);
                let obj = self.obj();
                obj.set_left_margin(m);
                obj.set_right_margin(m);
                if let Some(f) = self.on_margin.borrow().as_ref() {
                    f(m);
                }
            }
            self.parent_size_allocate(width, height, baseline);
        }
    }

    impl ViewImpl for LiveView {}

    impl TextViewImpl for LiveView {
        fn snapshot_layer(&self, layer: gtk::TextViewLayer, snapshot: gtk::Snapshot) {
            // Deliberately NOT chaining up: GtkSourceView's snapshot_layer
            // calls gtk_text_view_get_iter_at_location, which aborts the
            // process on lines with invisible text (§6.1 G2). We lose only
            // its current-line highlight and background pattern.
            if layer == gtk::TextViewLayer::BelowText {
                self.obj().draw_decos(&snapshot);
            }
        }
    }
}

glib::wrapper! {
    pub struct LiveView(ObjectSubclass<imp::LiveView>)
        @extends sourceview5::View, gtk::TextView, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Scrollable;
}

impl LiveView {
    pub fn new(buffer: &sourceview5::Buffer) -> Self {
        let view: Self = glib::Object::builder().property("buffer", buffer).build();
        view.set_wrap_mode(gtk::WrapMode::WordChar);
        view.set_bottom_margin(120);
        view.set_pixels_inside_wrap(2);
        view.add_css_class("burrow-editor");
        view
    }

    pub fn set_decos(&self, decos: Vec<Deco>) {
        *self.imp().decos.borrow_mut() = decos;
        self.queue_draw();
    }

    pub fn set_palette(&self, palette: Palette) {
        *self.imp().palette.borrow_mut() = Some(palette);
        self.queue_draw();
    }

    pub fn set_line_width(&self, w: LineWidth) {
        self.imp().line_width.set(w);
        self.imp().margin.set(-1);
        self.queue_allocate();
    }

    /// The current column margin (0 before the first allocation).
    pub fn column_margin(&self) -> i32 {
        self.imp().margin.get().max(0)
    }

    /// Called with the new margin whenever the column margin changes, from
    /// inside allocation (so tags carrying margins can follow).
    pub fn connect_margin_changed(&self, f: impl Fn(i32) + 'static) {
        *self.imp().on_margin.borrow_mut() = Some(Box::new(f));
    }

    /// The iterator at `p`, clamped to the buffer: a line past the end gives
    /// the end; a column past the line's end gives the line's end (§6.1 G3:
    /// GTK aborts the process instead of returning None).
    pub fn iter_at(&self, p: Pos) -> gtk::TextIter {
        let buf = self.buffer();
        if p.line < 0 {
            return buf.start_iter();
        }
        let Some(mut it) = buf.iter_at_line(p.line) else {
            return buf.end_iter();
        };
        if p.col <= 0 {
            return it;
        }
        let mut end = it;
        if !end.ends_line() {
            end.forward_to_line_end();
        }
        if p.col >= end.line_index() {
            return end;
        }
        it.set_line_index(p.col);
        it
    }

    /// Where `it` is drawn, in buffer coordinates. Uses the cursor-location
    /// path because `iter_location` ignores invisible text and returns x
    /// positions shifted by the hidden bytes earlier on the line (§6.1 G1).
    pub fn pos_rect(&self, it: &gtk::TextIter) -> gdk::Rectangle {
        self.cursor_locations(Some(it)).0
    }

    /// The first and last buffer lines that are at least partly visible.
    /// `line_at_y` takes no x position, so it's safe on lines with hidden
    /// text (§6.1 G2).
    pub fn visible_lines(&self) -> (i32, i32) {
        let r = self.visible_rect();
        let (top, _) = self.line_at_y(r.y());
        let (bottom, _) = self.line_at_y(r.y() + r.height());
        (top.line(), bottom.line())
    }

    fn line_top(&self, line: i32) -> (i32, i32) {
        self.line_yrange(&self.iter_at(Pos::new(line, 0)))
    }

    fn draw_decos(&self, snapshot: &gtk::Snapshot) {
        let palette = self.imp().palette.borrow();
        let Some(pal) = palette.as_ref() else {
            return;
        };
        let (first, last) = self.visible_lines();
        let margin = self.column_margin();
        let width = self.width();
        for d in self.imp().decos.borrow().iter() {
            let (a, b) = match d {
                Deco::Block { first, last, .. } => (*first, *last),
                Deco::Pill { range, .. } => (range.start.line, range.end.line),
                Deco::Bullet { at, .. } => (at.line, at.line),
                Deco::Rule { line } | Deco::CodeLang { line, .. } => (*line, *line),
            };
            if b < first || a > last {
                continue;
            }
            match d {
                Deco::Block { kind, first, last } => {
                    let (y1, _) = self.line_top(*first);
                    let (y2, h2) = self.line_top(*last);
                    let x = (margin - BLOCK_INSET) as f32;
                    let w = (width - 2 * (margin - BLOCK_INSET)) as f32;
                    let color = match kind {
                        BlockKind::Quote => pal.quote_bg,
                        BlockKind::Callout(k) => pal.callout(*k).bg,
                        BlockKind::Code => pal.code_bg,
                    };
                    let rect = graphene::Rect::new(x, y1 as f32, w, (y2 + h2 - y1) as f32);
                    rounded(snapshot, rect, RADIUS, &color);
                }
                Deco::Pill { kind, range } => {
                    if range.start.line != range.end.line {
                        continue;
                    }
                    let a = self.pos_rect(&self.iter_at(range.start));
                    let b = self.pos_rect(&self.iter_at(range.end));
                    let (padx, pady) = (4.0, 1.0);
                    let h = a.height() as f32 - 2.0 * pady;
                    let rect = graphene::Rect::new(
                        a.x() as f32 - padx,
                        a.y() as f32 + pady,
                        (b.x() - a.x()) as f32 + 2.0 * padx,
                        h,
                    );
                    let (color, radius) = match kind {
                        PillKind::Tag => (pal.tag_bg, h / 2.0),
                        PillKind::Code => (pal.pill_bg, 5.0),
                    };
                    rounded(snapshot, rect, radius, &color);
                }
                Deco::Bullet { at, depth } => {
                    // The `-` is drawn transparent, not hidden, so the bullet
                    // takes its place without moving the text (ED-07).
                    let a = self.pos_rect(&self.iter_at(*at));
                    let b = self.pos_rect(&self.iter_at(Pos::new(at.line, at.col + 1)));
                    let glyph = if *depth == 0 { "•" } else { "◦" };
                    let layout = self.create_pango_layout(Some(glyph));
                    let (gw, gh) = layout.pixel_size();
                    let x = a.x() + (b.x() - a.x() - gw) / 2;
                    let y = a.y() + (a.height() - gh) / 2;
                    snapshot.save();
                    snapshot.translate(&graphene::Point::new(x as f32, y as f32));
                    snapshot.append_layout(&layout, &pal.dim);
                    snapshot.restore();
                }
                Deco::Rule { line } => {
                    let (y, h) = self.line_top(*line);
                    let rect = graphene::Rect::new(
                        margin as f32,
                        (y + h / 2) as f32,
                        (width - 2 * margin) as f32,
                        1.0,
                    );
                    snapshot.append_color(&pal.border, &rect);
                }
                Deco::CodeLang { line, lang } => {
                    let (y, _) = self.line_top(*line);
                    let layout = self.create_pango_layout(Some(lang));
                    let mut font = pango::FontDescription::new();
                    font.set_size(9 * pango::SCALE);
                    layout.set_font_description(Some(&font));
                    let (lw, _) = layout.pixel_size();
                    let x = width - margin + BLOCK_INSET - 12 - lw;
                    snapshot.save();
                    snapshot.translate(&graphene::Point::new(x as f32, (y - 4) as f32));
                    snapshot.append_layout(&layout, &pal.dim);
                    snapshot.restore();
                }
            }
        }
    }
}

fn rounded(snapshot: &gtk::Snapshot, rect: graphene::Rect, radius: f32, color: &gdk::RGBA) {
    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(rect, radius));
    snapshot.append_color(color, &rect);
    snapshot.pop();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_is_centred_up_to_the_line_width() {
        assert_eq!(column_margin(1000, LineWidth::Medium), 120);
        assert_eq!(column_margin(1000, LineWidth::Narrow), 180);
        assert_eq!(column_margin(1200, LineWidth::Wide), 120);
    }

    #[test]
    fn margins_never_shrink_below_the_minimum() {
        assert_eq!(column_margin(800, LineWidth::Medium), 56);
        assert_eq!(column_margin(400, LineWidth::Medium), 18);
        assert_eq!(column_margin(1000, LineWidth::Full), 56);
        assert_eq!(column_margin(599, LineWidth::Full), 18);
    }
}
```

`crates/burrow/src/editor/mod.rs`:
```rust
//! The live Markdown editor (spec §6).

// Task 11 wires the editor into the window; until then nothing calls it.
#![allow(dead_code)]

pub mod palette;
pub mod view;
```

Run: `cargo test -p burrow editor::view`
Expected: `2 passed`.

- [x] **Step 2: Show the decorations in the developer window**

In `crates/burrow/src/dev/window.rs`, use `LiveView` in place of the plain
`sourceview5::View`, and give it the palette and the model's decorations:
```diff
--- a/crates/burrow/src/dev/window.rs
+++ b/crates/burrow/src/dev/window.rs
@@ -1,6 +1,8 @@
 //! The developer window: one note in the editor, under a header bar.
 
 use super::args::{DevArgs, Mode};
+use crate::editor::palette;
+use crate::editor::view::LiveView;
 use crate::note_header::NoteHeader;
 use relm4::adw::prelude::*;
 use relm4::prelude::*;
@@ -49,11 +51,11 @@ impl SimpleComponent for DevWindow {
         let buffer = sourceview5::Buffer::new(None::<&gtk::TextTagTable>);
         buffer.set_highlight_syntax(false);
         buffer.set_text(&text);
-        let view = sourceview5::View::with_buffer(&buffer);
-        view.set_wrap_mode(gtk::WrapMode::WordChar);
-        view.set_left_margin(56);
-        view.set_right_margin(56);
-        view.set_bottom_margin(120);
+        // Task 11 replaces this with the live editor; for now, the raw text
+        // with the model's decorations drawn under it.
+        let view = LiveView::new(&buffer);
+        view.set_palette(palette::current());
+        view.set_decos(burrow_core::markdown::parse(&text).decos);
         let scroller = gtk::ScrolledWindow::builder()
             .hscrollbar_policy(gtk::PolicyType::Never)
             .child(&view)
@@ -111,7 +113,7 @@ fn spike_properties_row() -> gtk::Box {
 
 /// Prints what the ED-24 spike must show, for the Xvfb run to check:
 /// focus order, typing into the title, and the popover opening.
-fn header_spike_probe(view: &sourceview5::View, header: &NoteHeader) {
+fn header_spike_probe(view: &LiveView, header: &NoteHeader) {
     let window = view.root().and_downcast::<gtk::Window>().expect("window");
     let focused = |w: &gtk::Window| {
         gtk::prelude::GtkWindowExt::focus(w)
```

Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: clean.

- [x] **Step 3: Look at it under Xvfb**

```bash
tools/xvfb/shot.sh view --dev-open target/fixtures/r1.md
grep -iE 'gtk-(warning|critical)' shots/view.log
```
Expected: the `grep` prints nothing. In `shots/view.png` the raw text sits
over these, compared with board R1:
- a grey quote box, then blue, green, yellow and red callout boxes
- a grey code box, with "bash" at its top right
- tag pills behind `#homelab` and `#todo/later`, and a pill behind
  `` `inline code` ``
- "•" over each `-`, and "◦" for the nested items.

- [x] **Step 4: Commit**

```bash
git add crates/burrow
git commit -m "feat(editor): LiveView with clamped iters, centred column, decorations (ED-01, ED-08, ED-09, G1-G3)"
```

### Task 11: `LiveEditor`: tags, restyle and reveal (ED-01, ED-03, ED-05, ED-07, THEME-01, THEME-03)

The controller. This task restyles the whole note on every change, which
the spike measured at about 120 ms for 5,000 lines. Task 18 makes it
incremental, reusing `restyle_lines` unchanged.

**Verification:** container-verified. Under Xvfb, `r1.md` renders like
board R1's "Rendered" column:
- headings, inline styles, links, pills and bullets
- callouts with their icons
- a code block with its label.

`--cursor 12:8` reveals `**bold**` only. `--raw`, and a real Ctrl+M key
press via `drive.sh`, both show every marker and the raw front matter.
`--dark` renders the dark palette on a dark view.

**Files:**
- Create: `crates/burrow/src/editor/tags.rs`
- Modify: `crates/burrow/src/editor/mod.rs` (the controller),
  `crates/burrow/src/editor/view.rs` (callout icons),
  `crates/burrow/src/dev/window.rs`, `crates/burrow/src/style.css`

**Interfaces:**
- Consumes:
  - `LiveView` (Task 10) and `palette::current()` (Task 9)
  - `parse`, `active_elements`, `Cursor` and `Caret` (Tasks 2, 6).
- Produces:
  - `editor::LiveEditor` (`Clone`). Methods: `new(base_dir: PathBuf)`,
    `view() -> &LiveView`, `buffer() -> &sourceview5::Buffer`,
    `base_dir()`, `load(&str)`, `text() -> String`,
    `first_body_pos() -> Pos`, `place_cursor(Pos)`, `cursor_pos() -> Pos`,
    `set_raw(bool)`, `raw()`, `reparse_now() -> Timing`, `active_count()`
    and `with_model(FnOnce(&Model) -> R)`.
  - `editor::Timing { parse_us, style_us }`
  - `editor::tags::{Tags, TASK_INDENT, ICON_INDENT, monospace_family}`.
    `Tags` has these public tags: `body`, `blank`, `table_raw`, `task_line`,
    `callout_room`, `marker`, `ghost`, `collapse` and `hidden`.
  - `LiveView::set_callout_icons(Vec<(Pos, CalloutKind)>)` and
    `view::callout_icon(CalloutKind) -> &str`.
  - Internal, for later tasks: `Inner::restyle_lines(first, last)`,
    `Inner::update_active()`, `Inner::refresh_decos()`,
    `Inner::room(&State, i)` and `Inner::cursor() -> Cursor`.

**Decisions made here (none changes behaviour the spec defines):**
- **Bullets:** a bullet's `-` gets the `ghost` tag (foreground alpha 1/65535,
  because Pango treats 0 as unset) instead of `hidden`. The drawn "•" covers
  it, so list text never shifts and the cursor never skips it.
- **Blank lines** get a `blank` tag (scale 0.55), which approximates the
  mockups' 14 px paragraph gap. Heading `pixels-above` values are reduced
  to match.
- **No style scheme:** the buffer has none. GtkSourceView's default scheme
  paints a fixed light background, which broke `--dark` in the first run.
- **Icons:** Adwaita's `dialog-information-symbolic` is now a bulb. So
  notes use `help-about-symbolic` (the circled "i"), tips use
  `emoji-objects-symbolic` (a bulb), warnings use
  `dialog-warning-symbolic` and dangers use `dialog-error-symbolic`.
- **Room for widgets:** a task's line and a callout's title line get extra
  left margin (`task_line`, `callout_room`) only while their markers are
  hidden. So revealed syntax starts where the checkbox or icon was, as on
  R1.
- **Dead code:** `#![allow(dead_code)]` sits at the top of `editor/mod.rs`,
  because `burrow` is a binary and later tasks call the rest of the API.
  Task 21 removes it.

- [x] **Step 1: Write the tags**

`crates/burrow/src/editor/tags.rs`:
```rust
//! One `GtkTextTag` per render style (spec ED-07, THEME-01, THEME-03).
//!
//! Tags are created once per buffer and never removed. Colours come from the
//! palette and are re-applied when the style or accent changes; margins
//! follow the text column.

use super::palette::Palette;
use super::view::BLOCK_INSET;
use burrow_core::markdown::{CalloutKind, Style};
use relm4::gtk::{self, gdk, pango, prelude::*};

/// Extra left margin on task lines, where the checkbox sits (ED-07).
pub const TASK_INDENT: i32 = 28;
/// Extra left margin on a callout's title line, where its icon sits.
pub const ICON_INDENT: i32 = 24;

/// Heading sizes relative to the 12 pt body, from the mockups' 16 px body:
/// H1 27 px, H2 21 px, H3 18 px.
const HEADING_SCALE: [f64; 6] = [1.69, 1.31, 1.125, 1.0, 1.0, 0.9];
const HEADING_WEIGHT: [i32; 6] = [800, 700, 700, 700, 700, 700];
/// Space above headings, on top of the blank line before them.
const HEADING_ABOVE: [i32; 6] = [8, 10, 6, 4, 4, 4];
const HEADING_BELOW: [i32; 6] = [8, 8, 6, 4, 4, 4];

fn callout_index(k: CalloutKind) -> usize {
    match k {
        CalloutKind::Note => 0,
        CalloutKind::Tip => 1,
        CalloutKind::Warning => 2,
        CalloutKind::Danger => 3,
    }
}

pub struct Tags {
    pub body: gtk::TextTag,
    headings: Vec<gtk::TextTag>,
    strong: gtk::TextTag,
    emph: gtk::TextTag,
    strike: gtk::TextTag,
    highlight: gtk::TextTag,
    code: gtk::TextTag,
    link: gtk::TextTag,
    wikilink: gtk::TextTag,
    tag: gtk::TextTag,
    quote: gtk::TextTag,
    callouts: Vec<gtk::TextTag>,
    callout_titles: Vec<gtk::TextTag>,
    codeblock: gtk::TextTag,
    block_first: gtk::TextTag,
    block_last: gtk::TextTag,
    task_done: gtk::TextTag,
    list_marker: gtk::TextTag,
    front_matter: gtk::TextTag,
    /// A revealed table, in monospace so its columns line up (ED-12).
    pub table_raw: gtk::TextTag,
    /// Room for a task's checkbox (ED-19).
    pub task_line: gtk::TextTag,
    /// Room for a callout's icon on its title line (ED-07).
    pub callout_room: gtk::TextTag,
    /// Revealed syntax: the dim monospace style (board R1).
    pub marker: gtk::TextTag,
    /// A list bullet's `-` while the drawn bullet covers it.
    pub ghost: gtk::TextTag,
    /// An empty line between blocks: shorter than a text line, like the
    /// mockups' 14 px paragraph gap.
    pub blank: gtk::TextTag,
    /// A newline that only carries a widget's reserved space (§6.1 G7).
    pub collapse: gtk::TextTag,
    /// Hidden syntax (ED-01).
    pub hidden: gtk::TextTag,
    all: Vec<gtk::TextTag>,
}

impl Tags {
    pub fn new(table: &gtk::TextTagTable) -> Self {
        let mut all = Vec::new();
        // Creation order is priority order: later tags win.
        let mut add = |b: gtk::TextTag| {
            table.add(&b);
            all.push(b.clone());
            b
        };
        let t = gtk::TextTag::builder;
        let body = add(t().line_height(1.5).build());
        let blank = add(t().scale(0.55).build());
        let headings = (0..6)
            .map(|i| {
                add(t()
                    .weight(HEADING_WEIGHT[i])
                    .scale(HEADING_SCALE[i])
                    .line_height(1.3)
                    .pixels_above_lines(HEADING_ABOVE[i])
                    .pixels_below_lines(HEADING_BELOW[i])
                    .build())
            })
            .collect();
        let strong = add(t().weight(700).build());
        let emph = add(t().style(pango::Style::Italic).build());
        let strike = add(t().strikethrough(true).build());
        let highlight = add(t().build());
        let code = add(t().scale(0.875).build());
        let link = add(t().underline(pango::Underline::Single).build());
        let wikilink = add(t().weight(500).build());
        let tag = add(t().weight(500).scale(0.875).build());
        let quote = add(t().build());
        let callouts = (0..4).map(|_| add(t().build())).collect();
        let callout_titles = (0..4).map(|_| add(t().weight(700).build())).collect();
        let codeblock = add(t().scale(0.84).line_height(1.6).build());
        let block_first = add(t().pixels_above_lines(12).build());
        let block_last = add(t().pixels_below_lines(12).build());
        let task_done = add(t().build());
        let list_marker = add(t().build());
        let front_matter = add(t().scale(0.875).build());
        let table_raw = add(t().line_height(1.75).build());
        let task_line = add(t().build());
        let callout_room = add(t().build());
        let marker = add(t()
            .scale(0.875)
            .weight(400)
            .style(pango::Style::Normal)
            .strikethrough(false)
            .underline(pango::Underline::None)
            .build());
        // Pango treats a foreground alpha of 0 as "unset", so use the
        // smallest alpha it accepts (1/65535).
        let ghost = add(t()
            .foreground_rgba(&gdk::RGBA::new(0.0, 0.0, 0.0, 1.0 / 65535.0))
            .build());
        let collapse = add(t().size_points(1.0).line_height(0.1).build());
        let hidden = add(t().invisible(true).build());
        Self {
            body,
            blank,
            headings,
            strong,
            emph,
            strike,
            highlight,
            code,
            link,
            wikilink,
            tag,
            quote,
            callouts,
            callout_titles,
            codeblock,
            block_first,
            block_last,
            task_done,
            list_marker,
            front_matter,
            table_raw,
            task_line,
            callout_room,
            marker,
            ghost,
            collapse,
            hidden,
            all,
        }
    }

    /// Every tag, for clearing a span.
    pub fn all(&self) -> &[gtk::TextTag] {
        &self.all
    }

    pub fn for_style(&self, s: Style) -> &gtk::TextTag {
        match s {
            Style::Heading(l) => &self.headings[(l.clamp(1, 6) - 1) as usize],
            Style::Strong => &self.strong,
            Style::Emph => &self.emph,
            Style::Strike => &self.strike,
            Style::Highlight => &self.highlight,
            Style::InlineCode => &self.code,
            Style::Link => &self.link,
            Style::WikiLink => &self.wikilink,
            Style::Tag => &self.tag,
            Style::Quote => &self.quote,
            Style::Callout(k) => &self.callouts[callout_index(k)],
            Style::CalloutTitle(k) => &self.callout_titles[callout_index(k)],
            Style::CodeBlock => &self.codeblock,
            Style::BlockFirst => &self.block_first,
            Style::BlockLast => &self.block_last,
            Style::TaskDone => &self.task_done,
            Style::ListMarker => &self.list_marker,
            Style::FrontMatter => &self.front_matter,
        }
    }

    /// Colours from the palette (THEME-01). Called at start-up and whenever
    /// the style or the accent colour changes.
    pub fn apply_palette(&self, p: &Palette) {
        let fg = |t: &gtk::TextTag, c: &gdk::RGBA| t.set_foreground_rgba(Some(c));
        fg(&self.strike, &p.dim);
        self.highlight.set_background_rgba(Some(&p.highlight_bg));
        fg(&self.link, &p.accent_text);
        fg(&self.wikilink, &p.accent_text);
        fg(&self.tag, &p.accent_text);
        fg(&self.quote, &p.dim);
        for k in [
            CalloutKind::Note,
            CalloutKind::Tip,
            CalloutKind::Warning,
            CalloutKind::Danger,
        ] {
            fg(&self.callout_titles[callout_index(k)], &p.callout(k).fg);
        }
        fg(&self.task_done, &p.dim);
        fg(&self.list_marker, &p.dim);
        fg(&self.front_matter, &p.syntax);
        fg(&self.marker, &p.syntax);
    }

    /// The system monospace family, for code and raw syntax (THEME-03).
    pub fn set_monospace(&self, family: &str) {
        for t in [
            &self.code,
            &self.codeblock,
            &self.front_matter,
            &self.marker,
            &self.table_raw,
        ] {
            t.set_family(Some(family));
        }
    }

    /// Follow the text column: boxes are inset by `BLOCK_INSET` inside it,
    /// and task lines leave room for the checkbox. Tag margins replace the
    /// view's, so they must be absolute.
    pub fn set_margin(&self, m: i32) {
        let inset = m + BLOCK_INSET;
        for t in self.callouts.iter().chain([&self.quote, &self.codeblock]) {
            t.set_left_margin(inset);
            t.set_right_margin(inset);
        }
        self.task_line.set_left_margin(m + TASK_INDENT);
        self.callout_room.set_left_margin(inset + ICON_INDENT);
        self.callout_room.set_right_margin(inset);
    }
}

/// The family of the system monospace font, from libadwaita (THEME-03).
pub fn monospace_family() -> String {
    let name = relm4::adw::StyleManager::default().monospace_font_name();
    pango::FontDescription::from_string(&name)
        .family()
        .map(|f| f.to_string())
        .unwrap_or_else(|| "Monospace".into())
}
```

- [x] **Step 2: Write the controller**

`crates/burrow/src/editor/mod.rs`:
```rust
//! The live Markdown editor (spec §6): `LiveView` plus its controller.
//!
//! The buffer always holds exactly the file's text (ED-01). Styling is tags;
//! syntax hides with an invisible tag unless its element is active (ED-03).

// `burrow` is a binary, so editor API that only later tasks and milestones
// call (developer modes, the window in milestone 3) counts as dead code.
// Task 21 removes this once everything is wired.
#![allow(dead_code)]

pub mod palette;
pub mod tags;
pub mod view;

use burrow_core::markdown::{
    BlockKind, Caret, Cursor, Deco, ElementKind, Model, Pos, Range, active_elements, parse,
};
use relm4::adw;
use relm4::gtk::{self, glib, prelude::*};
use sourceview5::prelude::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Instant;
use tags::Tags;
use view::LiveView;

/// How long the last re-parse and restyle took, in microseconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct Timing {
    pub parse_us: u128,
    pub style_us: u128,
}

#[derive(Default)]
struct State {
    model: Model,
    /// One flag per model element: are its markers showing? (ED-03)
    active: Vec<bool>,
    /// Show Markdown Syntax (ED-06).
    raw: bool,
    /// A re-parse is queued at `HIGH_IDLE`.
    scheduled: bool,
    timing: Timing,
}

struct Inner {
    view: LiveView,
    buffer: sourceview5::Buffer,
    tags: Tags,
    /// The note's folder, for resolving images (Task 15).
    base_dir: PathBuf,
    state: RefCell<State>,
}

/// The editor controller. Cheap to clone; clones share one editor.
#[derive(Clone)]
pub struct LiveEditor {
    inner: Rc<Inner>,
}

impl LiveEditor {
    pub fn new(base_dir: PathBuf) -> Self {
        let buffer = sourceview5::Buffer::new(None::<&gtk::TextTagTable>);
        // No language, no highlighting: Burrow's tags do the styling (ED-01).
        buffer.set_language(None);
        buffer.set_highlight_syntax(false);
        buffer.set_highlight_matching_brackets(false);
        // No style scheme: GtkSourceView's default one paints a fixed light
        // background, so dark mode would break (THEME-01). Without it the
        // view takes libadwaita's colours.
        buffer.set_style_scheme(None::<&sourceview5::StyleScheme>);
        let tags = Tags::new(&buffer.tag_table());
        tags.set_monospace(&tags::monospace_family());
        let view = LiveView::new(&buffer);
        let inner = Rc::new(Inner {
            view,
            buffer,
            tags,
            base_dir,
            state: RefCell::default(),
        });
        inner.apply_palette();

        let w = Rc::downgrade(&inner);
        inner.buffer.connect_changed(move |_| {
            if let Some(i) = w.upgrade() {
                Inner::schedule(&i);
            }
        });
        let w = Rc::downgrade(&inner);
        inner
            .buffer
            .connect_notify_local(Some("cursor-position"), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.update_active();
                }
            });
        let w = Rc::downgrade(&inner);
        inner.buffer.connect_mark_set(move |b, _, mark| {
            if mark == &b.selection_bound()
                && let Some(i) = w.upgrade()
            {
                i.update_active();
            }
        });
        let w = Rc::downgrade(&inner);
        inner.view.connect_margin_changed(move |m| {
            if let Some(i) = w.upgrade() {
                i.tags.set_margin(m);
            }
        });
        // THEME-01: re-colour when the style or the accent changes.
        let sm = adw::StyleManager::default();
        for prop in ["dark", "accent-color"] {
            let w = Rc::downgrade(&inner);
            sm.connect_notify_local(Some(prop), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.apply_palette();
                }
            });
        }
        Self { inner }
    }

    pub fn view(&self) -> &LiveView {
        &self.inner.view
    }

    pub fn buffer(&self) -> &sourceview5::Buffer {
        &self.inner.buffer
    }

    pub fn base_dir(&self) -> &std::path::Path {
        &self.inner.base_dir
    }

    /// Replace the text (not undoable), style it, and put the cursor at the
    /// first body position (ED-05).
    pub fn load(&self, text: &str) {
        let b = &self.inner.buffer;
        b.begin_irreversible_action();
        b.set_text(text);
        b.end_irreversible_action();
        self.inner.reparse_now();
        let first = self.first_body_pos();
        self.place_cursor(first);
    }

    /// The buffer's exact text, hidden syntax included.
    pub fn text(&self) -> String {
        let b = &self.inner.buffer;
        b.text(&b.start_iter(), &b.end_iter(), true).to_string()
    }

    /// The first position after the front matter, or the start.
    pub fn first_body_pos(&self) -> Pos {
        let st = self.inner.state.borrow();
        st.model.front_matter.map_or(Pos::new(0, 0), |r| r.end)
    }

    pub fn place_cursor(&self, p: Pos) {
        let it = self.inner.view.iter_at(p);
        self.inner.buffer.place_cursor(&it);
    }

    pub fn cursor_pos(&self) -> Pos {
        let b = &self.inner.buffer;
        to_pos(&b.iter_at_mark(&b.get_insert()))
    }

    /// Show Markdown Syntax (ED-06): every marker visible.
    pub fn set_raw(&self, raw: bool) {
        self.inner.state.borrow_mut().raw = raw;
        self.inner.reparse_now();
    }

    pub fn raw(&self) -> bool {
        self.inner.state.borrow().raw
    }

    /// Re-parse and restyle now, as the idle handler would.
    pub fn reparse_now(&self) -> Timing {
        self.inner.reparse_now()
    }

    pub fn active_count(&self) -> usize {
        self.inner
            .state
            .borrow()
            .active
            .iter()
            .filter(|a| **a)
            .count()
    }

    /// Read the current model.
    pub fn with_model<R>(&self, f: impl FnOnce(&Model) -> R) -> R {
        f(&self.inner.state.borrow().model)
    }
}

fn to_pos(it: &gtk::TextIter) -> Pos {
    Pos::new(it.line(), it.line_index())
}

impl Inner {
    fn iter(&self, p: Pos) -> gtk::TextIter {
        self.view.iter_at(p)
    }

    fn apply(&self, tag: &gtk::TextTag, r: Range) {
        self.buffer
            .apply_tag(tag, &self.iter(r.start), &self.iter(r.end));
    }

    fn unapply(&self, tag: &gtk::TextTag, r: Range) {
        self.buffer
            .remove_tag(tag, &self.iter(r.start), &self.iter(r.end));
    }

    fn apply_palette(&self) {
        let p = palette::current();
        self.tags.apply_palette(&p);
        self.view.set_palette(p);
    }

    fn schedule(this: &Rc<Self>) {
        let mut st = this.state.borrow_mut();
        if st.scheduled {
            return;
        }
        st.scheduled = true;
        // HIGH_IDLE runs before GTK paints the next frame, so typed
        // characters never show unstyled (PERF-01).
        let w: Weak<Self> = Rc::downgrade(this);
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            if let Some(i) = w.upgrade() {
                i.reparse_now();
            }
            glib::ControlFlow::Break
        });
    }

    fn text(&self) -> String {
        let b = &self.buffer;
        b.text(&b.start_iter(), &b.end_iter(), true).to_string()
    }

    fn reparse_now(&self) -> Timing {
        let t0 = Instant::now();
        let model = parse(&self.text());
        let t1 = Instant::now();
        let active = active_elements(&model, self.cursor());
        {
            let mut st = self.state.borrow_mut();
            st.scheduled = false;
            st.model = model;
            st.active = active;
        }
        self.restyle_lines(0, self.buffer.line_count() - 1);
        self.refresh_decos();
        let timing = Timing {
            parse_us: (t1 - t0).as_micros(),
            style_us: t1.elapsed().as_micros(),
        };
        self.state.borrow_mut().timing = timing;
        timing
    }

    /// The cursor or selection, as the reveal rules see it.
    fn cursor(&self) -> Cursor {
        let b = &self.buffer;
        let c = b.iter_at_mark(&b.get_insert());
        let s = b.iter_at_mark(&b.selection_bound());
        if c == s {
            let mut start = c;
            start.set_line_offset(0);
            let mut end = c;
            if !end.ends_line() {
                end.forward_to_line_end();
            }
            let line = b.slice(&start, &end, true);
            Cursor::Caret(Caret::new(to_pos(&c), &line))
        } else {
            Cursor::Selection(to_pos(&c), to_pos(&s))
        }
    }

    /// Whether element `i`'s markers show (ED-03, ED-06).
    fn shown(st: &State, i: usize) -> bool {
        st.raw || st.active.get(i).copied().unwrap_or(false)
    }

    /// The tag that hides element `i`'s markers. A bullet's `-` turns
    /// transparent instead, so the drawn bullet takes its place (ED-07).
    fn hiding_tag(&self, st: &State, i: usize) -> &gtk::TextTag {
        if st.model.elements[i].kind == ElementKind::ListItem {
            &self.tags.ghost
        } else {
            &self.tags.hidden
        }
    }

    /// Extra room some elements need while their markers are hidden: a
    /// task's checkbox, a callout's icon. Returns the tag and the line.
    fn room(&self, st: &State, i: usize) -> Option<(&gtk::TextTag, Range)> {
        let el = &st.model.elements[i];
        let tag = match el.kind {
            ElementKind::Task => &self.tags.task_line,
            ElementKind::Callout => &self.tags.callout_room,
            _ => return None,
        };
        let l = el.range.start.line;
        Some((tag, Range::new(Pos::new(l, 0), Pos::new(l + 1, 0))))
    }

    /// Restyle lines `first..=last` from scratch: clear every tag there,
    /// then apply the model's styles and markers, clipped to those lines.
    fn restyle_lines(&self, first: i32, last: i32) {
        let span = Range::new(Pos::new(first, 0), Pos::new(last + 1, 0));
        let (s, e) = (self.iter(span.start), self.iter(span.end));
        for t in self.tags.all() {
            self.buffer.remove_tag(t, &s, &e);
        }
        self.buffer.apply_tag(&self.tags.body, &s, &e);
        let mut it = s;
        while it < e {
            if it.ends_line() && !it.is_end() {
                let mut next = it;
                next.forward_line();
                self.buffer.apply_tag(&self.tags.blank, &it, &next);
            }
            if !it.forward_line() {
                break;
            }
        }
        let st = self.state.borrow();
        let clip = |r: &Range| -> Option<Range> {
            let a = r.start.max(span.start);
            let b = r.end.min(span.end);
            (a < b).then(|| Range::new(a, b))
        };
        for (style, r) in &st.model.styles {
            if let Some(r) = clip(r) {
                self.apply(self.tags.for_style(*style), r);
            }
        }
        for (i, el) in st.model.elements.iter().enumerate() {
            if el.range.end < span.start || el.range.start > span.end {
                continue;
            }
            let hide = !Self::shown(&st, i);
            for m in el.markers.iter().filter_map(clip) {
                self.apply(&self.tags.marker, m);
                if hide {
                    self.apply(self.hiding_tag(&st, i), m);
                }
            }
            if hide
                && let Some((tag, r)) = self.room(&st, i)
                && let Some(r) = clip(&r)
            {
                self.apply(tag, r);
            }
        }
    }

    /// Recompute the active set after a cursor or selection change, and
    /// show or hide only the markers that changed (PERF-04).
    fn update_active(&self) {
        let new = {
            let st = self.state.borrow();
            if st.scheduled {
                return; // a re-parse is coming and recomputes everything
            }
            active_elements(&st.model, self.cursor())
        };
        let changed: Vec<usize> = {
            let st = self.state.borrow();
            new.iter()
                .zip(&st.active)
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(i, _)| i)
                .collect()
        };
        if changed.is_empty() {
            return;
        }
        self.state.borrow_mut().active = new;
        let st = self.state.borrow();
        let mut decos_changed = false;
        for &i in &changed {
            let el = &st.model.elements[i];
            let tag = self.hiding_tag(&st, i);
            let shown = Self::shown(&st, i);
            for m in &el.markers {
                if shown {
                    self.unapply(tag, *m);
                } else {
                    self.apply(tag, *m);
                }
            }
            if let Some((room, r)) = self.room(&st, i) {
                if shown {
                    self.unapply(room, r);
                } else {
                    self.apply(room, r);
                }
            }
            decos_changed |= matches!(
                el.kind,
                ElementKind::ListItem
                    | ElementKind::Rule
                    | ElementKind::CodeBlock
                    | ElementKind::Callout
            );
        }
        drop(st);
        if decos_changed {
            self.refresh_decos();
        }
    }

    /// Decorations for the view, minus those whose syntax is showing: a
    /// revealed bullet shows its `-`, a revealed rule its `---`, and a
    /// revealed code block its fence instead of the language label.
    fn refresh_decos(&self) {
        let st = self.state.borrow();
        let shown_at = |kind: ElementKind, line: i32, col: Option<i32>| {
            st.model.elements.iter().enumerate().any(|(i, e)| {
                e.kind == kind
                    && e.range.start.line == line
                    && col.is_none_or(|c| e.range.start.col == c)
                    && Self::shown(&st, i)
            })
        };
        let decos: Vec<Deco> = st
            .model
            .decos
            .iter()
            .filter(|d| match d {
                Deco::Bullet { at, .. } => !shown_at(ElementKind::ListItem, at.line, Some(at.col)),
                Deco::Rule { line } => !shown_at(ElementKind::Rule, *line, None),
                Deco::CodeLang { line, .. } => !shown_at(ElementKind::CodeBlock, line - 1, None),
                _ => true,
            })
            .cloned()
            .collect();
        // A hidden callout's icon goes where its title text starts.
        let icons = st
            .model
            .elements
            .iter()
            .enumerate()
            .filter(|(i, e)| e.kind == ElementKind::Callout && !Self::shown(&st, *i))
            .filter_map(|(_, e)| {
                let line = e.range.start.line;
                let kind = st.model.decos.iter().find_map(|d| match d {
                    Deco::Block {
                        kind: BlockKind::Callout(k),
                        first,
                        ..
                    } if *first == line => Some(*k),
                    _ => None,
                })?;
                Some((e.markers.first()?.end, kind))
            })
            .collect();
        drop(st);
        self.view.set_decos(decos);
        self.view.set_callout_icons(icons);
    }
}
```

- [x] **Step 3: Draw callout icons in the view**

`crates/burrow/src/editor/view.rs`:
```diff
--- a/crates/burrow/src/editor/view.rs
+++ b/crates/burrow/src/editor/view.rs
@@ -9,7 +9,7 @@
 //! - The text column is centred, with a maximum width (ED-09).
 
 use super::palette::Palette;
-use burrow_core::markdown::{BlockKind, Deco, PillKind, Pos};
+use burrow_core::markdown::{BlockKind, CalloutKind, Deco, PillKind, Pos};
 use relm4::gtk::{self, gdk, glib, graphene, gsk, pango, prelude::*, subclass::prelude::*};
 use sourceview5::subclass::prelude::*;
 use std::cell::{Cell, RefCell};
@@ -61,6 +61,7 @@ mod imp {
     #[derive(Default)]
     pub struct LiveView {
         pub decos: RefCell<Vec<Deco>>,
+        pub icons: RefCell<Vec<(Pos, CalloutKind)>>,
         pub palette: RefCell<Option<Palette>>,
         pub line_width: Cell<LineWidth>,
         pub margin: Cell<i32>,
@@ -128,6 +129,12 @@ impl LiveView {
         self.queue_draw();
     }
 
+    /// Callout icons, each drawn before the title text at its position.
+    pub fn set_callout_icons(&self, icons: Vec<(Pos, CalloutKind)>) {
+        *self.imp().icons.borrow_mut() = icons;
+        self.queue_draw();
+    }
+
     pub fn set_palette(&self, palette: Palette) {
         *self.imp().palette.borrow_mut() = Some(palette);
         self.queue_draw();
@@ -288,6 +295,41 @@ impl LiveView {
                 }
             }
         }
+        let theme = gtk::IconTheme::for_display(&self.display());
+        for (at, kind) in self.imp().icons.borrow().iter() {
+            if at.line < first || at.line > last {
+                continue;
+            }
+            let r = self.pos_rect(&self.iter_at(*at));
+            let size = 16;
+            let icon = theme.lookup_icon(
+                callout_icon(*kind),
+                &[],
+                size,
+                self.scale_factor(),
+                gtk::TextDirection::None,
+                gtk::IconLookupFlags::empty(),
+            );
+            let x = margin + BLOCK_INSET;
+            let y = r.y() + (r.height() - size) / 2;
+            snapshot.save();
+            snapshot.translate(&graphene::Point::new(x as f32, y as f32));
+            icon.snapshot_symbolic(snapshot, size as f64, size as f64, &[pal.callout(*kind).fg]);
+            snapshot.restore();
+        }
+    }
+}
+
+/// The symbolic icon for a callout kind (ED-07).
+pub fn callout_icon(kind: CalloutKind) -> &'static str {
+    match kind {
+        // Adwaita's dialog-information is a bulb; help-about is the circled
+        // "i" the mockups show for notes.
+        CalloutKind::Note => "help-about-symbolic",
+        // The "objects" emoji icon is a bulb, as in the mockups.
+        CalloutKind::Tip => "emoji-objects-symbolic",
+        CalloutKind::Warning => "dialog-warning-symbolic",
+        CalloutKind::Danger => "dialog-error-symbolic",
     }
 }
 
```

- [x] **Step 4: Put the editor in the developer window, with Ctrl+M**

`crates/burrow/src/dev/window.rs`:
```diff
--- a/crates/burrow/src/dev/window.rs
+++ b/crates/burrow/src/dev/window.rs
@@ -1,13 +1,14 @@
 //! The developer window: one note in the editor, under a header bar.
 
 use super::args::{DevArgs, Mode};
-use crate::editor::palette;
+use crate::editor::LiveEditor;
 use crate::editor::view::LiveView;
 use crate::note_header::NoteHeader;
+use burrow_core::markdown::Pos;
 use relm4::adw::prelude::*;
 use relm4::prelude::*;
 use relm4::{adw, gtk};
-use sourceview5::prelude::*;
+use std::path::PathBuf;
 use std::time::Duration;
 
 pub struct DevWindow;
@@ -48,14 +49,13 @@ impl SimpleComponent for DevWindow {
             std::process::exit(2)
         });
 
-        let buffer = sourceview5::Buffer::new(None::<&gtk::TextTagTable>);
-        buffer.set_highlight_syntax(false);
-        buffer.set_text(&text);
-        // Task 11 replaces this with the live editor; for now, the raw text
-        // with the model's decorations drawn under it.
-        let view = LiveView::new(&buffer);
-        view.set_palette(palette::current());
-        view.set_decos(burrow_core::markdown::parse(&text).decos);
+        let base_dir = args.file.parent().map(PathBuf::from).unwrap_or_default();
+        let editor = LiveEditor::new(base_dir);
+        editor.load(&text);
+        if args.raw {
+            editor.set_raw(true);
+        }
+        let view = editor.view().clone();
         let scroller = gtk::ScrolledWindow::builder()
             .hscrollbar_policy(gtk::PolicyType::Never)
             .child(&view)
@@ -67,8 +67,11 @@ impl SimpleComponent for DevWindow {
             header.append_row(&spike_properties_row());
         }
         widgets.toolbar.set_content(Some(header.widget()));
-        buffer.place_cursor(&buffer.start_iter());
+        if let Some((line, col)) = args.cursor {
+            editor.place_cursor(Pos::new(line, col));
+        }
         view.grab_focus();
+        add_shortcuts(&root, &editor);
 
         if let Some(line) = args.scroll {
             let v = view.clone();
@@ -91,6 +94,23 @@ impl SimpleComponent for DevWindow {
     }
 }
 
+/// Window shortcuts the developer window needs (spec §14): Ctrl+M toggles
+/// Show Markdown Syntax (ED-06). Milestone 3's window takes these over.
+fn add_shortcuts(window: &adw::ApplicationWindow, editor: &LiveEditor) {
+    let ed = editor.clone();
+    let toggle = gtk::CallbackAction::new(move |_, _| {
+        ed.set_raw(!ed.raw());
+        gtk::glib::Propagation::Stop
+    });
+    let shortcuts = gtk::ShortcutController::new();
+    shortcuts.set_scope(gtk::ShortcutScope::Global);
+    shortcuts.add_shortcut(gtk::Shortcut::new(
+        gtk::ShortcutTrigger::parse_string("<Control>m"),
+        Some(toggle),
+    ));
+    window.add_controller(shortcuts);
+}
+
 /// A stand-in for one properties row (ED-24 spike): a key, and a value
 /// button that opens a popover.
 fn spike_properties_row() -> gtk::Box {
```

`crates/burrow/src/style.css`:
```css
/* Burrow's widget CSS. Colours are libadwaita named colours only (THEME-01). */

/* The editor: the system UI font at 12 pt (THEME-03), the cursor and the
   selection in the accent colour (THEME-01). */
textview.burrow-editor {
  font-size: 12pt;
  caret-color: @accent_color;
}
textview.burrow-editor > text > selection {
  background-color: alpha(@accent_bg_color, 0.25);
}

.note-title {
  font-size: 30px;
  font-weight: 800;
  padding: 0;
  margin-bottom: 10px;
  background: none;
  min-height: 0;
}
.spike-row { padding: 6px 0; }
.spike-row label.key { color: alpha(@view_fg_color, 0.62); }
```

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`
Expected: all pass; clean.

- [x] **Step 5: Check it under Xvfb, light, dark and raw**

```bash
tools/xvfb/shot.sh ed-light --dev-open target/fixtures/r1.md --cursor 12:8
tools/xvfb/shot.sh ed-dark --dev-open target/fixtures/r1.md --dark --scroll 22
tools/xvfb/shot.sh ed-raw --dev-open target/fixtures/r1.md --raw
tools/xvfb/drive.sh ed-ctrlm "click 400,500; key ctrl+m" --dev-open target/fixtures/r1.md
```
Expected, comparing each with board R1 (and R2 for `ed-dark`):
- **`ed-light`:** the front matter is gone. The headings are sized H1 > H2
  > H3. Only `**bold**` shows its asterisks (dim, monospace). Links are in
  the accent colour, the web link underlined, and the tags are pills.
- **`ed-dark`:** a dark view, with dark callout tints and light titles.
- **`ed-raw` and `ed-ctrlm`:** both show the front matter as dim monospace
  YAML, with every `#`, `**`, `[[` and `- [ ]` visible.

- [x] **Step 6: Commit**

```bash
git add crates/burrow
git commit -m "feat(editor): LiveEditor tags, reveal and raw mode in the dev window (ED-01, ED-03, ED-06, ED-07, THEME-01, THEME-03)"
```

### Task 12: Fidelity runner and cursor walks (TEST-02, FILE-03, G6)

From here on, every editor task ends by running `--fidelity` on
`r1.md` and on `docs/spike/home-server.md`. Later tasks add checks to it:
Task 14 the checkbox toggle, Task 16 moving through a table.

**Verification:** container-verified. On both notes:
```
PASS open keeps the text byte-identical
PASS reveal and hide sweep keeps the text
PASS typing then undoing restores the text
PASS copying a rendered line gives its raw Markdown
```
and `--nav target/fixtures/r1.md` printed:
```
nav up into front matter: start 6:0 -> 6:0 6:0 6:0
nav right through inline: start 12:4 -> 12:5 12:6 12:7 12:8 12:9 12:10 12:11 12:12
nav left out of wikilink: start 14:18 -> 14:17 14:16 14:15 14:14 14:13 14:12 14:11 14:10 14:9 14:8
nav down into table: start 45:0 -> 46:0 50:0 51:0 52:0 53:0 54:0
nav down into code block: start 41:0 -> 42:0 44:0 45:2 46:0 50:0
```
The walks step through every character of `**bold**` and `[[…]]` one at a
time, so reveal-on-adjacency works (G6). "down into table" lands on the
table's *last* line (50); Task 16 redirects that to the first row (ED-12).

**Files:**
- Create: `crates/burrow/src/dev/fidelity.rs`, `crates/burrow/src/dev/nav.rs`
- Modify: `crates/burrow/src/dev/mod.rs`, `crates/burrow/src/dev/window.rs`

**Interfaces:**
- Consumes: `LiveEditor` (Task 11).
- Produces:
  - `dev::fidelity::{Report, run(&LiveEditor, original: &str) -> Report}`.
    `Report` has `check(name, ok, why)` and `ok()`. Later tasks add checks
    as functions called from `run`.
  - `dev::nav::{run(&LiveEditor), walk(&LiveEditor, start, MovementStep,
    count, steps) -> Vec<Pos>}`
  - `window::run_mode`, which runs `--fidelity` and `--nav` 800 ms after
    start-up, then exits with code 0, or 1 if a fidelity check failed.

- [x] **Step 1: Write the fidelity runner**

`crates/burrow/src/dev/fidelity.rs`:
```rust
//! `burrow --fidelity FILE`: the headless fidelity checks (spec TEST-02).
//! Each check prints `PASS name` or `FAIL name: why`; the process exits 1
//! if any failed. Run it under Xvfb: `tools/xvfb/run.sh --fidelity FILE`.

use crate::editor::LiveEditor;
use burrow_core::markdown::{ElementKind, Pos};
use relm4::gtk::{self, prelude::*};

pub struct Report {
    failed: usize,
}

impl Report {
    pub fn new() -> Self {
        Self { failed: 0 }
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
pub fn run(ed: &LiveEditor, original: &str) -> Report {
    let mut r = Report::new();
    ed.load(original);
    r.check(
        "open keeps the text byte-identical",
        ed.text() == original,
        || "the buffer differs from the file".into(),
    );
    reveal_sweep(ed, original, &mut r);
    type_then_undo(ed, original, &mut r);
    copy_rendered_line(ed, &mut r);
    ed.load(original);
    r
}

/// FILE-03: revealing and hiding never change the text.
fn reveal_sweep(ed: &LiveEditor, original: &str, r: &mut Report) {
    let b = ed.buffer().clone();
    for line in 0..b.line_count() {
        for col in [0, 1, 2, 5, 9, 1000] {
            ed.place_cursor(Pos::new(line, col));
        }
        // Select the whole line, as a triple-click does.
        let s = ed.view().iter_at(Pos::new(line, 0));
        let e = ed.view().iter_at(Pos::new(line + 1, 0));
        b.select_range(&s, &e);
    }
    ed.set_raw(true);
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
    let lines = b.line_count();
    for i in 0..30 {
        let line = (i * 7919) % lines.max(1);
        let mut it = ed.view().iter_at(Pos::new(line, 1));
        b.begin_user_action();
        b.insert(&mut it, if i % 5 == 0 { "\n" } else { "a" });
        b.end_user_action();
        ed.reparse_now();
    }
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

/// Copying a rendered line puts its raw Markdown on the clipboard.
fn copy_rendered_line(ed: &LiveEditor, r: &mut Report) {
    let line = ed.with_model(|m| {
        m.elements
            .iter()
            .find(|e| matches!(e.kind, ElementKind::WikiLink | ElementKind::Inline))
            .map(|e| e.range.start.line)
    });
    let Some(line) = line else {
        println!("SKIP copy: no wikilink or inline style in this note");
        return;
    };
    let b = ed.buffer().clone();
    ed.place_cursor(Pos::new(0, 0));
    let s = ed.view().iter_at(Pos::new(line, 0));
    let e = ed.view().iter_at(Pos::new(line, i32::MAX));
    let raw = b.text(&s, &e, true).to_string();
    b.select_range(&s, &e);
    let clipboard = ed.view().clipboard();
    b.copy_clipboard(&clipboard);
    let ctx = gtk::glib::MainContext::default();
    let got = ctx.block_on(async move {
        clipboard
            .read_text_future()
            .await
            .ok()
            .flatten()
            .map(|g| g.to_string())
    });
    r.check(
        "copying a rendered line gives its raw Markdown",
        got.as_deref() == Some(raw.as_str()),
        || format!("line {line}: got {got:?}, want {raw:?}"),
    );
}
```

- [x] **Step 2: Write the cursor walks**

`crates/burrow/src/dev/nav.rs`:
```rust
//! `burrow --nav FILE`: move the cursor with GTK's own `move-cursor` signal
//! (what the arrow keys emit) from interesting places in the note, and print
//! where it went. Used to check §6.1 G6 handling (reveal on adjacency,
//! redirected entry into tables and front matter).

use crate::editor::LiveEditor;
use burrow_core::markdown::{ElementKind, Pos, Widget};
use relm4::gtk::{self, prelude::*};

/// Walk `steps` moves of `count` (in `step` units) from `start`, returning
/// the positions visited.
pub fn walk(
    ed: &LiveEditor,
    start: Pos,
    step: gtk::MovementStep,
    count: i32,
    steps: usize,
) -> Vec<Pos> {
    ed.place_cursor(start);
    (0..steps)
        .map(|_| {
            ed.view().emit_move_cursor(step, count, false);
            ed.cursor_pos()
        })
        .collect()
}

fn show(label: &str, start: Pos, path: &[Pos]) {
    let p: Vec<String> = path
        .iter()
        .map(|p| format!("{}:{}", p.line, p.col))
        .collect();
    println!(
        "nav {label}: start {}:{} -> {}",
        start.line,
        start.col,
        p.join(" ")
    );
}

pub fn run(ed: &LiveEditor) {
    let (first_body, inline, wiki, table, code) = ed.with_model(|m| {
        let find = |k: ElementKind| m.elements.iter().find(|e| e.kind == k).map(|e| e.range);
        let table = m.widgets.iter().find_map(|w| match w {
            Widget::Table { first_line, .. } => Some(*first_line),
            _ => None,
        });
        (
            m.front_matter.map(|r| r.end),
            find(ElementKind::Inline),
            find(ElementKind::WikiLink),
            table,
            find(ElementKind::CodeBlock),
        )
    });
    let lines = gtk::MovementStep::DisplayLines;
    let chars = gtk::MovementStep::VisualPositions;
    if let Some(p) = first_body {
        let start = Pos::new(p.line, 0);
        show(
            "up into front matter",
            start,
            &walk(ed, start, lines, -1, 3),
        );
    }
    if let Some(r) = inline {
        let start = Pos::new(r.start.line, (r.start.col - 1).max(0));
        show("right through inline", start, &walk(ed, start, chars, 1, 8));
    }
    if let Some(r) = wiki {
        let start = Pos::new(r.end.line, r.end.col + 1);
        show(
            "left out of wikilink",
            start,
            &walk(ed, start, chars, -1, 10),
        );
    }
    if let Some(l) = table {
        let start = Pos::new((l - 2).max(0), 0);
        show("down into table", start, &walk(ed, start, lines, 1, 6));
    }
    if let Some(r) = code {
        let start = Pos::new((r.start.line - 2).max(0), 0);
        show("down into code block", start, &walk(ed, start, lines, 1, 5));
    }
}
```

`crates/burrow/src/dev/mod.rs`:
```rust
//! Developer modes for milestone 2 (`burrow --dev-open FILE`, …). Milestone 3
//! replaces `--dev-open` with the vault UI; the others stay as test tools.

pub mod args;
pub mod fidelity;
pub mod nav;
pub mod window;
```

- [x] **Step 3: Run the modes from the window**

`crates/burrow/src/dev/window.rs`:
```diff
--- a/crates/burrow/src/dev/window.rs
+++ b/crates/burrow/src/dev/window.rs
@@ -81,6 +81,7 @@ impl SimpleComponent for DevWindow {
                 }
             });
         }
+        run_mode(&args, &editor, &text);
         if args.mode == Mode::Open && args.header_spike {
             let (v, h) = (view.clone(), header.clone());
             gtk::glib::timeout_add_local_once(Duration::from_millis(800), move || {
@@ -94,6 +95,32 @@ impl SimpleComponent for DevWindow {
     }
 }
 
+/// The headless modes run once the window has been laid out, print their
+/// results, and quit.
+fn run_mode(args: &DevArgs, editor: &LiveEditor, text: &str) {
+    let (ed, text, mode) = (editor.clone(), text.to_string(), args.mode);
+    if mode == Mode::Open {
+        return;
+    }
+    gtk::glib::timeout_add_local_once(Duration::from_millis(800), move || {
+        let code = match mode {
+            Mode::Fidelity => {
+                if super::fidelity::run(&ed, &text).ok() {
+                    0
+                } else {
+                    1
+                }
+            }
+            Mode::Nav => {
+                super::nav::run(&ed);
+                0
+            }
+            Mode::Bench | Mode::Open => 0,
+        };
+        std::process::exit(code);
+    });
+}
+
 /// Window shortcuts the developer window needs (spec §14): Ctrl+M toggles
 /// Show Markdown Syntax (ED-06). Milestone 3's window takes these over.
 fn add_shortcuts(window: &adw::ApplicationWindow, editor: &LiveEditor) {
```

Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: clean.

- [x] **Step 4: Run them under Xvfb**

```bash
tools/xvfb/run.sh --fidelity target/fixtures/r1.md | grep -E '^(PASS|FAIL|SKIP)'
tools/xvfb/run.sh --fidelity docs/spike/home-server.md | grep -E '^(PASS|FAIL|SKIP)'
tools/xvfb/run.sh --nav target/fixtures/r1.md | grep '^nav'
```
Expected: four `PASS` lines for each note, and the `nav` lines above.

- [x] **Step 5: Commit**

```bash
git add crates/burrow
git commit -m "test(editor): headless fidelity runner and cursor walks (TEST-02, FILE-03)"
```

### Task 13: Reveal on release, front-matter guard (ED-04, ED-05, ED-06)

Show Markdown Syntax (ED-06) already works since Task 11 (`set_raw`,
Ctrl+M, `--raw`). Remembering it in GSettings is milestone 3's (§12
storage), and so is the menu item (D4). This task adds the two behaviours
that keep the text from moving under the user:
- **ED-04, reveal on release:** an `EventControllerLegacy` in the capture
  phase sees every button press and release without claiming them. While a
  button is down, `update_active` records that a change is pending, and
  applies it on release.
- **ED-05, the front-matter guard:**
  - A cursor that lands in hidden front matter moves to the first body
    position. A selection that covers all of it (Ctrl+A) may stay.
  - A `delete-range` that reaches into it is stopped, unless it takes all
    of it.
  - Both are off in raw mode, and while a re-parse is pending (the model is
    stale then).

**Verification:** container-verified.
- `--fidelity` passes nine checks on `r1.md` and on `home-server.md`.
- A real press and release under `drive.sh` (`down`, `shot` while held,
  `up`) placed the cursor in `bold` with the asterisks still hidden, and
  revealed them only after the release.
- The first run showed two bugs, now fixed and noted in the code:
  - a stack overflow, when the model was stale and the guard kept moving
    the cursor
  - Ctrl+A was being clamped.

**Files:**
- Modify: `crates/burrow/src/editor/mod.rs`, `crates/burrow/src/dev/fidelity.rs`,
  `tools/xvfb/drive.sh`

**Interfaces:**
- Produces:
  - `LiveEditor::set_pointer_down(bool)`
  - `LiveEditor::active() -> Vec<bool>`
  - fidelity checks `front_matter_guard` and `deferred_reveal`
  - `drive.sh` actions `down X,Y`, `up` and `shot NAME`.
- **Known limit, logged for milestone 3:** the deletion guard also stops an
  *undo* that would delete inside the front matter. That can only happen
  after editing YAML in raw mode, then turning raw mode off and undoing.
  Milestone 3's document model owns undo history (ED-17) and should clear
  it on a raw-mode switch, or bypass the guard while undoing.

- [x] **Step 1: Write the failing fidelity checks**

Add `front_matter_guard` and `deferred_reveal` to
`crates/burrow/src/dev/fidelity.rs`. Change `type_then_undo` to type in the
body only, because the cursor can no longer enter hidden front matter:
```diff
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -43,9 +43,80 @@ pub fn run(ed: &LiveEditor, original: &str) -> Report {
     type_then_undo(ed, original, &mut r);
     copy_rendered_line(ed, &mut r);
     ed.load(original);
+    front_matter_guard(ed, original, &mut r);
+    ed.load(original);
+    deferred_reveal(ed, &mut r);
+    ed.load(original);
     r
 }
 
+/// ED-05: the cursor stays out of hidden front matter, and Backspace at
+/// the first body character can't delete into it.
+fn front_matter_guard(ed: &LiveEditor, original: &str, r: &mut Report) {
+    let Some(fm) = ed.with_model(|m| m.front_matter) else {
+        println!("SKIP front matter: this note has none");
+        return;
+    };
+    let body = ed.first_body_pos();
+    r.check(
+        "opening puts the cursor at the first body position",
+        ed.cursor_pos() == body,
+        || format!("cursor at {:?}, body starts at {body:?}", ed.cursor_pos()),
+    );
+    let inside = (fm.start.line..fm.end.line).all(|l| {
+        ed.place_cursor(Pos::new(l, 1));
+        ed.cursor_pos() == body
+    });
+    r.check(
+        "the cursor never rests in hidden front matter",
+        inside,
+        || "a cursor placed inside stayed there".into(),
+    );
+    ed.place_cursor(body);
+    ed.view().emit_backspace();
+    r.check(
+        "Backspace at the first body character is refused",
+        ed.text() == original,
+        || "the front matter changed".into(),
+    );
+    let b = ed.buffer().clone();
+    b.select_range(&b.start_iter(), &b.end_iter());
+    b.delete_selection(true, true);
+    let emptied = ed.text().is_empty();
+    b.undo();
+    r.check(
+        "deleting a selection that covers the front matter is allowed",
+        emptied && ed.text() == original,
+        || format!("emptied {emptied}, restored {}", ed.text() == original),
+    );
+}
+
+/// ED-04: with a button held, moving the cursor reveals nothing until the
+/// button is released.
+fn deferred_reveal(ed: &LiveEditor, r: &mut Report) {
+    let target = ed.with_model(|m| {
+        m.elements
+            .iter()
+            .position(|e| e.kind == ElementKind::Inline)
+            .map(|i| (i, m.elements[i].range))
+    });
+    let Some((i, range)) = target else {
+        println!("SKIP deferred reveal: no inline style in this note");
+        return;
+    };
+    ed.place_cursor(Pos::new(range.start.line + 1, 0));
+    ed.set_pointer_down(true);
+    ed.place_cursor(Pos::new(range.start.line, range.start.col + 3));
+    let held = ed.active()[i];
+    ed.set_pointer_down(false);
+    let released = ed.active()[i];
+    r.check(
+        "reveal waits for the button release",
+        !held && released,
+        || format!("active while held {held}, after release {released}"),
+    );
+}
+
 /// FILE-03: revealing and hiding never change the text.
 fn reveal_sweep(ed: &LiveEditor, original: &str, r: &mut Report) {
     let b = ed.buffer().clone();
@@ -70,9 +141,11 @@ fn reveal_sweep(ed: &LiveEditor, original: &str, r: &mut Report) {
 /// Typing in 30 places, then undoing everything, gives the original.
 fn type_then_undo(ed: &LiveEditor, original: &str, r: &mut Report) {
     let b = ed.buffer().clone();
-    let lines = b.line_count();
+    // Type in the body only: hidden front matter can't take the cursor.
+    let first = ed.first_body_pos().line;
+    let lines = (b.line_count() - first).max(1);
     for i in 0..30 {
-        let line = (i * 7919) % lines.max(1);
+        let line = first + (i * 7919) % lines;
         let mut it = ed.view().iter_at(Pos::new(line, 1));
         b.begin_user_action();
         b.insert(&mut it, if i % 5 == 0 { "\n" } else { "a" });
```

Run: `tools/xvfb/run.sh --fidelity target/fixtures/r1.md | grep -E '^(PASS|FAIL)'`
Expected: FAIL to compile (`set_pointer_down` and `active` don't exist yet).

- [x] **Step 2: Implement the pointer deferral and the guard**

`crates/burrow/src/editor/mod.rs`:
```diff
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -42,6 +42,10 @@ struct State {
     /// A re-parse is queued at `HIGH_IDLE`.
     scheduled: bool,
     timing: Timing,
+    /// A mouse button is down: reveal changes wait for its release (ED-04).
+    pointer_down: bool,
+    /// A reveal change was skipped while the button was down.
+    deferred: bool,
 }
 
 struct Inner {
@@ -104,6 +108,33 @@ impl LiveEditor {
                 i.update_active();
             }
         });
+        // ED-04: while a button is held (a click or a drag selection), the
+        // text mustn't shift under the pointer. A legacy controller sees
+        // presses and releases without claiming them, whoever handles them.
+        let pointer = gtk::EventControllerLegacy::new();
+        pointer.set_propagation_phase(gtk::PropagationPhase::Capture);
+        let w = Rc::downgrade(&inner);
+        pointer.connect_event(move |_, event| {
+            if let Some(i) = w.upgrade() {
+                match event.event_type() {
+                    gtk::gdk::EventType::ButtonPress => i.set_pointer_down(true),
+                    gtk::gdk::EventType::ButtonRelease => i.set_pointer_down(false),
+                    _ => {}
+                }
+            }
+            glib::Propagation::Proceed
+        });
+        inner.view.add_controller(pointer);
+        // ED-05: refuse deletions that cross into hidden front matter. The
+        // handler runs before the default one (delete-range is RUN_LAST).
+        let w = Rc::downgrade(&inner);
+        inner.buffer.connect_delete_range(move |b, s, e| {
+            if let Some(i) = w.upgrade()
+                && !i.deletion_allowed(s, e)
+            {
+                b.stop_signal_emission_by_name("delete-range");
+            }
+        });
         let w = Rc::downgrade(&inner);
         inner.view.connect_margin_changed(move |m| {
             if let Some(i) = w.upgrade() {
@@ -184,6 +215,17 @@ impl LiveEditor {
         self.inner.reparse_now()
     }
 
+    /// Hold back reveal changes while a mouse button is down (ED-04). The
+    /// editor calls this itself from its pointer events; tests call it too.
+    pub fn set_pointer_down(&self, down: bool) {
+        self.inner.set_pointer_down(down);
+    }
+
+    /// Which elements are active (one flag per model element).
+    pub fn active(&self) -> Vec<bool> {
+        self.inner.state.borrow().active.clone()
+    }
+
     pub fn active_count(&self) -> usize {
         self.inner
             .state
@@ -368,12 +410,83 @@ impl Inner {
 
     /// Recompute the active set after a cursor or selection change, and
     /// show or hide only the markers that changed (PERF-04).
+    fn set_pointer_down(&self, down: bool) {
+        let apply = {
+            let mut st = self.state.borrow_mut();
+            st.pointer_down = down;
+            !down && std::mem::take(&mut st.deferred)
+        };
+        if apply {
+            self.update_active();
+        }
+    }
+
+    /// The hidden front matter, unless Show Markdown Syntax is on.
+    /// None while a re-parse is pending, because the model is stale then.
+    fn hidden_front_matter(&self) -> Option<Range> {
+        let st = self.state.borrow();
+        if st.raw || st.scheduled {
+            None
+        } else {
+            st.model.front_matter
+        }
+    }
+
+    /// ED-05: a deletion may not reach into hidden front matter, unless it
+    /// takes all of it.
+    fn deletion_allowed(&self, s: &gtk::TextIter, e: &gtk::TextIter) -> bool {
+        let Some(fm) = self.hidden_front_matter() else {
+            return true;
+        };
+        let (a, b) = (to_pos(s).min(to_pos(e)), to_pos(s).max(to_pos(e)));
+        a >= fm.end || (a <= fm.start && b >= fm.end)
+    }
+
+    /// ED-05: a cursor inside hidden front matter moves to the first body
+    /// position. Returns true if it moved.
+    fn keep_cursor_out_of_front_matter(&self) -> bool {
+        let Some(fm) = self.hidden_front_matter() else {
+            return false;
+        };
+        let b = &self.buffer;
+        let insert = b.iter_at_mark(&b.get_insert());
+        let bound = b.iter_at_mark(&b.selection_bound());
+        if to_pos(&insert) >= fm.end {
+            return false;
+        }
+        // A selection over all of it (Ctrl+A) may start there.
+        let (a, z) = (
+            to_pos(&insert).min(to_pos(&bound)),
+            to_pos(&insert).max(to_pos(&bound)),
+        );
+        if a <= fm.start && z >= fm.end {
+            return false;
+        }
+        let body = self.iter(fm.end);
+        if insert == body {
+            return false; // already as far as it can go (end of buffer)
+        }
+        if insert == bound {
+            b.place_cursor(&body);
+        } else {
+            b.move_mark(&b.get_insert(), &body);
+        }
+        true
+    }
+
     fn update_active(&self) {
+        if self.keep_cursor_out_of_front_matter() {
+            return; // moving the cursor re-enters this
+        }
         let new = {
-            let st = self.state.borrow();
+            let mut st = self.state.borrow_mut();
             if st.scheduled {
                 return; // a re-parse is coming and recomputes everything
             }
+            if st.pointer_down {
+                st.deferred = true;
+                return;
+            }
             active_elements(&st.model, self.cursor())
         };
         let changed: Vec<usize> = {
```

- [x] **Step 3: Add press, release and mid-run screenshots to `drive.sh`**

```diff
--- a/tools/xvfb/drive.sh
+++ b/tools/xvfb/drive.sh
@@ -1,7 +1,8 @@
 #!/bin/sh
 # Open a note in the container, drive it with xdotool, then screenshot.
 # Usage: tools/xvfb/drive.sh NAME "ACTION; ACTION; ..." FILE-AND-OPTIONS...
-# Actions: click X,Y | type TEXT | key KEYS... | wait SECONDS
+# Actions: click X,Y | down X,Y | up | type TEXT | key KEYS... | wait SECONDS
+#          | shot NAME (an extra screenshot, to shots/NAME.png, mid-run)
 #   e.g. tools/xvfb/drive.sh title "click 300,110; type XYZ; key Tab; type QQ" \
 #          --dev-open docs/spike/home-server.md
 # Keys arrive only because the window is given X input focus first
@@ -20,6 +21,9 @@ timeout 1.5 tail -f /dev/null || true
 echo "$ACTIONS" | tr ";" "\n" | while read -r verb rest; do
   case "$verb" in
     click) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 1 ;;
+    down) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" mousedown 1 ;;
+    up) xdotool mouseup 1 ;;
+    shot) timeout 10 import -window "$W" "/src/shots/$rest.png" ;;
     type) xdotool type --delay 40 "$rest" ;;
     key) xdotool key --delay 40 $rest ;;
     wait) timeout "$rest" tail -f /dev/null || true ;;
```

- [x] **Step 4: Run the checks**

```bash
cargo clippy --workspace --all-targets -- -D warnings
for f in target/fixtures/r1.md docs/spike/home-server.md; do
  tools/xvfb/run.sh --fidelity $f | grep -E '^(PASS|FAIL|SKIP)'
done
tools/xvfb/drive.sh ed04 "down 125,366; wait 0.5; shot ed04-held; up" --dev-open target/fixtures/r1.md
```
Expected:
- 9 `PASS` lines per note, and no `FAIL`.
- `shots/ed04-held.png` shows "Some bold" with the cursor before "bold",
  and no asterisks.
- `shots/ed04.png` shows `**bold**` revealed.

If the coordinates miss the word (font metrics differ), take a `shot.sh`
of `r1.md` first and read the position of "bold" off it.

- [x] **Step 5: Commit**

```bash
git add crates/burrow tools/xvfb/drive.sh
git commit -m "feat(editor): reveal on release, front-matter cursor and deletion guard (ED-04, ED-05)"
```

### Task 14: Overlay pools, click routing and checkboxes (ED-19, ED-23, G4, G5, PERF-02)

**Verification:** container-verified.
- `--fidelity` adds two checks, and all 11 pass on both notes. A
  checkbox clicked through the hit-test changes exactly one character, and
  one undo restores it.
- A real `xdotool` click on a checkbox toggled it.
- Screenshots match A1's task rows, both at the top of a note and after
  scrolling 50 lines.

**Two GTK 4.24 findings came out of this task.** Record both in
`docs/editor-notes.md` in Task 19.
1. **Overlay children don't follow a top-margin change.**
   `gtk_text_view_set_top_margin` doesn't update the scroll offset GTK
   applies to overlay children. Until the next scroll they sit off by the
   change (104 px with the note header). The fix: on `notify::top-margin`,
   emit `value-changed` on the vertical adjustment, which makes the view
   recompute the offset. With that, an overlay positioned at
   `cursor_locations()` y (buffer coordinates) lines up at every scroll
   position. That's measured at scroll 0, 129 and back to 0.
2. **GTK validates line heights lazily.** Overlays positioned before
   validation drift once lines above them are measured. The adjustment's
   `changed` signal (its upper bound moves) is the cue to re-position.

**Files:**
- Create: `crates/burrow/src/editor/overlays.rs`
- Modify: `crates/burrow/src/editor/mod.rs`, `crates/burrow/src/editor/view.rs`,
  `crates/burrow/src/dev/fidelity.rs`

**Interfaces:**
- Consumes: `Widget::Task` (core); `Tags::task_line` and `TASK_INDENT`
  (Task 11).
- Produces:
  - `LiveEditor::task_count()` and `LiveEditor::click_nth_task(n) -> bool`
    (the latter goes through the real hit-test).
  - `LiveView::connect_width_changed(Fn(i32))`
  - Inside the editor module:
    - `overlays::Pools`, with `Slot::Task(k)`. Tasks 15 and 16 add
      `Slot::Image` and `Slot::Table`.
    - `Inner::{rebind_overlays, sync_widget, sync_widgets_of,
      position_overlays, overlay_at, activate_widget, toggle_task,
      toggle_task_at_cursor, schedule_position}`
    - `Inner::room()` now returns `(tag, range, wanted)`.
- **Behaviour:**
  - A checkbox shows while its marker is hidden, and in raw mode
    (Ben confirmed Q2, 2026-11-08).
  - Ctrl+Enter toggles the task on the cursor line (ED-23's keyboard
    equivalent; ED-17 in milestone 7 reuses it).
  - Overlays are positioned for the visible lines plus 40 lines either
    side, and only when something may have moved them. That means a
    re-parse, a reveal change, a width change, a top-margin change, a
    scroll, or the text height changing (PERF-02).

- [x] **Step 1: Write the failing fidelity check**

Add `checkbox_toggle` to `crates/burrow/src/dev/fidelity.rs`:
```diff
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -47,9 +47,41 @@ pub fn run(ed: &LiveEditor, original: &str) -> Report {
     ed.load(original);
     deferred_reveal(ed, &mut r);
     ed.load(original);
+    checkbox_toggle(ed, &mut r);
+    ed.load(original);
     r
 }
 
+/// ED-19: clicking a checkbox changes exactly one character, and one undo
+/// restores it.
+fn checkbox_toggle(ed: &LiveEditor, r: &mut Report) {
+    if ed.task_count() == 0 {
+        println!("SKIP checkbox: no tasks in this note");
+        return;
+    }
+    let before = ed.text();
+    let hit = ed.click_nth_task(0);
+    ed.reparse_now();
+    let after = ed.text();
+    let diff = before
+        .chars()
+        .zip(after.chars())
+        .filter(|(a, b)| a != b)
+        .count();
+    r.check(
+        "a checkbox click changes exactly one character",
+        hit && diff == 1 && before.len() == after.len(),
+        || format!("hit {hit}, {diff} characters changed"),
+    );
+    ed.buffer().undo();
+    ed.reparse_now();
+    r.check(
+        "one undo restores the checkbox",
+        ed.text() == before,
+        || "the text differs after undo".into(),
+    );
+}
+
 /// ED-05: the cursor stays out of hidden front matter, and Backspace at
 /// the first body character can't delete into it.
 fn front_matter_guard(ed: &LiveEditor, original: &str, r: &mut Report) {
```

- [x] **Step 2: Write the overlay pools**

`crates/burrow/src/editor/overlays.rs`:
```rust
//! Widgets floated over the text: task checkboxes (and, from Tasks 15 and
//! 16, images and tables).
//!
//! - GTK can't remove a text view's overlay children (§6.1 G4), so each
//!   kind of widget comes from a pool and is reused; spare ones are hidden.
//! - Overlay children never get clicks (§6.1 G5). A capture-phase click
//!   gesture on the view hit-tests them and acts for them, so they're
//!   display widgets only.
//! - Only overlays on visible lines are positioned, and only when something
//!   may have moved them (PERF-02).

use super::Inner;
use super::tags::TASK_INDENT;
use burrow_core::markdown::Widget;
use relm4::gtk::{self, graphene, prelude::*};

/// Lines beyond the visible ones that are positioned too, so widgets are
/// already in place when they scroll in.
const POSITION_SLACK: i32 = 40;

pub(super) struct TaskSlot {
    button: gtk::CheckButton,
    /// Last position given to `move_overlay`, to skip no-op moves.
    at: Option<(i32, i32)>,
}

/// The pools, and which slot each model widget is bound to.
#[derive(Default)]
pub(super) struct Pools {
    tasks: Vec<TaskSlot>,
    /// One entry per `model.widgets` entry.
    bound: Vec<Option<Slot>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Task(usize),
}

impl Inner {
    /// Bind every model widget to a pooled overlay, after a re-parse.
    pub(super) fn rebind_overlays(&self) {
        let widgets = self.state.borrow().model.widgets.clone();
        let mut pools = std::mem::take(&mut *self.overlays.borrow_mut());
        pools.bound.clear();
        let mut tasks = 0;
        for w in &widgets {
            let slot = match w {
                Widget::Task { checked, .. } => {
                    if tasks == pools.tasks.len() {
                        let button = gtk::CheckButton::new();
                        button.set_can_focus(false);
                        button.add_css_class("md-task");
                        self.view.add_overlay(&button, 0, 0);
                        pools.tasks.push(TaskSlot { button, at: None });
                    }
                    pools.tasks[tasks].button.set_active(*checked);
                    tasks += 1;
                    Some(Slot::Task(tasks - 1))
                }
                _ => None,
            };
            pools.bound.push(slot);
        }
        for spare in &pools.tasks[tasks..] {
            spare.button.set_visible(false);
        }
        *self.overlays.borrow_mut() = pools;
        for wi in 0..widgets.len() {
            self.sync_widget(wi);
        }
    }

    /// Show or hide widget `wi`'s overlay to match its element's state.
    pub(super) fn sync_widget(&self, wi: usize) {
        let st = self.state.borrow();
        let Some(w) = st.model.widgets.get(wi) else {
            return;
        };
        let pools = self.overlays.borrow();
        let el = w.element();
        match pools.bound.get(wi).copied().flatten() {
            Some(Slot::Task(k)) => {
                // ED-03: the checkbox becomes the raw `[ ]` while active.
                // ED-06: in raw mode it shows beside the raw marker.
                let active = st.active.get(el).copied().unwrap_or(false);
                pools.tasks[k].button.set_visible(st.raw || !active);
            }
            None => {}
        }
    }

    /// Re-sync the overlays of the widgets belonging to these elements.
    pub(super) fn sync_widgets_of(&self, elements: &[usize]) {
        let wis: Vec<usize> = {
            let st = self.state.borrow();
            st.model
                .widgets
                .iter()
                .enumerate()
                .filter(|(_, w)| elements.contains(&w.element()))
                .map(|(i, _)| i)
                .collect()
        };
        for wi in wis {
            self.sync_widget(wi);
        }
    }

    /// Move the overlays on (and near) the visible lines into place.
    pub(super) fn position_overlays(&self) {
        if self.view.width() <= 0 {
            return;
        }
        let (top, bottom) = self.view.visible_lines();
        let (top, bottom) = (top - POSITION_SLACK, bottom + POSITION_SLACK);
        let st = self.state.borrow();
        let mut pools = self.overlays.borrow_mut();
        for (wi, w) in st.model.widgets.iter().enumerate() {
            let Some(slot) = pools.bound.get(wi).copied().flatten() else {
                continue;
            };
            if let (Widget::Task { line, element, .. }, Slot::Task(k)) = (w, slot) {
                if *line < top || *line > bottom {
                    continue;
                }
                let start = st.model.elements[*element].range.start;
                let rect = self.view.pos_rect(&self.view.iter_at(start));
                let slot = &mut pools.tasks[k];
                let (_, h, _, _) = slot.button.measure(gtk::Orientation::Vertical, -1);
                let (_, bw, _, _) = slot.button.measure(gtk::Orientation::Horizontal, -1);
                let x = rect.x() - TASK_INDENT + (TASK_INDENT - bw) / 2 - 4;
                let y = rect.y() + (rect.height() - h) / 2;
                if slot.at != Some((x, y)) {
                    self.view.move_overlay(&slot.button, x, y);
                    slot.at = Some((x, y));
                }
            }
        }
    }

    /// The model widget whose visible overlay covers (x, y), in the view's
    /// widget coordinates (§6.1 G5).
    pub(super) fn overlay_at(&self, x: f64, y: f64) -> Option<usize> {
        let pools = self.overlays.borrow();
        let point = graphene::Point::new(x as f32, y as f32);
        pools.bound.iter().position(|slot| {
            let w: gtk::Widget = match slot {
                Some(Slot::Task(k)) => pools.tasks[*k].button.clone().upcast(),
                None => return false,
            };
            w.is_visible()
                && w.compute_bounds(&self.view)
                    .is_some_and(|b| b.contains_point(&point))
        })
    }

    /// What a click on widget `wi` does.
    pub(super) fn activate_widget(&self, wi: usize) {
        let is_task = matches!(
            self.state.borrow().model.widgets.get(wi),
            Some(Widget::Task { .. })
        );
        if is_task {
            self.toggle_task(wi);
        }
    }

    /// ED-19: toggle `[ ]`/`[x]` in the source: exactly one character, as
    /// one undo step.
    pub(super) fn toggle_task(&self, wi: usize) {
        let (symbol, checked) = match self.state.borrow().model.widgets.get(wi) {
            Some(Widget::Task {
                symbol, checked, ..
            }) => (*symbol, *checked),
            _ => return,
        };
        let mut a = self.iter(symbol);
        let mut b = a;
        b.forward_char();
        self.buffer.begin_user_action();
        self.buffer.delete(&mut a, &mut b);
        self.buffer.insert(&mut a, if checked { " " } else { "x" });
        self.buffer.end_user_action();
    }

    /// ED-23: Ctrl+Enter toggles the task on the cursor's line. Returns
    /// false when the line has no task.
    pub(super) fn toggle_task_at_cursor(&self) -> bool {
        let line = {
            let b = &self.buffer;
            b.iter_at_mark(&b.get_insert()).line()
        };
        let wi = self
            .state
            .borrow()
            .model
            .widgets
            .iter()
            .position(|w| matches!(w, Widget::Task { line: l, .. } if *l == line));
        match wi {
            Some(wi) => {
                self.toggle_task(wi);
                true
            }
            None => false,
        }
    }

    /// For tests: the model widget index of the `n`th task.
    pub(super) fn nth_task(&self, n: usize) -> Option<usize> {
        self.state
            .borrow()
            .model
            .widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| matches!(w, Widget::Task { .. }))
            .nth(n)
            .map(|(i, _)| i)
    }

    /// For tests: the centre of widget `wi`'s overlay, if it's showing.
    pub(super) fn overlay_centre(&self, wi: usize) -> Option<(f64, f64)> {
        let pools = self.overlays.borrow();
        let w: gtk::Widget = match pools.bound.get(wi).copied().flatten()? {
            Slot::Task(k) => pools.tasks[k].button.clone().upcast(),
        };
        if !w.is_visible() {
            return None;
        }
        let b = w.compute_bounds(&self.view)?;
        Some((
            (b.x() + b.width() / 2.0) as f64,
            (b.y() + b.height() / 2.0) as f64,
        ))
    }
}
```

- [x] **Step 3: Wire them into the controller and the view**

`crates/burrow/src/editor/mod.rs`:
```diff
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -8,6 +8,7 @@
 // Task 21 removes this once everything is wired.
 #![allow(dead_code)]
 
+mod overlays;
 pub mod palette;
 pub mod tags;
 pub mod view;
@@ -18,7 +19,7 @@ use burrow_core::markdown::{
 use relm4::adw;
 use relm4::gtk::{self, glib, prelude::*};
 use sourceview5::prelude::*;
-use std::cell::RefCell;
+use std::cell::{Cell, RefCell};
 use std::path::PathBuf;
 use std::rc::{Rc, Weak};
 use std::time::Instant;
@@ -55,6 +56,10 @@ struct Inner {
     /// The note's folder, for resolving images (Task 15).
     base_dir: PathBuf,
     state: RefCell<State>,
+    overlays: RefCell<overlays::Pools>,
+    /// An idle overlay-positioning pass is queued.
+    position_pending: Cell<bool>,
+    me: RefCell<Weak<Inner>>,
 }
 
 /// The editor controller. Cheap to clone; clones share one editor.
@@ -83,9 +88,86 @@ impl LiveEditor {
             tags,
             base_dir,
             state: RefCell::default(),
+            overlays: RefCell::default(),
+            position_pending: Cell::new(false),
+            me: RefCell::default(),
         });
+        *inner.me.borrow_mut() = Rc::downgrade(&inner);
         inner.apply_palette();
 
+        // §6.1 G5: overlays never get clicks, so hit-test them here, before
+        // the text view sees the press.
+        let click = gtk::GestureClick::new();
+        click.set_propagation_phase(gtk::PropagationPhase::Capture);
+        let w = Rc::downgrade(&inner);
+        click.connect_pressed(move |g, _, x, y| {
+            if let Some(i) = w.upgrade()
+                && let Some(wi) = i.overlay_at(x, y)
+            {
+                g.set_state(gtk::EventSequenceState::Claimed);
+                i.activate_widget(wi);
+            }
+        });
+        inner.view.add_controller(click);
+        // ED-23: Ctrl+Enter toggles the task on the cursor's line.
+        let keys = gtk::EventControllerKey::new();
+        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
+        let w = Rc::downgrade(&inner);
+        keys.connect_key_pressed(move |_, key, _, mods| {
+            let ctrl_enter = matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter)
+                && mods & gtk::accelerator_get_default_mod_mask()
+                    == gtk::gdk::ModifierType::CONTROL_MASK;
+            match w.upgrade() {
+                Some(i) if ctrl_enter && i.toggle_task_at_cursor() => glib::Propagation::Stop,
+                _ => glib::Propagation::Proceed,
+            }
+        });
+        inner.view.add_controller(keys);
+        // PERF-02: re-position overlays when the text re-wraps or scrolls.
+        let w = Rc::downgrade(&inner);
+        inner.view.connect_width_changed(move |_| {
+            if let Some(i) = w.upgrade() {
+                i.schedule_position();
+            }
+        });
+        // The note header sets the top margin, which moves every overlay.
+        let w = Rc::downgrade(&inner);
+        inner
+            .view
+            .connect_notify_local(Some("top-margin"), move |v, _| {
+                // GTK 4.24 doesn't update its overlay children's scroll offset
+                // when the top margin changes, so they end up off by the
+                // change until the next scroll (measured under Xvfb). Emitting
+                // value-changed makes the view recompute that offset.
+                if let Some(adj) = v.vadjustment() {
+                    adj.emit_by_name::<()>("value-changed", &[]);
+                }
+                if let Some(i) = w.upgrade() {
+                    i.schedule_position();
+                }
+            });
+        let w = Rc::downgrade(&inner);
+        inner
+            .view
+            .connect_notify_local(Some("vadjustment"), move |v, _| {
+                let Some(adj) = v.vadjustment() else { return };
+                // value-changed: scrolling. changed: the text's height
+                // changed, which is how GTK's lazy line validation (or a
+                // restyle) shows that lines above may have moved.
+                let w2 = w.clone();
+                adj.connect_value_changed(move |_| {
+                    if let Some(i) = w2.upgrade() {
+                        i.schedule_position();
+                    }
+                });
+                let w2 = w.clone();
+                adj.connect_changed(move |_| {
+                    if let Some(i) = w2.upgrade() {
+                        i.schedule_position();
+                    }
+                });
+            });
+
         let w = Rc::downgrade(&inner);
         inner.buffer.connect_changed(move |_| {
             if let Some(i) = w.upgrade() {
@@ -221,6 +303,35 @@ impl LiveEditor {
         self.inner.set_pointer_down(down);
     }
 
+    pub fn task_count(&self) -> usize {
+        self.with_model(|m| {
+            m.widgets
+                .iter()
+                .filter(|w| matches!(w, burrow_core::markdown::Widget::Task { .. }))
+                .count()
+        })
+    }
+
+    /// Click the `n`th task's checkbox the way a pointer would: hit-test
+    /// its overlay's centre, then act on what was hit (§6.1 G5). Returns
+    /// false if no overlay was found there.
+    pub fn click_nth_task(&self, n: usize) -> bool {
+        self.inner.position_overlays();
+        let Some(wi) = self.inner.nth_task(n) else {
+            return false;
+        };
+        let Some((x, y)) = self.inner.overlay_centre(wi) else {
+            return false;
+        };
+        match self.inner.overlay_at(x, y) {
+            Some(hit) if hit == wi => {
+                self.inner.activate_widget(hit);
+                true
+            }
+            _ => false,
+        }
+    }
+
     /// Which elements are active (one flag per model element).
     pub fn active(&self) -> Vec<bool> {
         self.inner.state.borrow().active.clone()
@@ -267,6 +378,20 @@ impl Inner {
         self.view.set_palette(p);
     }
 
+    /// Position overlays once GTK has laid out the text (PERF-02).
+    fn schedule_position(&self) {
+        if self.position_pending.replace(true) {
+            return;
+        }
+        let w = self.me.borrow().clone();
+        glib::idle_add_local_once(move || {
+            if let Some(i) = w.upgrade() {
+                i.position_pending.set(false);
+                i.position_overlays();
+            }
+        });
+    }
+
     fn schedule(this: &Rc<Self>) {
         let mut st = this.state.borrow_mut();
         if st.scheduled {
@@ -302,6 +427,8 @@ impl Inner {
         }
         self.restyle_lines(0, self.buffer.line_count() - 1);
         self.refresh_decos();
+        self.rebind_overlays();
+        self.schedule_position();
         let timing = Timing {
             parse_us: (t1 - t0).as_micros(),
             style_us: t1.elapsed().as_micros(),
@@ -344,17 +471,20 @@ impl Inner {
         }
     }
 
-    /// Extra room some elements need while their markers are hidden: a
-    /// task's checkbox, a callout's icon. Returns the tag and the line.
-    fn room(&self, st: &State, i: usize) -> Option<(&gtk::TextTag, Range)> {
+    /// Extra room some elements need on their first line: a task's
+    /// checkbox (whenever it shows: hidden marker, or raw mode, ED-06) and a
+    /// callout's icon (while its markers are hidden). Returns the tag, the
+    /// line, and whether the room is wanted now.
+    fn room(&self, st: &State, i: usize) -> Option<(&gtk::TextTag, Range, bool)> {
         let el = &st.model.elements[i];
-        let tag = match el.kind {
-            ElementKind::Task => &self.tags.task_line,
-            ElementKind::Callout => &self.tags.callout_room,
+        let active = st.active.get(i).copied().unwrap_or(false);
+        let (tag, wanted) = match el.kind {
+            ElementKind::Task => (&self.tags.task_line, st.raw || !active),
+            ElementKind::Callout => (&self.tags.callout_room, !Self::shown(st, i)),
             _ => return None,
         };
         let l = el.range.start.line;
-        Some((tag, Range::new(Pos::new(l, 0), Pos::new(l + 1, 0))))
+        Some((tag, Range::new(Pos::new(l, 0), Pos::new(l + 1, 0)), wanted))
     }
 
     /// Restyle lines `first..=last` from scratch: clear every tag there,
@@ -399,8 +529,7 @@ impl Inner {
                     self.apply(self.hiding_tag(&st, i), m);
                 }
             }
-            if hide
-                && let Some((tag, r)) = self.room(&st, i)
+            if let Some((tag, r, true)) = self.room(&st, i)
                 && let Some(r) = clip(&r)
             {
                 self.apply(tag, r);
@@ -515,11 +644,11 @@ impl Inner {
                     self.apply(tag, *m);
                 }
             }
-            if let Some((room, r)) = self.room(&st, i) {
-                if shown {
-                    self.unapply(room, r);
-                } else {
+            if let Some((room, r, wanted)) = self.room(&st, i) {
+                if wanted {
                     self.apply(room, r);
+                } else {
+                    self.unapply(room, r);
                 }
             }
             decos_changed |= matches!(
@@ -531,9 +660,11 @@ impl Inner {
             );
         }
         drop(st);
+        self.sync_widgets_of(&changed);
         if decos_changed {
             self.refresh_decos();
         }
+        self.schedule_position();
     }
 
     /// Decorations for the view, minus those whose syntax is showing: a
```

`crates/burrow/src/editor/view.rs`:
```diff
--- a/crates/burrow/src/editor/view.rs
+++ b/crates/burrow/src/editor/view.rs
@@ -66,6 +66,8 @@ mod imp {
         pub line_width: Cell<LineWidth>,
         pub margin: Cell<i32>,
         pub on_margin: RefCell<Option<MarginCallback>>,
+        pub width: Cell<i32>,
+        pub on_width: RefCell<Option<MarginCallback>>,
     }
 
     #[glib::object_subclass]
@@ -90,6 +92,11 @@ mod imp {
                 }
             }
             self.parent_size_allocate(width, height, baseline);
+            if width != self.width.replace(width)
+                && let Some(f) = self.on_width.borrow().as_ref()
+            {
+                f(width);
+            }
         }
     }
 
@@ -157,6 +164,12 @@ impl LiveView {
         *self.imp().on_margin.borrow_mut() = Some(Box::new(f));
     }
 
+    /// Called after an allocation that changed the view's width (the text
+    /// re-wraps, so overlays must be re-positioned).
+    pub fn connect_width_changed(&self, f: impl Fn(i32) + 'static) {
+        *self.imp().on_width.borrow_mut() = Some(Box::new(f));
+    }
+
     /// The iterator at `p`, clamped to the buffer: a line past the end gives
     /// the end; a column past the line's end gives the line's end (§6.1 G3:
     /// GTK aborts the process instead of returning None).
```

- [x] **Step 4: Run the checks and look**

```bash
cargo clippy --workspace --all-targets -- -D warnings
for f in target/fixtures/r1.md docs/spike/home-server.md; do
  tools/xvfb/run.sh --fidelity $f | grep -E '^(PASS|FAIL|SKIP)'
done
tools/xvfb/shot.sh tasks --dev-open docs/spike/home-server.md
tools/xvfb/shot.sh tasks-scrolled --dev-open shots/long.md --scroll 50
tools/xvfb/shot.sh tasks-raw --dev-open docs/spike/home-server.md --raw
```
Expected:
- 11 `PASS` lines per note.
- In every screenshot, each checkbox sits in the margin, level with its
  task's text, as on board A1. Done tasks are checked and their text is
  dim.
- In `tasks-raw`, each checkbox sits left of its raw `- [x]` marker.

- [x] **Step 5: Commit**

```bash
git add crates/burrow
git commit -m "feat(editor): pooled overlays, routed clicks, task checkboxes (ED-19, ED-23, G4, G5, PERF-02)"
```

### Task 15: Images (ED-11, G4, G7)

**Verification:** container-verified. On `r1.md`, `--fidelity` printed:
```
image 0: 380x140 picture
image 1: 200x73 picture
image 2: 240x60 placeholder
PASS remote images show a 240 x 60 placeholder
```
(12 `PASS` lines per note). Task 21 adds a further check, that local images
which exist show as pictures. In the screenshots:
- the images sit in the column, at their hinted widths, with rounded
  corners
- the remote image shows the globe placeholder and "Remote images aren't
  loaded"
- `--cursor 52:3` shows the source line above the first image.

**Files:**
- Create: `crates/burrow/src/editor/images.rs`
- Modify: `crates/burrow/src/editor/overlays.rs` (rewritten with image
  slots), `crates/burrow/src/editor/mod.rs`, `crates/burrow/src/style.css`,
  `crates/burrow/src/dev/fidelity.rs`

**Interfaces:**
- Consumes: `ImageSource::{Path, Embed, Remote}` and `SizeHint` (Task 3);
  `Tags::collapse` (Task 11).
- Produces:
  - `editor::images::{percent_decode(&str) -> String, resolve(note_dir,
    &ImageSource) -> Option<PathBuf>, display_size(natural:
    Option<(i32, i32)>, hint: Option<SizeHint>, column: i32) -> (i32, i32),
    PLACEHOLDER}`
  - `LiveEditor::image_states() -> Vec<((i32, i32), bool)>`
  - `dev::fidelity::pump(ms)`
  - `overlays::{ImageSlot, Texture, Slot::Image}`
  - `Inner::textures`, a decoded-image cache keyed by path.
- **Behaviour:**
  - **Decoding:** off the main thread, with `gio::spawn_blocking` and
    `gdk::Texture::from_filename`, which GTK documents as thread-safe.
    The pools are rebound when a decode finishes.
  - **Space:** each image slot owns one space tag
    (`pixels-below-lines`), moved with a right-gravity mark, so the tag
    table never grows (G4). A hidden image's newline gets `collapse`
    through `Inner::room` (G7).
  - **Paths:** relative to the note's folder only. The vault-root fallback
    and the vault-wide `![[name]]` search are milestone 4's (ED-11,
    LINK-01).

- [x] **Step 1: Write the sizing and path rules, with their tests**

`crates/burrow/src/editor/images.rs` (the tests are at the end):
```rust
//! Image embeds (spec ED-11): where the file is, how big to show it, and
//! decoding it off the main thread.

use burrow_core::markdown::{ImageSource, SizeHint};
use std::path::{Path, PathBuf};

/// Space reserved while an image loads, and the size of a placeholder.
pub const PLACEHOLDER: (i32, i32) = (240, 60);

/// Decode `%XX` escapes (paths in `![](…)` may be URL-encoded). Invalid
/// escapes are kept as written.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(h) = s.get(i + 1..i + 3)
            && let Ok(v) = u8::from_str_radix(h, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// The file an image source refers to, relative to the note's folder.
/// Milestone 4 adds the vault-root fallback for `![](path)` and the
/// vault-wide filename search for `![[name]]` (ED-11, LINK-01).
pub fn resolve(note_dir: &Path, source: &ImageSource) -> Option<PathBuf> {
    match source {
        ImageSource::Remote(_) => None,
        ImageSource::Path(p) => {
            let p = percent_decode(p.trim_start_matches('<').trim_end_matches('>'));
            Some(note_dir.join(p))
        }
        ImageSource::Embed(name) => Some(note_dir.join(name)),
    }
}

/// The size to show an image at (ED-11): its natural size, or the hinted
/// width (and height, or the natural aspect ratio), capped at the column
/// width and never upscaled past its natural size. `natural` is None while
/// it loads, or if it failed: then the hinted size, or the placeholder.
pub fn display_size(
    natural: Option<(i32, i32)>,
    hint: Option<SizeHint>,
    column: i32,
) -> (i32, i32) {
    let column = column.max(1);
    let Some((nw, nh)) = natural.filter(|(w, h)| *w > 0 && *h > 0) else {
        return match hint {
            Some(SizeHint { width, height }) => {
                let w = (width as i32).min(column);
                (w, height.map_or(PLACEHOLDER.1, |h| h as i32))
            }
            None => PLACEHOLDER,
        };
    };
    let (mut w, mut h) = match hint {
        Some(SizeHint {
            width,
            height: Some(height),
        }) => (width as i32, height as i32),
        Some(SizeHint { width, .. }) => {
            let w = width as i32;
            (w, (nh as i64 * w as i64 / nw as i64) as i32)
        }
        None => (nw, nh),
    };
    // Never upscale, and never wider than the column; keep the ratio.
    for cap in [nw, column] {
        if w > cap {
            h = (h as i64 * cap as i64 / w as i64) as i32;
            w = cap;
        }
    }
    (w.max(1), h.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_escapes_and_keeps_bad_ones() {
        assert_eq!(
            percent_decode("Pasted%20image%201.png"),
            "Pasted image 1.png"
        );
        assert_eq!(percent_decode("caf%C3%A9.png"), "café.png");
        assert_eq!(percent_decode("100%.png"), "100%.png");
        assert_eq!(percent_decode("a%zzb"), "a%zzb");
    }

    #[test]
    fn resolves_against_the_note_folder() {
        let dir = Path::new("/v/notes");
        let p = |s: &str| resolve(dir, &ImageSource::Path(s.into()));
        assert_eq!(
            p("../att/a%20b.png"),
            Some(PathBuf::from("/v/notes/../att/a b.png"))
        );
        assert_eq!(p("<x y.png>"), Some(PathBuf::from("/v/notes/x y.png")));
        assert_eq!(
            resolve(dir, &ImageSource::Embed("n.png".into())),
            Some(PathBuf::from("/v/notes/n.png"))
        );
        assert_eq!(
            resolve(dir, &ImageSource::Remote("https://e.com/x.png".into())),
            None
        );
    }

    #[test]
    fn natural_size_capped_at_the_column_never_upscaled() {
        assert_eq!(display_size(Some((400, 200)), None, 760), (400, 200));
        assert_eq!(display_size(Some((1520, 400)), None, 760), (760, 200));
        let hint = |w, h| {
            Some(SizeHint {
                width: w,
                height: h,
            })
        };
        assert_eq!(
            display_size(Some((400, 200)), hint(200, None), 760),
            (200, 100)
        );
        assert_eq!(
            display_size(Some((400, 200)), hint(800, None), 760),
            (400, 200)
        );
        assert_eq!(
            display_size(Some((400, 200)), hint(300, Some(50)), 760),
            (300, 50)
        );
    }

    #[test]
    fn reserves_the_hint_or_the_placeholder_until_loaded() {
        assert_eq!(display_size(None, None, 760), PLACEHOLDER);
        let hint = Some(SizeHint {
            width: 380,
            height: None,
        });
        assert_eq!(display_size(None, hint, 760), (380, 60));
        let hint = Some(SizeHint {
            width: 380,
            height: Some(120),
        });
        assert_eq!(display_size(None, hint, 300), (300, 120));
    }
}
```
Add `pub mod images;` to `crates/burrow/src/editor/mod.rs`.

Run: `cargo test -p burrow editor::images`
Expected: `4 passed`.

- [x] **Step 2: Write the failing fidelity checks**

Add `pump` and `images` to `crates/burrow/src/dev/fidelity.rs`:
```diff
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -49,9 +49,61 @@ pub fn run(ed: &LiveEditor, original: &str) -> Report {
     ed.load(original);
     checkbox_toggle(ed, &mut r);
     ed.load(original);
+    images(ed, &mut r);
     r
 }
 
+/// Run the main loop for `ms` milliseconds, so idle work and image decoding
+/// finish.
+pub fn pump(ms: u64) {
+    let ctx = gtk::glib::MainContext::default();
+    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
+    while std::time::Instant::now() < end {
+        while ctx.pending() {
+            ctx.iteration(false);
+        }
+        std::thread::sleep(std::time::Duration::from_millis(5));
+    }
+}
+
+/// ED-11: images decode off the main thread and show at their hinted size;
+/// remote and missing ones show placeholders. Prints what it saw, so a
+/// note without images (or without the fixture PNG) is visible in the log.
+fn images(ed: &LiveEditor, r: &mut Report) {
+    pump(1000);
+    let states = ed.image_states();
+    if states.is_empty() {
+        println!("SKIP images: no images in this note");
+        return;
+    }
+    for (i, (size, picture)) in states.iter().enumerate() {
+        println!(
+            "image {i}: {}x{} {}",
+            size.0,
+            size.1,
+            if *picture { "picture" } else { "placeholder" }
+        );
+    }
+    let sources = ed.with_model(|m| {
+        m.widgets
+            .iter()
+            .filter_map(|w| match w {
+                burrow_core::markdown::Widget::Image { source, .. } => Some(source.clone()),
+                _ => None,
+            })
+            .collect::<Vec<_>>()
+    });
+    let remote_ok = sources.iter().zip(&states).all(|(s, (size, picture))| {
+        !matches!(s, burrow_core::markdown::ImageSource::Remote(_))
+            || (!picture && *size == (240, 60))
+    });
+    r.check(
+        "remote images show a 240 x 60 placeholder",
+        remote_ok,
+        || format!("{states:?}"),
+    );
+}
+
 /// ED-19: clicking a checkbox changes exactly one character, and one undo
 /// restores it.
 fn checkbox_toggle(ed: &LiveEditor, r: &mut Report) {
```

- [x] **Step 3: Add image slots to the overlays**

Replace `crates/burrow/src/editor/overlays.rs` with:
```rust
//! Widgets floated over the text: task checkboxes and images (and, from
//! Task 16, tables).
//!
//! - GTK can't remove a text view's overlay children (§6.1 G4), so each
//!   kind of widget comes from a pool and is reused; spare ones are hidden.
//!   Each image slot owns its space-reserving tag, reused with it, so the tag
//!   table never grows (G4).
//! - Overlay children never get clicks (§6.1 G5). A capture-phase click
//!   gesture on the view hit-tests them and acts for them, so they're
//!   display widgets only.
//! - Only overlays on visible lines are positioned, and only when something
//!   may have moved them (PERF-02).

use super::Inner;
use super::images;
use super::tags::TASK_INDENT;
use burrow_core::markdown::{ImageSource, Pos, SizeHint, Widget};
use relm4::gtk::{self, gdk, glib, graphene, prelude::*};
use std::path::PathBuf;

/// Lines beyond the visible ones that are positioned too, so widgets are
/// already in place when they scroll in.
const POSITION_SLACK: i32 = 40;
/// Space between an image and the text below it.
const IMAGE_GAP: i32 = 12;

pub(super) struct TaskSlot {
    button: gtk::CheckButton,
    /// Last position given to `move_overlay`, to skip no-op moves.
    at: Option<(i32, i32)>,
}

pub(super) struct ImageSlot {
    frame: gtk::Box,
    picture: gtk::Picture,
    placeholder: gtk::Box,
    icon: gtk::Image,
    title: gtk::Label,
    note: gtk::Label,
    /// Reserves the image's height below its line (§6.1 G7).
    space: gtk::TextTag,
    /// Where `space` is applied: a right-gravity mark at the line start, so
    /// it follows the line when text is typed before it.
    mark: gtk::TextMark,
    applied: Option<i32>,
    size: (i32, i32),
    at: Option<(i32, i32)>,
}

/// A decoded image, or why there isn't one.
#[derive(Clone)]
pub(super) enum Texture {
    Loading,
    Ready(gdk::Texture),
    Failed,
}

/// The pools, and which slot each model widget is bound to.
#[derive(Default)]
pub(super) struct Pools {
    tasks: Vec<TaskSlot>,
    images: Vec<ImageSlot>,
    /// One entry per `model.widgets` entry.
    bound: Vec<Option<Slot>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Task(usize),
    Image(usize),
}

impl Pools {
    fn widget(&self, slot: Slot) -> gtk::Widget {
        match slot {
            Slot::Task(k) => self.tasks[k].button.clone().upcast(),
            Slot::Image(k) => self.images[k].frame.clone().upcast(),
        }
    }
}

impl Inner {
    /// Bind every model widget to a pooled overlay, after a re-parse.
    pub(super) fn rebind_overlays(&self) {
        let widgets = self.state.borrow().model.widgets.clone();
        let mut pools = std::mem::take(&mut *self.overlays.borrow_mut());
        pools.bound.clear();
        let (mut tasks, mut imgs) = (0, 0);
        for w in &widgets {
            let slot = match w {
                Widget::Task { checked, .. } => {
                    if tasks == pools.tasks.len() {
                        let button = gtk::CheckButton::new();
                        button.set_can_focus(false);
                        button.add_css_class("md-task");
                        self.view.add_overlay(&button, 0, 0);
                        pools.tasks.push(TaskSlot { button, at: None });
                    }
                    pools.tasks[tasks].button.set_active(*checked);
                    tasks += 1;
                    Some(Slot::Task(tasks - 1))
                }
                Widget::Image {
                    line, source, size, ..
                } => {
                    if imgs == pools.images.len() {
                        pools.images.push(self.new_image_slot());
                    }
                    self.fill_image(&mut pools.images[imgs], *line, source, *size);
                    imgs += 1;
                    Some(Slot::Image(imgs - 1))
                }
                Widget::Table { .. } => None,
            };
            pools.bound.push(slot);
        }
        for spare in &pools.tasks[tasks..] {
            spare.button.set_visible(false);
        }
        for spare in &mut pools.images[imgs..] {
            spare.frame.set_visible(false);
            self.unreserve(spare);
        }
        *self.overlays.borrow_mut() = pools;
        for wi in 0..widgets.len() {
            self.sync_widget(wi);
        }
    }

    fn new_image_slot(&self) -> ImageSlot {
        let picture = gtk::Picture::new();
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_can_shrink(true);
        let icon = gtk::Image::new();
        let title = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        let note = gtk::Label::builder().css_classes(["dim-label"]).build();
        let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
        text.set_valign(gtk::Align::Center);
        text.append(&title);
        text.append(&note);
        let placeholder = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        placeholder.add_css_class("md-image-placeholder");
        placeholder.set_hexpand(true);
        placeholder.append(&icon);
        placeholder.append(&text);
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.add_css_class("md-image");
        frame.set_overflow(gtk::Overflow::Hidden);
        frame.append(&picture);
        frame.append(&placeholder);
        self.view.add_overlay(&frame, 0, 0);
        let space = gtk::TextTag::new(None);
        self.buffer.tag_table().add(&space);
        let mark = self
            .buffer
            .create_mark(None, &self.buffer.start_iter(), false);
        ImageSlot {
            frame,
            picture,
            placeholder,
            icon,
            title,
            note,
            space,
            mark,
            applied: None,
            size: (0, 0),
            at: None,
        }
    }

    /// The texture for `path`: from the cache, or start decoding it on a
    /// worker thread (ED-11: images are decoded off the main thread).
    fn texture(&self, path: &PathBuf) -> Texture {
        if let Some(t) = self.textures.borrow().get(path) {
            return t.clone();
        }
        self.textures
            .borrow_mut()
            .insert(path.clone(), Texture::Loading);
        let p = path.clone();
        // gdk_texture_new_from_filename is thread-safe (GTK documents it).
        let job = gtk::gio::spawn_blocking(move || gdk::Texture::from_filename(&p).ok());
        let w = self.me.borrow().clone();
        let path = path.clone();
        glib::spawn_future_local(async move {
            let tex = job.await.ok().flatten();
            if let Some(i) = w.upgrade() {
                let t = tex.map_or(Texture::Failed, Texture::Ready);
                i.textures.borrow_mut().insert(path, t);
                i.rebind_overlays();
                i.schedule_position();
            }
        });
        Texture::Loading
    }

    /// Show `source` in an image slot: the picture, or a placeholder.
    fn fill_image(
        &self,
        slot: &mut ImageSlot,
        line: i32,
        source: &ImageSource,
        hint: Option<SizeHint>,
    ) {
        let file = images::resolve(self.base_dir.as_path(), source);
        let tex = file.as_ref().map(|f| self.texture(f));
        let name = match source {
            ImageSource::Path(p) | ImageSource::Embed(p) => {
                let p = images::percent_decode(p);
                p.rsplit('/').next().unwrap_or(&p).to_string()
            }
            ImageSource::Remote(url) => url.clone(),
        };
        let natural = match &tex {
            Some(Texture::Ready(t)) => {
                slot.picture.set_paintable(Some(t));
                Some((t.width(), t.height()))
            }
            _ => {
                slot.picture.set_paintable(None::<&gdk::Paintable>);
                None
            }
        };
        let (icon, note) = match &tex {
            Some(Texture::Ready(_)) | Some(Texture::Loading) => ("", ""),
            Some(Texture::Failed) => ("image-missing-symbolic", ""),
            None => ("web-browser-symbolic", "Remote images aren't loaded"),
        };
        let loaded = matches!(tex, Some(Texture::Ready(_)));
        slot.picture.set_visible(loaded);
        slot.placeholder.set_visible(!loaded);
        slot.icon
            .set_icon_name(Some(icon).filter(|i| !i.is_empty()));
        slot.title
            .set_label(if icon.is_empty() { "" } else { &name });
        slot.note.set_label(note);
        slot.note.set_visible(!note.is_empty());
        slot.frame.set_visible(true);
        let column = self.view.width() - 2 * self.view.column_margin();
        let size = images::display_size(natural, hint, column);
        self.size_image(slot, line, size);
    }

    /// Give an image slot its size, and reserve that height under `line`.
    fn size_image(&self, slot: &mut ImageSlot, line: i32, (w, h): (i32, i32)) {
        if slot.size != (w, h) {
            slot.size = (w, h);
            slot.frame.set_size_request(w, h);
            slot.space.set_pixels_below_lines(h + IMAGE_GAP);
        }
        let marked = self.buffer.iter_at_mark(&slot.mark).line();
        if slot.applied == Some(marked) && marked == line {
            return;
        }
        self.unreserve(slot);
        let (a, b) = (
            self.iter(Pos::new(line, 0)),
            self.iter(Pos::new(line + 1, 0)),
        );
        self.buffer.apply_tag(&slot.space, &a, &b);
        self.buffer.move_mark(&slot.mark, &a);
        slot.applied = Some(line);
    }

    fn unreserve(&self, slot: &mut ImageSlot) {
        if slot.applied.take().is_some() {
            let a = self.buffer.iter_at_mark(&slot.mark);
            let mut b = a;
            b.forward_line();
            self.buffer.remove_tag(&slot.space, &a, &b);
        }
    }

    /// Show or hide widget `wi`'s overlay to match its element's state.
    pub(super) fn sync_widget(&self, wi: usize) {
        let st = self.state.borrow();
        let Some(w) = st.model.widgets.get(wi) else {
            return;
        };
        let pools = self.overlays.borrow();
        let el = w.element();
        if let Some(Slot::Task(k)) = pools.bound.get(wi).copied().flatten() {
            // ED-03: the checkbox becomes the raw `[ ]` while active.
            // ED-06: in raw mode it shows beside the raw marker.
            let active = st.active.get(el).copied().unwrap_or(false);
            pools.tasks[k].button.set_visible(st.raw || !active);
        }
        // Images always show; revealing only shows their source line above
        // them (ED-11), which the `collapse` room tag handles.
    }

    /// Re-sync the overlays of the widgets belonging to these elements.
    pub(super) fn sync_widgets_of(&self, elements: &[usize]) {
        let wis: Vec<usize> = {
            let st = self.state.borrow();
            st.model
                .widgets
                .iter()
                .enumerate()
                .filter(|(_, w)| elements.contains(&w.element()))
                .map(|(i, _)| i)
                .collect()
        };
        for wi in wis {
            self.sync_widget(wi);
        }
    }

    /// Move the overlays on (and near) the visible lines into place.
    pub(super) fn position_overlays(&self) {
        if self.view.width() <= 0 {
            return;
        }
        let (top, bottom) = self.view.visible_lines();
        let (top, bottom) = (top - POSITION_SLACK, bottom + POSITION_SLACK);
        let margin = self.view.column_margin();
        let column = self.view.width() - 2 * margin;
        let widgets = self.state.borrow().model.widgets.clone();
        let elements: Vec<Pos> = self
            .state
            .borrow()
            .model
            .elements
            .iter()
            .map(|e| e.range.start)
            .collect();
        let mut pools = self.overlays.borrow_mut();
        for (wi, w) in widgets.iter().enumerate() {
            let Some(slot) = pools.bound.get(wi).copied().flatten() else {
                continue;
            };
            match (w, slot) {
                (Widget::Task { line, element, .. }, Slot::Task(k)) => {
                    if *line < top || *line > bottom {
                        continue;
                    }
                    let rect = self.view.pos_rect(&self.view.iter_at(elements[*element]));
                    let slot = &mut pools.tasks[k];
                    let (_, h, _, _) = slot.button.measure(gtk::Orientation::Vertical, -1);
                    let (_, bw, _, _) = slot.button.measure(gtk::Orientation::Horizontal, -1);
                    let x = rect.x() - TASK_INDENT + (TASK_INDENT - bw) / 2 - 4;
                    let y = rect.y() + (rect.height() - h) / 2;
                    if slot.at != Some((x, y)) {
                        self.view.move_overlay(&slot.button, x, y);
                        slot.at = Some((x, y));
                    }
                }
                (Widget::Image { line, size, .. }, Slot::Image(k)) => {
                    if *line < top || *line > bottom {
                        continue;
                    }
                    let slot = &mut pools.images[k];
                    // The column may have changed width since binding.
                    let natural = slot
                        .picture
                        .paintable()
                        .map(|p| (p.intrinsic_width(), p.intrinsic_height()));
                    let want = if slot.placeholder.is_visible() && natural.is_none() {
                        images::display_size(None, *size, column)
                    } else {
                        images::display_size(natural, *size, column)
                    };
                    self.size_image(slot, *line, want);
                    let (y, h) = self
                        .view
                        .line_yrange(&self.view.iter_at(Pos::new(*line, 0)));
                    let x = margin;
                    let y = y + h - (slot.size.1 + IMAGE_GAP) + IMAGE_GAP / 2;
                    if slot.at != Some((x, y)) {
                        self.view.move_overlay(&slot.frame, x, y);
                        slot.at = Some((x, y));
                    }
                }
                _ => {}
            }
        }
    }

    /// The model widget whose visible overlay covers (x, y), in the view's
    /// widget coordinates (§6.1 G5).
    pub(super) fn overlay_at(&self, x: f64, y: f64) -> Option<usize> {
        let pools = self.overlays.borrow();
        let point = graphene::Point::new(x as f32, y as f32);
        pools.bound.iter().position(|slot| {
            let Some(slot) = slot else { return false };
            let w = pools.widget(*slot);
            w.is_visible()
                && w.compute_bounds(&self.view)
                    .is_some_and(|b| b.contains_point(&point))
        })
    }

    /// What a click on widget `wi` does: a checkbox toggles; an image puts
    /// the cursor on its line, which shows its source (ED-11).
    pub(super) fn activate_widget(&self, wi: usize) {
        let target = match self.state.borrow().model.widgets.get(wi) {
            Some(Widget::Task { .. }) => None,
            Some(Widget::Image { line, .. }) => Some(Pos::new(*line, i32::MAX)),
            _ => return,
        };
        match target {
            None => self.toggle_task(wi),
            Some(p) => {
                self.buffer.place_cursor(&self.iter(p));
                self.view.grab_focus();
            }
        }
    }

    /// ED-19: toggle `[ ]`/`[x]` in the source: exactly one character, as
    /// one undo step.
    pub(super) fn toggle_task(&self, wi: usize) {
        let (symbol, checked) = match self.state.borrow().model.widgets.get(wi) {
            Some(Widget::Task {
                symbol, checked, ..
            }) => (*symbol, *checked),
            _ => return,
        };
        let mut a = self.iter(symbol);
        let mut b = a;
        b.forward_char();
        self.buffer.begin_user_action();
        self.buffer.delete(&mut a, &mut b);
        self.buffer.insert(&mut a, if checked { " " } else { "x" });
        self.buffer.end_user_action();
    }

    /// ED-23: Ctrl+Enter toggles the task on the cursor's line. Returns
    /// false when the line has no task.
    pub(super) fn toggle_task_at_cursor(&self) -> bool {
        let line = {
            let b = &self.buffer;
            b.iter_at_mark(&b.get_insert()).line()
        };
        let wi = self
            .state
            .borrow()
            .model
            .widgets
            .iter()
            .position(|w| matches!(w, Widget::Task { line: l, .. } if *l == line));
        match wi {
            Some(wi) => {
                self.toggle_task(wi);
                true
            }
            None => false,
        }
    }

    /// For tests: the model widget index of the `n`th task.
    pub(super) fn nth_task(&self, n: usize) -> Option<usize> {
        self.state
            .borrow()
            .model
            .widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| matches!(w, Widget::Task { .. }))
            .nth(n)
            .map(|(i, _)| i)
    }

    /// For tests: the centre of widget `wi`'s overlay, if it's showing.
    pub(super) fn overlay_centre(&self, wi: usize) -> Option<(f64, f64)> {
        let pools = self.overlays.borrow();
        let w = pools.widget(pools.bound.get(wi).copied().flatten()?);
        if !w.is_visible() {
            return None;
        }
        let b = w.compute_bounds(&self.view)?;
        Some((
            (b.x() + b.width() / 2.0) as f64,
            (b.y() + b.height() / 2.0) as f64,
        ))
    }

    /// For tests and the bench: the size and whether a picture is showing,
    /// for each image widget in model order.
    pub(super) fn image_states(&self) -> Vec<((i32, i32), bool)> {
        let pools = self.overlays.borrow();
        pools
            .bound
            .iter()
            .filter_map(|s| match s {
                Some(Slot::Image(k)) => {
                    let s = &pools.images[*k];
                    Some((s.size, s.picture.is_visible()))
                }
                _ => None,
            })
            .collect()
    }
}
```

`crates/burrow/src/editor/mod.rs` (the texture cache, the image's
`collapse` room, and `image_states`):
```diff
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -8,6 +8,7 @@
 // Task 21 removes this once everything is wired.
 #![allow(dead_code)]
 
+pub mod images;
 mod overlays;
 pub mod palette;
 pub mod tags;
@@ -57,6 +58,8 @@ struct Inner {
     base_dir: PathBuf,
     state: RefCell<State>,
     overlays: RefCell<overlays::Pools>,
+    /// Decoded images by path (ED-11).
+    textures: RefCell<std::collections::HashMap<PathBuf, overlays::Texture>>,
     /// An idle overlay-positioning pass is queued.
     position_pending: Cell<bool>,
     me: RefCell<Weak<Inner>>,
@@ -89,6 +92,7 @@ impl LiveEditor {
             base_dir,
             state: RefCell::default(),
             overlays: RefCell::default(),
+            textures: RefCell::default(),
             position_pending: Cell::new(false),
             me: RefCell::default(),
         });
@@ -332,6 +336,12 @@ impl LiveEditor {
         }
     }
 
+    /// Each image widget's displayed size, and whether its picture (rather
+    /// than a placeholder) shows, in model order.
+    pub fn image_states(&self) -> Vec<((i32, i32), bool)> {
+        self.inner.image_states()
+    }
+
     /// Which elements are active (one flag per model element).
     pub fn active(&self) -> Vec<bool> {
         self.inner.state.borrow().active.clone()
@@ -481,6 +491,13 @@ impl Inner {
         let (tag, wanted) = match el.kind {
             ElementKind::Task => (&self.tags.task_line, st.raw || !active),
             ElementKind::Callout => (&self.tags.callout_room, !Self::shown(st, i)),
+            ElementKind::Image => {
+                // §6.1 G7: a hidden image's line collapses to its newline,
+                // in a tiny font, which carries the image's reserved space.
+                let l = el.range.end.line;
+                let newline = Range::new(Pos::new(l, i32::MAX), Pos::new(l + 1, 0));
+                return Some((&self.tags.collapse, newline, !Self::shown(st, i)));
+            }
             _ => return None,
         };
         let l = el.range.start.line;
```

Append to `crates/burrow/src/style.css`:
```css
/* Images and their placeholders (ED-11). */
.md-image { border-radius: 10px; }
.md-image-placeholder {
  background-color: alpha(@view_fg_color, 0.05);
  border-radius: 10px;
  padding: 0 16px;
}
```

- [x] **Step 4: Run the checks and look**

Make sure `target/fixtures/attachments/network.png` and
`target/fixtures/network.png` exist (Task 8, step 4). Then:
```bash
cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings
for f in target/fixtures/r1.md docs/spike/home-server.md; do
  tools/xvfb/run.sh --fidelity $f | grep -E '^(PASS|FAIL|SKIP|image)'
done
tools/xvfb/shot.sh images --dev-open target/fixtures/r1.md --scroll 40
tools/xvfb/shot.sh images-src --dev-open target/fixtures/r1.md --scroll 40 --cursor 52:3
tools/xvfb/shot.sh images-dark --dev-open target/fixtures/r1.md --scroll 40 --dark
```
Expected:
- the `image` lines and the `PASS` line above for `r1.md`
- one placeholder image for `home-server.md`, whose PNG doesn't exist
- the screenshots as described under **Verification**.

- [x] **Step 5: Commit**

```bash
git add crates/burrow
git commit -m "feat(editor): images decoded off-thread, size hints, placeholders (ED-11, G4, G7)"
```

### Task 16: Tables (ED-12, G4, G6, G7)

**Verification:** container-verified.
- `--fidelity` passes 14 checks on both notes, including
  `arrowing down into a table lands on its first row` and
  `moving through a table changes nothing`.
- `--nav` printed:
  ```
  nav down into table: start 45:0 -> 46:0 47:0 48:0 49:0 50:0 51:0
  nav up into table: start 52:0 -> 51:0 50:0 49:0 48:0 47:0 46:0
  ```
- In light and dark the grid matches R1: a header row, rounded corners
  and a border. `--cursor 49:4` shows the raw table in monospace, with the
  grid hidden.

**A finding that corrects the spike.** With the table's lines collapsed as
G7 prescribes, Down from the line above jumps *over* the table to the line
after it. (The spike's table kept more visible, so it landed on the last
row instead.) The fix:
- The view's `move-cursor` signal records a keyboard move by lines. Its
  handler runs before the default one.
- `redirect_into_table` sends the cursor to the first row when moving
  down, or the last row when moving up, if the move crossed or entered a
  collapsed table.
- Pointer moves and stale models are ignored.

**Files:**
- Modify: `crates/burrow/src/editor/overlays.rs`,
  `crates/burrow/src/editor/mod.rs`, `crates/burrow/src/dev/fidelity.rs`,
  `crates/burrow/src/dev/nav.rs`, `crates/burrow/src/style.css`

**Interfaces:**
- Consumes: `Widget::Table { element, first_line, last_line, rows }`;
  `Tags::{collapse, table_raw}`.
- Produces:
  - `overlays::{TableSlot, Slot::Table}`
  - `Inner::{reserve, unreserve}`, generalised from Task 15 for any slot's
    space tag
  - `Inner::rooms(&State, i) -> Vec<(&TextTag, Range, bool)>`, which
    replaces `room()`. It now also returns the table's `collapse` newline
    and its `table_raw` lines.
  - `Inner::redirect_into_table() -> bool`
  - `State::{last_cursor, line_move}`.
- **Behaviour:**
  - The grid is rebuilt only when the rows change.
  - Its width is the column's, and its height is measured and reserved on
    the last line's newline (G7).
  - Clicking the grid puts the cursor on the first row.
  - In raw mode the grid hides and the raw table shows (Ben, 2026-11-08: checkboxes and images still show in raw mode; tables show raw text only).
  - **Revealed table colour (Ben, 2026-11-08: match R1):** the revealed raw
    table is drawn in the **body** colour, in monospace, not the dim syntax
    colour. Its lines are still the table element's markers for hiding
    purposes, but when the table is active the marker tag applied to them
    must not carry the syntax foreground: apply only the monospace tag (and
    keep pipes and the delimiter row in the body colour too, as R1 does).
    Add a step before this task's commit: change the table-reveal styling
    accordingly, then capture `r1` with the cursor in the table under Xvfb
    and compare it with R1; record the screenshot path in the report.

- [x] **Step 1: Write the failing fidelity checks and the upward walk**

`crates/burrow/src/dev/fidelity.rs`:
```diff
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -50,9 +50,44 @@ pub fn run(ed: &LiveEditor, original: &str) -> Report {
     checkbox_toggle(ed, &mut r);
     ed.load(original);
     images(ed, &mut r);
+    ed.load(original);
+    tables(ed, original, &mut r);
+    ed.load(original);
     r
 }
 
+/// ED-12 and FILE-03: arrowing down into a collapsed table lands on its
+/// first row, and walking through it without typing changes nothing.
+fn tables(ed: &LiveEditor, original: &str, r: &mut Report) {
+    let table = ed.with_model(|m| {
+        m.widgets.iter().find_map(|w| match w {
+            burrow_core::markdown::Widget::Table {
+                first_line,
+                last_line,
+                ..
+            } => Some((*first_line, *last_line)),
+            _ => None,
+        })
+    });
+    let Some((first, last)) = table else {
+        println!("SKIP tables: no table in this note");
+        return;
+    };
+    let start = Pos::new((first - 2).max(0), 0);
+    let path = super::nav::walk(ed, start, gtk::MovementStep::DisplayLines, 1, 8);
+    let entered = path.iter().find(|p| p.line >= first);
+    r.check(
+        "arrowing down into a table lands on its first row",
+        entered.is_some_and(|p| p.line == first),
+        || format!("path {path:?}, table {first}..={last}"),
+    );
+    r.check(
+        "moving through a table changes nothing",
+        ed.text() == original,
+        || "the text changed".into(),
+    );
+}
+
 /// Run the main loop for `ms` milliseconds, so idle work and image decoding
 /// finish.
 pub fn pump(ms: u64) {
```

`crates/burrow/src/dev/nav.rs`:
```diff
--- a/crates/burrow/src/dev/nav.rs
+++ b/crates/burrow/src/dev/nav.rs
@@ -39,18 +39,23 @@ fn show(label: &str, start: Pos, path: &[Pos]) {
 }
 
 pub fn run(ed: &LiveEditor) {
-    let (first_body, inline, wiki, table, code) = ed.with_model(|m| {
+    let (first_body, inline, wiki, table, code, table_end) = ed.with_model(|m| {
         let find = |k: ElementKind| m.elements.iter().find(|e| e.kind == k).map(|e| e.range);
         let table = m.widgets.iter().find_map(|w| match w {
             Widget::Table { first_line, .. } => Some(*first_line),
             _ => None,
         });
+        let table_end = m.widgets.iter().find_map(|w| match w {
+            Widget::Table { last_line, .. } => Some(*last_line),
+            _ => None,
+        });
         (
             m.front_matter.map(|r| r.end),
             find(ElementKind::Inline),
             find(ElementKind::WikiLink),
             table,
             find(ElementKind::CodeBlock),
+            table_end,
         )
     });
     let lines = gtk::MovementStep::DisplayLines;
@@ -79,6 +84,10 @@ pub fn run(ed: &LiveEditor) {
         let start = Pos::new((l - 2).max(0), 0);
         show("down into table", start, &walk(ed, start, lines, 1, 6));
     }
+    if let Some(l) = table_end {
+        let start = Pos::new(l + 2, 0);
+        show("up into table", start, &walk(ed, start, lines, -1, 6));
+    }
     if let Some(r) = code {
         let start = Pos::new((r.start.line - 2).max(0), 0);
         show("down into code block", start, &walk(ed, start, lines, 1, 5));
```

- [x] **Step 2: Add table slots**

`crates/burrow/src/editor/overlays.rs`. This diff also tidies image sizing:
a missing or remote image is always the 240 × 60 placeholder, and
positioning re-sizes only real pictures.
```diff
--- a/crates/burrow/src/editor/overlays.rs
+++ b/crates/burrow/src/editor/overlays.rs
@@ -1,5 +1,4 @@
-//! Widgets floated over the text: task checkboxes and images (and, from
-//! Task 16, tables).
+//! Widgets floated over the text: task checkboxes, images and table grids.
 //!
 //! - GTK can't remove a text view's overlay children (§6.1 G4), so each
 //!   kind of widget comes from a pool and is reused; spare ones are hidden.
@@ -47,6 +46,19 @@ pub(super) struct ImageSlot {
     at: Option<(i32, i32)>,
 }
 
+pub(super) struct TableSlot {
+    grid: gtk::Grid,
+    /// The rows the grid shows now, to skip rebuilding unchanged grids.
+    rows: Vec<Vec<String>>,
+    /// Reserves the grid's height below the table's last line (§6.1 G7).
+    space: gtk::TextTag,
+    mark: gtk::TextMark,
+    applied: Option<i32>,
+    height: i32,
+    width: i32,
+    at: Option<(i32, i32)>,
+}
+
 /// A decoded image, or why there isn't one.
 #[derive(Clone)]
 pub(super) enum Texture {
@@ -60,6 +72,7 @@ pub(super) enum Texture {
 pub(super) struct Pools {
     tasks: Vec<TaskSlot>,
     images: Vec<ImageSlot>,
+    tables: Vec<TableSlot>,
     /// One entry per `model.widgets` entry.
     bound: Vec<Option<Slot>>,
 }
@@ -68,6 +81,7 @@ pub(super) struct Pools {
 pub(super) enum Slot {
     Task(usize),
     Image(usize),
+    Table(usize),
 }
 
 impl Pools {
@@ -75,6 +89,7 @@ impl Pools {
         match slot {
             Slot::Task(k) => self.tasks[k].button.clone().upcast(),
             Slot::Image(k) => self.images[k].frame.clone().upcast(),
+            Slot::Table(k) => self.tables[k].grid.clone().upcast(),
         }
     }
 }
@@ -85,7 +100,7 @@ impl Inner {
         let widgets = self.state.borrow().model.widgets.clone();
         let mut pools = std::mem::take(&mut *self.overlays.borrow_mut());
         pools.bound.clear();
-        let (mut tasks, mut imgs) = (0, 0);
+        let (mut tasks, mut imgs, mut grids) = (0, 0, 0);
         for w in &widgets {
             let slot = match w {
                 Widget::Task { checked, .. } => {
@@ -110,7 +125,19 @@ impl Inner {
                     imgs += 1;
                     Some(Slot::Image(imgs - 1))
                 }
-                Widget::Table { .. } => None,
+                Widget::Table { rows, .. } => {
+                    if grids == pools.tables.len() {
+                        pools.tables.push(self.new_table_slot());
+                    }
+                    let slot = &mut pools.tables[grids];
+                    if &slot.rows != rows {
+                        fill_grid(&slot.grid, rows);
+                        slot.rows = rows.clone();
+                        slot.height = 0;
+                    }
+                    grids += 1;
+                    Some(Slot::Table(grids - 1))
+                }
             };
             pools.bound.push(slot);
         }
@@ -119,7 +146,11 @@ impl Inner {
         }
         for spare in &mut pools.images[imgs..] {
             spare.frame.set_visible(false);
-            self.unreserve(spare);
+            self.unreserve(&spare.space, &spare.mark, &mut spare.applied);
+        }
+        for spare in &mut pools.tables[grids..] {
+            spare.grid.set_visible(false);
+            self.unreserve(&spare.space, &spare.mark, &mut spare.applied);
         }
         *self.overlays.borrow_mut() = pools;
         for wi in 0..widgets.len() {
@@ -127,6 +158,29 @@ impl Inner {
         }
     }
 
+    fn new_table_slot(&self) -> TableSlot {
+        let grid = gtk::Grid::new();
+        grid.add_css_class("md-table");
+        grid.set_overflow(gtk::Overflow::Hidden);
+        grid.set_column_homogeneous(false);
+        self.view.add_overlay(&grid, 0, 0);
+        let space = gtk::TextTag::new(None);
+        self.buffer.tag_table().add(&space);
+        let mark = self
+            .buffer
+            .create_mark(None, &self.buffer.start_iter(), false);
+        TableSlot {
+            grid,
+            rows: Vec::new(),
+            space,
+            mark,
+            applied: None,
+            height: 0,
+            width: 0,
+            at: None,
+        }
+    }
+
     fn new_image_slot(&self) -> ImageSlot {
         let picture = gtk::Picture::new();
         picture.set_content_fit(gtk::ContentFit::Contain);
@@ -240,7 +294,14 @@ impl Inner {
         slot.note.set_visible(!note.is_empty());
         slot.frame.set_visible(true);
         let column = self.view.width() - 2 * self.view.column_margin();
-        let size = images::display_size(natural, hint, column);
+        // ED-11: reserve the hinted size while loading; a missing, failed or
+        // remote image is always the 240 x 60 placeholder.
+        let size = match &tex {
+            Some(Texture::Ready(_)) | Some(Texture::Loading) => {
+                images::display_size(natural, hint, column)
+            }
+            _ => images::PLACEHOLDER,
+        };
         self.size_image(slot, line, size);
     }
 
@@ -251,26 +312,38 @@ impl Inner {
             slot.frame.set_size_request(w, h);
             slot.space.set_pixels_below_lines(h + IMAGE_GAP);
         }
-        let marked = self.buffer.iter_at_mark(&slot.mark).line();
-        if slot.applied == Some(marked) && marked == line {
+        self.reserve(&slot.space, &slot.mark, &mut slot.applied, Some(line));
+    }
+
+    /// Apply a slot's space tag to `line` (or nowhere, for None), moving it
+    /// from wherever it was. A no-op when it's already there.
+    fn reserve(
+        &self,
+        space: &gtk::TextTag,
+        mark: &gtk::TextMark,
+        applied: &mut Option<i32>,
+        line: Option<i32>,
+    ) {
+        let marked = self.buffer.iter_at_mark(mark).line();
+        if line.is_some() && *applied == line && Some(marked) == line {
             return;
         }
-        self.unreserve(slot);
-        let (a, b) = (
-            self.iter(Pos::new(line, 0)),
-            self.iter(Pos::new(line + 1, 0)),
-        );
-        self.buffer.apply_tag(&slot.space, &a, &b);
-        self.buffer.move_mark(&slot.mark, &a);
-        slot.applied = Some(line);
+        self.unreserve(space, mark, applied);
+        if let Some(line) = line {
+            let a = self.iter(Pos::new(line, 0));
+            let b = self.iter(Pos::new(line + 1, 0));
+            self.buffer.apply_tag(space, &a, &b);
+            self.buffer.move_mark(mark, &a);
+            *applied = Some(line);
+        }
     }
 
-    fn unreserve(&self, slot: &mut ImageSlot) {
-        if slot.applied.take().is_some() {
-            let a = self.buffer.iter_at_mark(&slot.mark);
+    fn unreserve(&self, space: &gtk::TextTag, mark: &gtk::TextMark, applied: &mut Option<i32>) {
+        if applied.take().is_some() {
+            let a = self.buffer.iter_at_mark(mark);
             let mut b = a;
             b.forward_line();
-            self.buffer.remove_tag(&slot.space, &a, &b);
+            self.buffer.remove_tag(space, &a, &b);
         }
     }
 
@@ -282,11 +355,28 @@ impl Inner {
         };
         let pools = self.overlays.borrow();
         let el = w.element();
-        if let Some(Slot::Task(k)) = pools.bound.get(wi).copied().flatten() {
-            // ED-03: the checkbox becomes the raw `[ ]` while active.
-            // ED-06: in raw mode it shows beside the raw marker.
-            let active = st.active.get(el).copied().unwrap_or(false);
-            pools.tasks[k].button.set_visible(st.raw || !active);
+        let active = st.active.get(el).copied().unwrap_or(false);
+        match pools.bound.get(wi).copied().flatten() {
+            Some(Slot::Task(k)) => {
+                // ED-03: the checkbox becomes the raw `[ ]` while active.
+                // ED-06: in raw mode it shows beside the raw marker.
+                pools.tasks[k].button.set_visible(st.raw || !active);
+            }
+            Some(Slot::Table(k)) => {
+                // ED-12: the grid hides while the raw table shows (pending
+                // Ben: Q2 for raw mode).
+                let shown = !(st.raw || active);
+                let slot = &pools.tables[k];
+                slot.grid.set_visible(shown);
+                if let Widget::Table { last_line, .. } = w {
+                    let (space, mark) = (slot.space.clone(), slot.mark.clone());
+                    let mut applied = slot.applied;
+                    drop(pools);
+                    self.reserve(&space, &mark, &mut applied, shown.then_some(*last_line));
+                    self.overlays.borrow_mut().tables[k].applied = applied;
+                }
+            }
+            _ => {}
         }
         // Images always show; revealing only shows their source line above
         // them (ED-11), which the `collapse` room tag handles.
@@ -354,16 +444,11 @@ impl Inner {
                     }
                     let slot = &mut pools.images[k];
                     // The column may have changed width since binding.
-                    let natural = slot
-                        .picture
-                        .paintable()
-                        .map(|p| (p.intrinsic_width(), p.intrinsic_height()));
-                    let want = if slot.placeholder.is_visible() && natural.is_none() {
-                        images::display_size(None, *size, column)
-                    } else {
-                        images::display_size(natural, *size, column)
-                    };
-                    self.size_image(slot, *line, want);
+                    if let Some(p) = slot.picture.paintable() {
+                        let natural = (p.intrinsic_width(), p.intrinsic_height());
+                        let want = images::display_size(Some(natural), *size, column);
+                        self.size_image(slot, *line, want);
+                    }
                     let (y, h) = self
                         .view
                         .line_yrange(&self.view.iter_at(Pos::new(*line, 0)));
@@ -374,6 +459,31 @@ impl Inner {
                         slot.at = Some((x, y));
                     }
                 }
+                (Widget::Table { last_line, .. }, Slot::Table(k)) => {
+                    let slot = &mut pools.tables[k];
+                    if *last_line < top || *last_line > bottom || !slot.grid.is_visible() {
+                        continue;
+                    }
+                    if slot.width != column {
+                        slot.width = column;
+                        slot.grid.set_size_request(column, -1);
+                        slot.height = 0;
+                    }
+                    if slot.height == 0 {
+                        let (_, nat, _, _) = slot.grid.measure(gtk::Orientation::Vertical, column);
+                        slot.height = nat;
+                        slot.space.set_pixels_below_lines(nat + IMAGE_GAP);
+                    }
+                    let (y, h) = self
+                        .view
+                        .line_yrange(&self.view.iter_at(Pos::new(*last_line, 0)));
+                    let x = margin;
+                    let y = y + h - (slot.height + IMAGE_GAP) + IMAGE_GAP / 2;
+                    if slot.at != Some((x, y)) {
+                        self.view.move_overlay(&slot.grid, x, y);
+                        slot.at = Some((x, y));
+                    }
+                }
                 _ => {}
             }
         }
@@ -394,12 +504,15 @@ impl Inner {
     }
 
     /// What a click on widget `wi` does: a checkbox toggles; an image puts
-    /// the cursor on its line, which shows its source (ED-11).
+    /// the cursor on its line, which shows its source (ED-11); a table puts
+    /// it on its first row, which shows the raw table (ED-12).
     pub(super) fn activate_widget(&self, wi: usize) {
         let target = match self.state.borrow().model.widgets.get(wi) {
             Some(Widget::Task { .. }) => None,
             Some(Widget::Image { line, .. }) => Some(Pos::new(*line, i32::MAX)),
-            _ => return,
+            // ED-12: clicking the grid reveals the raw table.
+            Some(Widget::Table { first_line, .. }) => Some(Pos::new(*first_line, 0)),
+            None => return,
         };
         match target {
             None => self.toggle_task(wi),
@@ -495,3 +608,21 @@ impl Inner {
             .collect()
     }
 }
+
+/// Rebuild a grid's labels: a header row, then the body rows (ED-12). Cell
+/// Markdown shows as raw text (rendered cells are v2).
+fn fill_grid(grid: &gtk::Grid, rows: &[Vec<String>]) {
+    while let Some(c) = grid.first_child() {
+        grid.remove(&c);
+    }
+    for (r, row) in rows.iter().enumerate() {
+        for (c, cell) in row.iter().enumerate() {
+            let l = gtk::Label::new(Some(cell));
+            l.set_xalign(0.0);
+            l.set_hexpand(true);
+            l.set_wrap(true);
+            l.add_css_class(if r == 0 { "head" } else { "cell" });
+            grid.attach(&l, c as i32, r as i32, 1, 1);
+        }
+    }
+}
```

- [x] **Step 3: Rooms, and the redirect, in the controller**

`crates/burrow/src/editor/mod.rs`:
```diff
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -48,6 +48,10 @@ struct State {
     pointer_down: bool,
     /// A reveal change was skipped while the button was down.
     deferred: bool,
+    /// Where the cursor was at the last reveal update (ED-12 redirect).
+    last_cursor: Option<Pos>,
+    /// A keyboard move by lines is under way: +1 down, -1 up.
+    line_move: Option<i32>,
 }
 
 struct Inner {
@@ -211,6 +215,23 @@ impl LiveEditor {
             glib::Propagation::Proceed
         });
         inner.view.add_controller(pointer);
+        // ED-12: note keyboard moves by lines, so the cursor can be sent
+        // into a collapsed table instead of jumping over it (§6.1 G6). The
+        // handler runs before the default one, which moves the cursor.
+        let w = Rc::downgrade(&inner);
+        inner
+            .view
+            .connect_move_cursor(move |_, step, count, extend| {
+                if let Some(i) = w.upgrade()
+                    && !extend
+                    && matches!(
+                        step,
+                        gtk::MovementStep::DisplayLines | gtk::MovementStep::Paragraphs
+                    )
+                {
+                    i.state.borrow_mut().line_move = Some(count.signum());
+                }
+            });
         // ED-05: refuse deletions that cross into hidden front matter. The
         // handler runs before the default one (delete-range is RUN_LAST).
         let w = Rc::downgrade(&inner);
@@ -481,27 +502,31 @@ impl Inner {
         }
     }
 
-    /// Extra room some elements need on their first line: a task's
-    /// checkbox (whenever it shows: hidden marker, or raw mode, ED-06) and a
-    /// callout's icon (while its markers are hidden). Returns the tag, the
-    /// line, and whether the room is wanted now.
-    fn room(&self, st: &State, i: usize) -> Option<(&gtk::TextTag, Range, bool)> {
+    /// Tags some elements need besides hiding their markers, each with the
+    /// range it covers and whether it's wanted now:
+    /// - a task's checkbox room (whenever the checkbox shows: hidden marker,
+    ///   or raw mode, ED-06), a callout's icon room (while hidden)
+    /// - a hidden image's or table's last newline, collapsed to carry the
+    ///   widget's reserved space (§6.1 G7)
+    /// - a revealed table, in monospace so its columns line up (ED-12).
+    fn rooms(&self, st: &State, i: usize) -> Vec<(&gtk::TextTag, Range, bool)> {
         let el = &st.model.elements[i];
         let active = st.active.get(i).copied().unwrap_or(false);
-        let (tag, wanted) = match el.kind {
-            ElementKind::Task => (&self.tags.task_line, st.raw || !active),
-            ElementKind::Callout => (&self.tags.callout_room, !Self::shown(st, i)),
-            ElementKind::Image => {
-                // §6.1 G7: a hidden image's line collapses to its newline,
-                // in a tiny font, which carries the image's reserved space.
-                let l = el.range.end.line;
-                let newline = Range::new(Pos::new(l, i32::MAX), Pos::new(l + 1, 0));
-                return Some((&self.tags.collapse, newline, !Self::shown(st, i)));
-            }
-            _ => return None,
-        };
-        let l = el.range.start.line;
-        Some((tag, Range::new(Pos::new(l, 0), Pos::new(l + 1, 0)), wanted))
+        let shown = Self::shown(st, i);
+        let first = el.range.start.line;
+        let line = Range::new(Pos::new(first, 0), Pos::new(first + 1, 0));
+        let last = el.range.end.line;
+        let newline = Range::new(Pos::new(last, i32::MAX), Pos::new(last + 1, 0));
+        match el.kind {
+            ElementKind::Task => vec![(&self.tags.task_line, line, st.raw || !active)],
+            ElementKind::Callout => vec![(&self.tags.callout_room, line, !shown)],
+            ElementKind::Image => vec![(&self.tags.collapse, newline, !shown)],
+            ElementKind::Table => vec![
+                (&self.tags.collapse, newline, !shown),
+                (&self.tags.table_raw, el.range, shown),
+            ],
+            _ => Vec::new(),
+        }
     }
 
     /// Restyle lines `first..=last` from scratch: clear every tag there,
@@ -546,10 +571,10 @@ impl Inner {
                     self.apply(self.hiding_tag(&st, i), m);
                 }
             }
-            if let Some((tag, r, true)) = self.room(&st, i)
-                && let Some(r) = clip(&r)
-            {
-                self.apply(tag, r);
+            for (tag, r, wanted) in self.rooms(&st, i) {
+                if wanted && let Some(r) = clip(&r) {
+                    self.apply(tag, r);
+                }
             }
         }
     }
@@ -620,8 +645,54 @@ impl Inner {
         true
     }
 
+    /// ED-12, §6.1 G6: a collapsed table has no visible line to stop on,
+    /// so moving down by a line jumps over it. Send the cursor to its first
+    /// row when moving down, or its last row when moving up, instead.
+    /// Returns true if it moved.
+    fn redirect_into_table(&self) -> bool {
+        let b = &self.buffer;
+        let insert = b.iter_at_mark(&b.get_insert());
+        let c = to_pos(&insert);
+        let (prev, dir, stale) = {
+            let mut st = self.state.borrow_mut();
+            let prev = st.last_cursor.replace(c);
+            let dir = st.line_move.take();
+            (prev, dir, st.scheduled || st.pointer_down)
+        };
+        let (Some(prev), Some(dir)) = (prev, dir) else {
+            return false;
+        };
+        if stale || insert != b.iter_at_mark(&b.selection_bound()) {
+            return false;
+        }
+        let target = {
+            let st = self.state.borrow();
+            st.model.widgets.iter().find_map(|w| match w {
+                burrow_core::markdown::Widget::Table {
+                    element,
+                    first_line: first,
+                    last_line: last,
+                    ..
+                } if !st.active.get(*element).copied().unwrap_or(true) => {
+                    if dir > 0 && prev.line < *first && c.line >= *first && c.line != *first {
+                        Some(Pos::new(*first, 0))
+                    } else if dir < 0 && prev.line > *last && c.line <= *last && c.line != *last {
+                        Some(Pos::new(*last, 0))
+                    } else {
+                        None
+                    }
+                }
+                _ => None,
+            })
+        };
+        let Some(p) = target else { return false };
+        self.state.borrow_mut().last_cursor = Some(p);
+        b.place_cursor(&self.iter(p));
+        true
+    }
+
     fn update_active(&self) {
-        if self.keep_cursor_out_of_front_matter() {
+        if self.keep_cursor_out_of_front_matter() || self.redirect_into_table() {
             return; // moving the cursor re-enters this
         }
         let new = {
@@ -661,7 +732,7 @@ impl Inner {
                     self.apply(tag, *m);
                 }
             }
-            if let Some((room, r, wanted)) = self.room(&st, i) {
+            for (room, r, wanted) in self.rooms(&st, i) {
                 if wanted {
                     self.apply(room, r);
                 } else {
@@ -674,6 +745,7 @@ impl Inner {
                     | ElementKind::Rule
                     | ElementKind::CodeBlock
                     | ElementKind::Callout
+                    | ElementKind::Table
             );
         }
         drop(st);
```

Append to `crates/burrow/src/style.css`:
```css
/* Table grids (ED-12): a header row, rounded corners, a 1 px border. */
.md-table {
  border: 1px solid alpha(@view_fg_color, 0.09);
  border-radius: 10px;
  background-color: @view_bg_color;
}
.md-table label { padding: 8px 14px; }
.md-table label.head {
  font-weight: 600;
  background-color: alpha(@view_fg_color, 0.05);
}
.md-table label.cell { border-top: 1px solid alpha(@view_fg_color, 0.09); }
```

- [x] **Step 4: Run the checks and look**

```bash
cargo clippy --workspace --all-targets -- -D warnings
for f in target/fixtures/r1.md docs/spike/home-server.md; do
  tools/xvfb/run.sh --fidelity $f | grep -E '^(PASS|FAIL|SKIP)'
done
tools/xvfb/run.sh --nav target/fixtures/r1.md | grep 'table'
tools/xvfb/shot.sh table --dev-open target/fixtures/r1.md --scroll 36
tools/xvfb/shot.sh table-raw --dev-open target/fixtures/r1.md --scroll 36 --cursor 49:4
tools/xvfb/shot.sh table-dark --dev-open target/fixtures/r1.md --scroll 36 --dark
```
Expected: 14 `PASS` lines per note, the two table walks above, and the
screenshots as described under **Verification**.

- [x] **Step 5: Commit**

```bash
git add crates/burrow
git commit -m "feat(editor): table grids, monospace reveal, redirected entry (ED-12, G6, G7)"
```

### Task 17: Benchmarks (TEST-03, PERF-01 to PERF-04)

Write the measurements before making restyling incremental, so Task 18 is
driven by failing numbers. The targets are spec §6.2's:
- the median meets the target, and p95 stays within 1.5×
- release build, in-process.

PERF-02 has no number in the spec, only "visible region, only when the
layout changed", against the spike's 8 ms per frame. The bench uses
**4 ms** for one positioning pass. PERF-05 (indexing and search) is
milestone 4's and 6's.

**Verification:** container-verified (release build, under Xvfb, on Ben's
machine). Baseline, before Task 18, on `long-5000.md`:
```
== 5000 lines, 86473 bytes
info parse: median 2.56 ms (PERF-01 re-parses per block above 8 ms)
FAIL PERF-03 open, first screen styled: median 242.99 ms, p95 247.16 ms (target 200 ms)
FAIL PERF-01 keystroke: median 115.02 ms, p95 127.08 ms (target 16 ms)
FAIL PERF-01 structural edit, visible region: median 125.33 ms, p95 135.90 ms (target 16 ms)
PASS PERF-01 structural edit, idle chunk: median 0.00 ms, p95 0.00 ms (target 8 ms)
PASS PERF-01 structural edit, whole note: median 125.33 ms, p95 135.90 ms (target 250 ms)
PASS PERF-02 position overlays: median 0.10 ms, p95 0.34 ms (target 4 ms)
PASS PERF-04 cursor move: median 0.04 ms, p95 0.67 ms (target 1 ms)
text unchanged after the cursor sweep: true
```
Parsing the whole note takes 2.6 ms, well under the 8 ms at which PERF-01
says to re-parse per block, so whole-note parsing stays.

**Files:**
- Create: `crates/burrow/src/dev/bench.rs`
- Modify: `crates/burrow/src/dev/mod.rs`, `crates/burrow/src/dev/window.rs`,
  `crates/burrow/src/editor/mod.rs`

**Interfaces:**
- Consumes:
  - `LiveEditor::{load, reparse_now, place_cursor, text, with_model}`
  - `dev::fidelity::pump`
  - `fixture` files from Task 8.
- Produces:
  - `dev::bench::run(&LiveEditor, original: &str) -> bool`
  - `LiveEditor::position_now() -> u128`
  - `LiveEditor::drain_restyle() -> Vec<u128>`, the durations of the idle
    restyle chunks. It's empty until Task 18.
  - `--bench` exits 1 if any target fails.

- [x] **Step 1: Write the bench**

`crates/burrow/src/dev/bench.rs`:
```rust
//! `burrow --bench FILE`: the editor performance checks (spec §6.2,
//! TEST-03). Run it in a release build under Xvfb:
//! `tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md`.
//!
//! Each target passes when the median meets it and p95 stays within 1.5×.

use super::fidelity::pump;
use crate::editor::LiveEditor;
use burrow_core::markdown::{Pos, Widget, parse};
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
    let samples: Vec<u128> = (0..5)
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

    // PERF-04: cursor moves that reveal and hide.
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
```

`crates/burrow/src/dev/mod.rs`: add `pub mod bench;`.

`crates/burrow/src/dev/window.rs`:
```diff
--- a/crates/burrow/src/dev/window.rs
+++ b/crates/burrow/src/dev/window.rs
@@ -115,7 +115,14 @@ fn run_mode(args: &DevArgs, editor: &LiveEditor, text: &str) {
                 super::nav::run(&ed);
                 0
             }
-            Mode::Bench | Mode::Open => 0,
+            Mode::Bench => {
+                if super::bench::run(&ed, &text) {
+                    0
+                } else {
+                    1
+                }
+            }
+            Mode::Open => 0,
         };
         std::process::exit(code);
     });
```

`crates/burrow/src/editor/mod.rs`:
```diff
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -357,6 +357,20 @@ impl LiveEditor {
         }
     }
 
+    /// Position the overlays now; returns how long it took, in µs (PERF-02).
+    pub fn position_now(&self) -> u128 {
+        let t = Instant::now();
+        self.inner.position_overlays();
+        t.elapsed().as_micros()
+    }
+
+    /// Run any restyling still queued for idle time to completion, and
+    /// return how long each idle chunk took, in µs (PERF-01). Restyling is
+    /// all synchronous for now, so there is nothing to drain.
+    pub fn drain_restyle(&self) -> Vec<u128> {
+        Vec::new()
+    }
+
     /// Each image widget's displayed size, and whether its picture (rather
     /// than a placeholder) shows, in model order.
     pub fn image_states(&self) -> Vec<((i32, i32), bool)> {
```

- [x] **Step 2: Run it for a baseline**

```bash
cargo clippy --workspace --all-targets -- -D warnings
tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md | grep -E '^(PASS|FAIL|info|==|text)'
```
Expected: about the baseline above. PERF-03 and both PERF-01 sync figures
FAIL; that is Task 18's job. The first release build in the container takes
several minutes.

- [x] **Step 3: Commit**

```bash
git add crates/burrow
git commit -m "test(editor): performance bench against the 5,000-line fixture (TEST-03)"
```

### Task 18: Incremental restyle and on-screen overlays (PERF-01 to PERF-04)

**Verification:** container-verified. Release build under Xvfb:
```
== 5000 lines, 86473 bytes
info parse: median 2.42 ms (PERF-01 re-parses per block above 8 ms)
PASS PERF-03 open, first screen styled: median 8.07 ms, p95 8.07 ms (target 200 ms)
info re-load into a shown editor: 59.49 ms
PASS PERF-01 keystroke: median 3.49 ms, p95 3.98 ms (target 16 ms)
PASS PERF-01 structural edit, visible region: median 2.50 ms, p95 2.68 ms (target 16 ms)
PASS PERF-01 structural edit, idle chunk: median 6.11 ms, p95 6.16 ms (target 8 ms)
PASS PERF-01 structural edit, whole note: median 21.12 ms, p95 22.27 ms (target 250 ms)
PASS PERF-02 position overlays: median 0.09 ms, p95 0.11 ms (target 4 ms)
PASS PERF-04 cursor move: median 0.04 ms, p95 0.07 ms (target 1 ms)
text unchanged after the cursor sweep: true

== 60664 lines, 1048665 bytes
info parse: median 42.31 ms (PERF-01 re-parses per block above 8 ms)
PASS PERF-03 open, first screen styled: median 68.72 ms, p95 68.72 ms (target 200 ms)
info re-load into a shown editor: 2003.64 ms
```
`--fidelity` passes 17 checks on `r1.md`, `home-server.md` and
`long-5000.md`. Three of them compare the incremental restyle,
character by character, with a from-scratch one:
- after typing
- after an unclosed fence (whose idle chunks cover the whole note)
- after undoing that fence.

**What the measurements forced:**
1. **Whole-note restyling** took 115 ms per keystroke (Task 17's
   baseline). The incremental restyle is diff-driven (Task 7).
2. **Overlays for a whole long note:** binding every widget made 1 MB
   notes unusable. That's thousands of checkboxes, images and grids, which
   GTK allocates on every layout: 320 to 830 ms per re-parse. Overlays are
   now bound only for the visible lines ± 60, and the pools stay small.
   Space for images and tables is reserved for *every* widget, bound or
   not, through shared tags keyed by height. That keeps G4 (the tag table
   grows with distinct heights, not with edits) and stops scrolling from
   jumping. Table heights are estimated (37 px a row) until measured.
3. **Replacing styled text:** `set_text` over a fully styled 1 MB buffer
   took 17 s. `load` now calls `remove_all_tags` first.
4. **Re-loading into a shown editor** is still slow (2 s for 1 MB). It's
   logged, not judged: opening at start-up, in a fresh editor, takes 69 ms.
   *Milestone 3 must open each note in a fresh buffer* (it also needs one
   for undo history per visit, ED-17), or profile this first.
5. **Typing in the 1 MB note** re-parses 1 MB, about 45 ms. §6.2 sets
   PERF-01 on the 5,000-line note (2.4 ms there), so whole-note parsing
   stays, as the spec allows. This is noted for Ben's checklist.

**Files:**
- Create: `crates/burrow/src/editor/restyle.rs`
- Modify:
  - `crates/burrow/src/editor/overlays.rs`, rewritten: lazy binding and
    shared space tags
  - `crates/burrow/src/editor/mod.rs`
  - `crates/burrow-core/src/markdown/{diff.rs,mod.rs}`
  - `crates/burrow/src/dev/{bench.rs,fidelity.rs}`
- Test: `crates/burrow-core/tests/diff.rs`

**Interfaces:**
- Consumes:
  - `line_signatures`, `dirty_spans`, `Edit` and `LineSpan` (Task 7)
  - `restyle_lines` and `rooms` (Tasks 11 and 16)
  - the bench (Task 17).
- Produces:
  - Core:
    - `Edit::map_line(old_line) -> i32`
    - `shift_spans(&[LineSpan], Edit) -> Vec<LineSpan>`
    - `merge_spans(Vec<LineSpan>) -> Vec<LineSpan>`
  - Editor:
    - `Inner::{note_edit, reparse_now, restyle_chunk, space_tag,
      space_tags, reserved_height, unbind_overlays, column_changed}`
    - `restyle::line_breaks(&str) -> i32`
    - `overlays::WIDGET_GAP`
  - `LiveEditor`:
    - `style_snapshot() -> Vec<u64>`, `restyle_all()` and `load_us()`
    - `drain_restyle()`, which now runs the queued chunks.
  - `State` fields: `pending_edit`, `sigs`, `queue`, `full_restyle` and
    `load_us`.
  - `Inner` fields: `space_tags`, `table_heights` and `chunks_pending`.
  - `rooms()` now returns owned `gtk::TextTag`s, and includes the space
    tag.
- **Restyle rules:**
  - Up to 400 dirty lines are restyled synchronously.
  - Beyond that, the visible lines ± 60 are restyled synchronously and the
    rest in idle chunks of 40 lines, within a 6 ms budget per chunk.
  - The spans still queued from an earlier edit move with each new edit.
  - A full restyle happens on `load`, on raw-mode changes, and whenever an
    edit's line count doesn't add up (a `\n` typed after a `\r` joins into
    one `\r\n`).

- [x] **Step 1: Write the failing core tests**

Append to `crates/burrow-core/tests/diff.rs`:
```diff
--- a/crates/burrow-core/tests/diff.rs
+++ b/crates/burrow-core/tests/diff.rs
@@ -82,3 +82,37 @@ fn edits_merge_in_order() {
         }
     );
 }
+
+fn span(first: i32, last: i32) -> LineSpan {
+    LineSpan { first, last }
+}
+
+#[test]
+fn pending_spans_follow_an_edit() {
+    // Two lines inserted at line 5.
+    let e = Edit::insert(5, 2);
+    assert_eq!(e.map_line(3), 3);
+    assert_eq!(e.map_line(9), 11);
+    assert_eq!(
+        shift_spans(&[span(0, 2), span(10, 20)], e),
+        [span(0, 2), span(12, 22)]
+    );
+    // Lines 4..=8 deleted down to one: the span inside collapses onto it.
+    let d = Edit::delete(4, 8);
+    assert_eq!(
+        shift_spans(&[span(5, 7), span(9, 9)], d),
+        [span(4, 4), span(5, 5)]
+    );
+}
+
+#[test]
+fn spans_merge_when_they_touch_or_overlap() {
+    let merged = merge_spans(vec![
+        span(10, 12),
+        span(0, 3),
+        span(4, 5),
+        span(11, 20),
+        span(30, 30),
+    ]);
+    assert_eq!(merged, [span(0, 5), span(10, 20), span(30, 30)]);
+}
```
Run: `cargo test -p burrow-core --test diff`
Expected: FAIL to compile (`shift_spans`, `merge_spans`, `map_line`).

- [x] **Step 2: Implement them**

```diff
--- a/crates/burrow-core/src/markdown/diff.rs
+++ b/crates/burrow-core/src/markdown/diff.rs
@@ -162,3 +162,43 @@ pub fn dirty_spans(old: &[u64], new: &[u64], edit: Edit) -> Vec<LineSpan> {
     }
     spans
 }
+
+impl Edit {
+    /// Where old line `l` is in the new text. Lines inside the edited
+    /// region map into the new region (which is dirty anyway).
+    pub fn map_line(self, l: i32) -> i32 {
+        let old_last = self.last - self.delta;
+        if l < self.first {
+            l
+        } else if l > old_last {
+            l + self.delta
+        } else {
+            l.min(self.last)
+        }
+    }
+}
+
+/// Spans recorded before an edit (still waiting for idle restyle, say),
+/// moved to the new text's lines.
+pub fn shift_spans(spans: &[LineSpan], edit: Edit) -> Vec<LineSpan> {
+    spans
+        .iter()
+        .map(|s| LineSpan {
+            first: edit.map_line(s.first),
+            last: edit.map_line(s.last).max(edit.map_line(s.first)),
+        })
+        .collect()
+}
+
+/// Sort and merge spans that overlap or touch.
+pub fn merge_spans(mut spans: Vec<LineSpan>) -> Vec<LineSpan> {
+    spans.sort_by_key(|s| s.first);
+    let mut out: Vec<LineSpan> = Vec::with_capacity(spans.len());
+    for s in spans {
+        match out.last_mut() {
+            Some(prev) if s.first <= prev.last + 1 => prev.last = prev.last.max(s.last),
+            _ => out.push(s),
+        }
+    }
+    out
+}
```
```diff
--- a/crates/burrow-core/src/markdown/mod.rs
+++ b/crates/burrow-core/src/markdown/mod.rs
@@ -6,7 +6,7 @@ mod parse;
 mod pos;
 mod reveal;
 
-pub use diff::{Edit, LineSpan, dirty_spans, line_signatures};
+pub use diff::{Edit, LineSpan, dirty_spans, line_signatures, merge_spans, shift_spans};
 pub use model::*;
 pub use parse::parse;
 pub use pos::{Caret, Pos, Range};
```
Run: `cargo test -p burrow-core`
Expected: all pass (diff 9).

- [x] **Step 3: Write the failing fidelity checks**

Add the incremental-versus-full comparisons to
`crates/burrow/src/dev/fidelity.rs`:
```diff
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -53,9 +53,46 @@ pub fn run(ed: &LiveEditor, original: &str) -> Report {
     ed.load(original);
     tables(ed, original, &mut r);
     ed.load(original);
+    structural_edit(ed, original, &mut r);
+    ed.load(original);
     r
 }
 
+/// PERF-01: after a structural edit (opening a fence nothing closes), the
+/// visible-first,
+/// then idle-chunked restyle ends up exactly like a full restyle.
+fn structural_edit(ed: &LiveEditor, original: &str, r: &mut Report) {
+    let b = ed.buffer().clone();
+    let line = ed.first_body_pos().line + 1;
+    let mut it = ed.view().iter_at(Pos::new(line, 0));
+    b.begin_user_action();
+    b.insert(&mut it, "````\n");
+    b.end_user_action();
+    ed.reparse_now();
+    ed.drain_restyle();
+    let incremental = ed.style_snapshot();
+    ed.restyle_all();
+    let first_diff = incremental
+        .iter()
+        .zip(&ed.style_snapshot())
+        .position(|(a, b)| a != b);
+    r.check(
+        "a structural edit's chunked restyle matches a full restyle",
+        first_diff.is_none(),
+        || format!("first differing character offset {first_diff:?}"),
+    );
+    b.undo();
+    ed.reparse_now();
+    ed.drain_restyle();
+    let undone = ed.style_snapshot();
+    ed.restyle_all();
+    r.check(
+        "undoing it restores the text and the styling",
+        ed.text() == original && undone == ed.style_snapshot(),
+        || "text or styling differs after undo".into(),
+    );
+}
+
 /// ED-12 and FILE-03: arrowing down into a collapsed table lands on its
 /// first row, and walking through it without typing changes nothing.
 fn tables(ed: &LiveEditor, original: &str, r: &mut Report) {
@@ -271,6 +308,17 @@ fn type_then_undo(ed: &LiveEditor, original: &str, r: &mut Report) {
         b.end_user_action();
         ed.reparse_now();
     }
+    // PERF-01: the incremental restyle must match a full one exactly.
+    ed.drain_restyle();
+    let incremental = ed.style_snapshot();
+    ed.restyle_all();
+    let full = ed.style_snapshot();
+    let first_diff = incremental.iter().zip(&full).position(|(a, b)| a != b);
+    r.check(
+        "incremental restyle matches a full restyle",
+        first_diff.is_none() && incremental.len() == full.len(),
+        || format!("first differing character offset {first_diff:?}"),
+    );
     let mut undos = 0;
     while b.can_undo() && undos < 1000 {
         b.undo();
```

- [x] **Step 4: Write the incremental restyle**

`crates/burrow/src/editor/restyle.rs`:
```rust
//! Incremental restyling (spec PERF-01 to PERF-03).
//!
//! Every edit re-parses the whole note (about 3 ms for 5,000 lines), then
//! compares per-line model signatures with the previous ones to find the
//! lines whose styling changed. Those lines are restyled:
//! - all at once when there are few of them (an ordinary keystroke)
//! - otherwise the visible ones at once, and the rest in idle chunks of at
//!   most `CHUNK_BUDGET` (a structural edit such as typing a fence, or
//!   opening a note).
//!
//! Tags move with the text, so lines outside the dirty spans keep their
//! styling even when an edit shifts them.

use super::{Inner, Timing};
use burrow_core::markdown::{
    Edit, LineSpan, active_elements, dirty_spans, line_signatures, merge_spans, parse, shift_spans,
};
use relm4::gtk::{glib, prelude::*};
use std::time::{Duration, Instant};

/// Up to this many dirty lines are restyled synchronously.
const SYNC_LINES: i32 = 400;
/// Lines either side of the visible ones that count as visible.
const VISIBLE_SLACK: i32 = 60;
/// Time an idle restyle chunk may take (PERF-01: at most 8 ms).
const CHUNK_BUDGET: Duration = Duration::from_millis(6);
/// Lines restyled between budget checks.
const CHUNK_LINES: i32 = 40;

/// GTK line breaks in `s`: `\n`, `\r\n`, a lone `\r`, U+2029 (FILE-01).
pub(super) fn line_breaks(s: &str) -> i32 {
    let mut n = 0;
    let mut prev_cr = false;
    for c in s.chars() {
        match c {
            '\n' if prev_cr => {}
            '\n' | '\r' | '\u{2029}' => n += 1,
            _ => {}
        }
        prev_cr = c == '\r';
    }
    n
}

/// `spans` minus the lines `top..=bottom`.
fn outside(spans: &[LineSpan], top: i32, bottom: i32) -> Vec<LineSpan> {
    let mut out = Vec::new();
    for s in spans {
        if s.first < top {
            out.push(LineSpan {
                first: s.first,
                last: s.last.min(top - 1),
            });
        }
        if s.last > bottom {
            out.push(LineSpan {
                first: s.first.max(bottom + 1),
                last: s.last,
            });
        }
    }
    out
}

impl Inner {
    /// Record an edit, before GTK applies it, for the next re-parse.
    pub(super) fn note_edit(&self, edit: Edit) {
        let mut st = self.state.borrow_mut();
        st.pending_edit = Some(match st.pending_edit {
            Some(prev) => prev.then(edit),
            None => edit,
        });
    }

    /// Re-parse, then restyle what changed (PERF-01).
    pub(super) fn reparse_now(&self) -> Timing {
        let t0 = Instant::now();
        let model = parse(&self.text());
        let t1 = Instant::now();
        let lines = self.buffer.line_count();
        let sigs = line_signatures(&model, lines);
        let active = active_elements(&model, self.cursor());
        let dirty = {
            let mut st = self.state.borrow_mut();
            let edit = st.pending_edit.take().unwrap_or(Edit {
                first: lines,
                last: lines - 1,
                delta: 0,
            });
            // A full restyle when asked, on the first parse, or when the
            // edit's line count doesn't add up (an inserted `\n` that joined
            // a `\r` before it into one `\r\n`, say).
            let full = std::mem::take(&mut st.full_restyle)
                || st.sigs.is_empty()
                || st.sigs.len() as i32 + edit.delta != lines;
            let mut spans = if full {
                vec![LineSpan {
                    first: 0,
                    last: lines - 1,
                }]
            } else {
                let mut s = dirty_spans(&st.sigs, &sigs, edit);
                s.extend(shift_spans(&st.queue, edit));
                // Elements that were active may need hiding again.
                for (i, on) in st.active.iter().enumerate() {
                    if *on && let Some(e) = st.model.elements.get(i) {
                        s.push(LineSpan {
                            first: edit.map_line(e.range.start.line),
                            last: edit.map_line(e.range.end.line),
                        });
                    }
                }
                s
            };
            for (i, on) in active.iter().enumerate() {
                if *on {
                    let r = model.elements[i].range;
                    spans.push(LineSpan {
                        first: r.start.line,
                        last: r.end.line,
                    });
                }
            }
            st.queue.clear();
            st.scheduled = false;
            st.model = model;
            st.active = active;
            st.sigs = sigs;
            merge_spans(spans)
                .into_iter()
                .map(|s| LineSpan {
                    first: s.first.max(0),
                    last: s.last.min(lines - 1),
                })
                .filter(|s| s.first <= s.last)
                .collect::<Vec<_>>()
        };
        self.restyle_spans(&dirty);
        self.refresh_decos();
        self.unbind_overlays();
        self.position_overlays();
        let timing = Timing {
            parse_us: (t1 - t0).as_micros(),
            style_us: t1.elapsed().as_micros(),
        };
        self.state.borrow_mut().timing = timing;
        timing
    }

    /// Restyle `spans` now if they're few, else the visible part now and
    /// the rest in idle chunks.
    fn restyle_spans(&self, spans: &[LineSpan]) {
        let total: i32 = spans.iter().map(|s| s.last - s.first + 1).sum();
        if total <= SYNC_LINES {
            for s in spans {
                self.restyle_lines(s.first, s.last);
            }
            return;
        }
        let (top, bottom) = self.view.visible_lines();
        let (top, bottom) = (top - VISIBLE_SLACK, bottom + VISIBLE_SLACK);
        for s in spans {
            let (a, b) = (s.first.max(top), s.last.min(bottom));
            if a <= b {
                self.restyle_lines(a, b);
            }
        }
        self.state.borrow_mut().queue = outside(spans, top, bottom);
        self.schedule_chunks();
    }

    fn schedule_chunks(&self) {
        if self.chunks_pending.replace(true) {
            return;
        }
        let w = self.me.borrow().clone();
        glib::idle_add_local(move || {
            let Some(i) = w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if i.restyle_chunk().is_some() && !i.state.borrow().queue.is_empty() {
                glib::ControlFlow::Continue
            } else {
                i.chunks_pending.set(false);
                glib::ControlFlow::Break
            }
        });
    }

    /// Restyle queued lines for up to `CHUNK_BUDGET`. Returns how long it
    /// took (µs), or None if nothing was queued.
    pub(super) fn restyle_chunk(&self) -> Option<u128> {
        let t = Instant::now();
        let mut did = false;
        while t.elapsed() < CHUNK_BUDGET {
            let next = {
                let mut st = self.state.borrow_mut();
                let Some(s) = st.queue.first_mut() else { break };
                let piece = LineSpan {
                    first: s.first,
                    last: (s.first + CHUNK_LINES - 1).min(s.last),
                };
                if piece.last == s.last {
                    st.queue.remove(0);
                } else {
                    s.first = piece.last + 1;
                }
                piece
            };
            self.restyle_lines(next.first, next.last);
            did = true;
        }
        if did {
            self.schedule_position();
        }
        did.then(|| t.elapsed().as_micros())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_gtk_line_breaks() {
        assert_eq!(line_breaks("a\nb\r\nc\rd\u{2029}e"), 4);
        assert_eq!(line_breaks("plain"), 0);
        assert_eq!(line_breaks("\r\n\r\n"), 2);
    }

    #[test]
    fn outside_cuts_out_the_visible_lines() {
        let s = |a, b| LineSpan { first: a, last: b };
        assert_eq!(outside(&[s(0, 100)], 10, 20), [s(0, 9), s(21, 100)]);
        assert_eq!(outside(&[s(12, 15)], 10, 20), []);
        assert_eq!(outside(&[s(0, 5), s(30, 40)], 10, 20), [s(0, 5), s(30, 40)]);
    }
}
```

- [x] **Step 5: Bind overlays near the screen only, with shared space tags**

Replace `crates/burrow/src/editor/overlays.rs` with:
```rust
//! Widgets floated over the text: task checkboxes, images and table grids.
//!
//! - **Only near the screen.** Widgets are bound to overlays only for the
//!   visible lines plus `WINDOW_SLACK` either side; the rest of a long note
//!   has none. A 1 MB note has thousands of tasks, images and tables, and
//!   GTK allocates every overlay child on every layout (PERF-02, PERF-03).
//! - **Pooled.** GTK can't remove a text view's overlay children (§6.1 G4),
//!   so overlays come from per-kind pools; unbound ones are hidden.
//! - **Space without widgets.** Every image and table reserves its height
//!   below its line with a shared, height-keyed `pixels-below-lines` tag
//!   (`Inner::space_tag`), bound or not, so scrolling never jumps. The tag
//!   table grows with the number of distinct heights, not with edits (G4).
//! - **Routed clicks.** Overlay children never get clicks (§6.1 G5). A
//!   capture-phase click gesture on the view hit-tests them and acts for
//!   them, so they're display widgets only.

use super::Inner;
use super::images;
use super::tags::TASK_INDENT;
use burrow_core::markdown::{ImageSource, Pos, Widget};
use relm4::gtk::{self, gdk, glib, graphene, prelude::*};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;

/// Lines beyond the visible ones whose widgets are bound and positioned.
const WINDOW_SLACK: i32 = 60;
/// Space between an image or table and the text below it.
pub(super) const WIDGET_GAP: i32 = 12;
/// Estimated height of a table row before the grid is measured.
const ROW_ESTIMATE: i32 = 37;

struct TaskSlot {
    button: gtk::CheckButton,
    at: Option<(i32, i32)>,
}

struct ImageSlot {
    frame: gtk::Box,
    picture: gtk::Picture,
    placeholder: gtk::Box,
    icon: gtk::Image,
    title: gtk::Label,
    note: gtk::Label,
    at: Option<(i32, i32)>,
}

struct TableSlot {
    grid: gtk::Grid,
    /// Hash of the rows the grid shows, to skip rebuilding it.
    rows: u64,
    width: i32,
    at: Option<(i32, i32)>,
}

/// An image overlay's size request, and whether its picture shows.
pub type ImageState = ((i32, i32), bool);

/// A decoded image, or why there isn't one.
#[derive(Clone)]
pub(super) enum Texture {
    Loading,
    Ready(gdk::Texture),
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Task,
    Image,
    Table,
}

/// The pools, and which slot each bound model widget uses.
#[derive(Default)]
pub(super) struct Pools {
    tasks: Vec<TaskSlot>,
    images: Vec<ImageSlot>,
    tables: Vec<TableSlot>,
    /// Model widget index → (kind, slot index).
    bound: HashMap<usize, (Kind, usize)>,
}

impl Pools {
    fn widget(&self, (kind, k): (Kind, usize)) -> gtk::Widget {
        match kind {
            Kind::Task => self.tasks[k].button.clone().upcast(),
            Kind::Image => self.images[k].frame.clone().upcast(),
            Kind::Table => self.tables[k].grid.clone().upcast(),
        }
    }

    fn in_use(&self, kind: Kind) -> Vec<usize> {
        self.bound
            .values()
            .filter(|(k, _)| *k == kind)
            .map(|(_, i)| *i)
            .collect()
    }
}

fn hash_rows(rows: &[Vec<String>]) -> u64 {
    let mut h = DefaultHasher::new();
    rows.hash(&mut h);
    h.finish()
}

impl Inner {
    /// The shared space tag for a height (§6.1 G7, G4).
    pub(super) fn space_tag(&self, height: i32) -> gtk::TextTag {
        self.space_tags
            .borrow_mut()
            .entry(height)
            .or_insert_with(|| {
                let t = gtk::TextTag::builder().pixels_below_lines(height).build();
                self.buffer.tag_table().add(&t);
                t
            })
            .clone()
    }

    /// Every space tag made so far, for clearing a span.
    pub(super) fn space_tags(&self) -> Vec<gtk::TextTag> {
        self.space_tags.borrow().values().cloned().collect()
    }

    fn column(&self) -> i32 {
        (self.view.width() - 2 * self.view.column_margin()).max(1)
    }

    /// The height to reserve under widget `w`'s line, gap included: the
    /// image's display size (ED-11), or the table grid's measured (else
    /// estimated) height (ED-12).
    pub(super) fn reserved_height(&self, w: &Widget) -> Option<i32> {
        match w {
            Widget::Image { source, size, .. } => {
                let tex = images::resolve(&self.base_dir, source)
                    .map(|p| self.textures.borrow().get(&p).cloned());
                let (_, h) = match tex {
                    Some(Some(Texture::Ready(t))) => {
                        images::display_size(Some((t.width(), t.height())), *size, self.column())
                    }
                    Some(None) | Some(Some(Texture::Loading)) => {
                        images::display_size(None, *size, self.column())
                    }
                    _ => images::PLACEHOLDER,
                };
                Some(h + WIDGET_GAP)
            }
            Widget::Table { rows, .. } => {
                let measured = self
                    .table_heights
                    .borrow()
                    .get(&(hash_rows(rows), self.column()))
                    .copied();
                Some(measured.unwrap_or(rows.len() as i32 * ROW_ESTIMATE + 2) + WIDGET_GAP)
            }
            Widget::Task { .. } => None,
        }
    }

    /// Restyle the line carrying widget `wi`'s space, after its height
    /// changed (an image decoded, a grid measured, the column resized).
    fn refresh_space(&self, wi: usize) {
        let line = match self.state.borrow().model.widgets.get(wi) {
            Some(Widget::Image { line, .. }) => *line,
            Some(Widget::Table { last_line, .. }) => *last_line,
            _ => return,
        };
        self.restyle_lines(line, line);
    }

    /// Forget every binding (after a re-parse, widget indices change).
    pub(super) fn unbind_overlays(&self) {
        let mut pools = self.overlays.borrow_mut();
        pools.bound.clear();
        for s in &pools.tasks {
            s.button.set_visible(false);
        }
        for s in &pools.images {
            s.frame.set_visible(false);
        }
        for s in &pools.tables {
            s.grid.set_visible(false);
        }
    }

    /// Bind the widgets on lines `top..=bottom` that aren't bound yet, and
    /// unbind the ones that left that window.
    fn bind_window(&self, top: i32, bottom: i32) {
        let widgets = self.state.borrow().model.widgets.clone();
        let line_of = |w: &Widget| match w {
            Widget::Task { line, .. } | Widget::Image { line, .. } => *line,
            Widget::Table { last_line, .. } => *last_line,
        };
        {
            let mut pools = self.overlays.borrow_mut();
            let gone: Vec<usize> = pools
                .bound
                .keys()
                .copied()
                .filter(|wi| {
                    widgets
                        .get(*wi)
                        .is_none_or(|w| line_of(w) < top || line_of(w) > bottom)
                })
                .collect();
            for wi in gone {
                if let Some(slot) = pools.bound.remove(&wi) {
                    pools.widget(slot).set_visible(false);
                }
            }
        }
        for (wi, w) in widgets.iter().enumerate() {
            let l = line_of(w);
            if l < top || l > bottom || self.overlays.borrow().bound.contains_key(&wi) {
                continue;
            }
            let kind = match w {
                Widget::Task { .. } => Kind::Task,
                Widget::Image { .. } => Kind::Image,
                Widget::Table { .. } => Kind::Table,
            };
            let k = self.free_slot(kind);
            self.overlays.borrow_mut().bound.insert(wi, (kind, k));
            self.fill(wi, w, k);
            self.sync_widget(wi);
        }
    }

    /// A free slot of `kind`, creating one if the pool is used up.
    fn free_slot(&self, kind: Kind) -> usize {
        let used = self.overlays.borrow().in_use(kind);
        let len = match kind {
            Kind::Task => self.overlays.borrow().tasks.len(),
            Kind::Image => self.overlays.borrow().images.len(),
            Kind::Table => self.overlays.borrow().tables.len(),
        };
        if let Some(k) = (0..len).find(|k| !used.contains(k)) {
            return k;
        }
        let mut pools = self.overlays.borrow_mut();
        match kind {
            Kind::Task => {
                let button = gtk::CheckButton::new();
                button.set_can_focus(false);
                button.add_css_class("md-task");
                self.view.add_overlay(&button, 0, 0);
                pools.tasks.push(TaskSlot { button, at: None });
            }
            Kind::Image => pools.images.push(self.new_image_slot()),
            Kind::Table => {
                let grid = gtk::Grid::new();
                grid.add_css_class("md-table");
                grid.set_overflow(gtk::Overflow::Hidden);
                self.view.add_overlay(&grid, 0, 0);
                pools.tables.push(TableSlot {
                    grid,
                    rows: 0,
                    width: 0,
                    at: None,
                });
            }
        }
        len
    }

    fn new_image_slot(&self) -> ImageSlot {
        let picture = gtk::Picture::new();
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_can_shrink(true);
        let icon = gtk::Image::new();
        let title = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        let note = gtk::Label::builder().css_classes(["dim-label"]).build();
        let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
        text.set_valign(gtk::Align::Center);
        text.append(&title);
        text.append(&note);
        let placeholder = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        placeholder.add_css_class("md-image-placeholder");
        placeholder.set_hexpand(true);
        placeholder.append(&icon);
        placeholder.append(&text);
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.add_css_class("md-image");
        frame.set_overflow(gtk::Overflow::Hidden);
        frame.append(&picture);
        frame.append(&placeholder);
        self.view.add_overlay(&frame, 0, 0);
        ImageSlot {
            frame,
            picture,
            placeholder,
            icon,
            title,
            note,
            at: None,
        }
    }

    /// Put widget `w`'s content into slot `k` of its kind.
    fn fill(&self, wi: usize, w: &Widget, k: usize) {
        match w {
            Widget::Task { checked, .. } => {
                let pools = self.overlays.borrow();
                pools.tasks[k].button.set_active(*checked);
            }
            Widget::Table { rows, .. } => {
                let mut pools = self.overlays.borrow_mut();
                let slot = &mut pools.tables[k];
                let h = hash_rows(rows);
                if slot.rows != h {
                    fill_grid(&slot.grid, rows);
                    slot.rows = h;
                }
            }
            Widget::Image { source, size, .. } => {
                let tex = images::resolve(&self.base_dir, source).map(|p| self.texture(p, wi));
                let name = match source {
                    ImageSource::Path(p) | ImageSource::Embed(p) => {
                        let p = images::percent_decode(p);
                        p.rsplit('/').next().unwrap_or(&p).to_string()
                    }
                    ImageSource::Remote(url) => url.clone(),
                };
                let (icon, note) = match &tex {
                    Some(Texture::Ready(_)) | Some(Texture::Loading) => ("", ""),
                    Some(Texture::Failed) => ("image-missing-symbolic", ""),
                    None => ("web-browser-symbolic", "Remote images aren't loaded"),
                };
                let reserved = self.reserved_height(w).unwrap_or(0) - WIDGET_GAP;
                let pools = self.overlays.borrow();
                let slot = &pools.images[k];
                let width = match &tex {
                    Some(Texture::Ready(t)) => {
                        slot.picture.set_paintable(Some(t));
                        images::display_size(Some((t.width(), t.height())), *size, self.column()).0
                    }
                    Some(Texture::Loading) => {
                        slot.picture.set_paintable(None::<&gdk::Paintable>);
                        images::display_size(None, *size, self.column()).0
                    }
                    _ => {
                        slot.picture.set_paintable(None::<&gdk::Paintable>);
                        images::PLACEHOLDER.0
                    }
                };
                let loaded = matches!(tex, Some(Texture::Ready(_)));
                slot.picture.set_visible(loaded);
                slot.placeholder.set_visible(!loaded);
                slot.icon
                    .set_icon_name(Some(icon).filter(|i| !i.is_empty()));
                slot.title
                    .set_label(if icon.is_empty() { "" } else { &name });
                slot.note.set_label(note);
                slot.note.set_visible(!note.is_empty());
                slot.frame.set_size_request(width, reserved);
            }
        }
    }

    /// The texture for `path`: from the cache, or start decoding it on a
    /// worker thread (ED-11: images are decoded off the main thread). When
    /// it's ready, widget `wi`'s reserved space and overlay are refreshed.
    fn texture(&self, path: PathBuf, wi: usize) -> Texture {
        if let Some(t) = self.textures.borrow().get(&path) {
            return t.clone();
        }
        self.textures
            .borrow_mut()
            .insert(path.clone(), Texture::Loading);
        let p = path.clone();
        // gdk_texture_new_from_filename is thread-safe (GTK documents it).
        let job = gtk::gio::spawn_blocking(move || gdk::Texture::from_filename(&p).ok());
        let w = self.me.borrow().clone();
        glib::spawn_future_local(async move {
            let tex = job.await.ok().flatten();
            if let Some(i) = w.upgrade() {
                let t = tex.map_or(Texture::Failed, Texture::Ready);
                i.textures.borrow_mut().insert(path, t);
                i.refresh_space(wi);
                i.unbind_overlays();
                i.schedule_position();
            }
        });
        Texture::Loading
    }

    /// Show or hide widget `wi`'s overlay to match its element's state.
    pub(super) fn sync_widget(&self, wi: usize) {
        let st = self.state.borrow();
        let Some(w) = st.model.widgets.get(wi) else {
            return;
        };
        let active = st.active.get(w.element()).copied().unwrap_or(false);
        let pools = self.overlays.borrow();
        match pools.bound.get(&wi) {
            // ED-03: the checkbox becomes the raw `[ ]` while active; ED-06:
            // in raw mode it shows beside the raw marker.
            Some((Kind::Task, k)) => pools.tasks[*k].button.set_visible(st.raw || !active),
            // Images always show; revealing shows their source above them.
            Some((Kind::Image, k)) => pools.images[*k].frame.set_visible(true),
            // ED-12: the grid hides while the raw table shows (raw mode:
            // Ben confirmed Q2, 2026-11-08).
            Some((Kind::Table, k)) => pools.tables[*k].grid.set_visible(!(st.raw || active)),
            None => {}
        }
    }

    /// Re-sync the overlays of the widgets belonging to these elements.
    pub(super) fn sync_widgets_of(&self, elements: &[usize]) {
        let wis: Vec<usize> = {
            let st = self.state.borrow();
            st.model
                .widgets
                .iter()
                .enumerate()
                .filter(|(_, w)| elements.contains(&w.element()))
                .map(|(i, _)| i)
                .collect()
        };
        for wi in wis {
            self.sync_widget(wi);
        }
    }

    /// Bind and move into place the overlays near the visible lines
    /// (PERF-02). Called when something may have moved them.
    pub(super) fn position_overlays(&self) {
        if self.view.width() <= 0 {
            return;
        }
        let (top, bottom) = self.view.visible_lines();
        let (top, bottom) = (top - WINDOW_SLACK, bottom + WINDOW_SLACK);
        self.bind_window(top, bottom);
        let margin = self.view.column_margin();
        let column = self.column();
        let bound: Vec<(usize, (Kind, usize))> = self
            .overlays
            .borrow()
            .bound
            .iter()
            .map(|(a, b)| (*a, *b))
            .collect();
        for (wi, (kind, k)) in bound {
            let Some(w) = self.state.borrow().model.widgets.get(wi).cloned() else {
                continue;
            };
            match (&w, kind) {
                (Widget::Task { element, .. }, Kind::Task) => {
                    let start = self.state.borrow().model.elements[*element].range.start;
                    let rect = self.view.pos_rect(&self.view.iter_at(start));
                    let mut pools = self.overlays.borrow_mut();
                    let slot = &mut pools.tasks[k];
                    let (_, h, _, _) = slot.button.measure(gtk::Orientation::Vertical, -1);
                    let (_, bw, _, _) = slot.button.measure(gtk::Orientation::Horizontal, -1);
                    let x = rect.x() - TASK_INDENT + (TASK_INDENT - bw) / 2 - 4;
                    let y = rect.y() + (rect.height() - h) / 2;
                    if slot.at != Some((x, y)) {
                        self.view.move_overlay(&slot.button, x, y);
                        slot.at = Some((x, y));
                    }
                }
                (Widget::Image { line, .. }, Kind::Image) => {
                    let reserved = self.reserved_height(&w).unwrap_or(0);
                    let (y, h) = self
                        .view
                        .line_yrange(&self.view.iter_at(Pos::new(*line, 0)));
                    let (x, y) = (margin, y + h - reserved + WIDGET_GAP / 2);
                    let mut pools = self.overlays.borrow_mut();
                    let slot = &mut pools.images[k];
                    if slot.at != Some((x, y)) {
                        self.view.move_overlay(&slot.frame, x, y);
                        slot.at = Some((x, y));
                    }
                }
                (
                    Widget::Table {
                        last_line, rows, ..
                    },
                    Kind::Table,
                ) => {
                    let grid = self.overlays.borrow().tables[k].grid.clone();
                    if !grid.is_visible() {
                        continue;
                    }
                    if self.overlays.borrow().tables[k].width != column {
                        self.overlays.borrow_mut().tables[k].width = column;
                        grid.set_size_request(column, -1);
                    }
                    let key = (hash_rows(rows), column);
                    if !self.table_heights.borrow().contains_key(&key) {
                        let (_, nat, _, _) = grid.measure(gtk::Orientation::Vertical, column);
                        self.table_heights.borrow_mut().insert(key, nat);
                        self.refresh_space(wi);
                    }
                    let reserved = self.reserved_height(&w).unwrap_or(0);
                    let (y, h) = self
                        .view
                        .line_yrange(&self.view.iter_at(Pos::new(*last_line, 0)));
                    let (x, y) = (margin, y + h - reserved + WIDGET_GAP / 2);
                    let mut pools = self.overlays.borrow_mut();
                    let slot = &mut pools.tables[k];
                    if slot.at != Some((x, y)) {
                        self.view.move_overlay(&slot.grid, x, y);
                        slot.at = Some((x, y));
                    }
                }
                _ => {}
            }
        }
    }

    /// After the column width changed: images and tables re-size, so their
    /// reserved space changes too.
    pub(super) fn column_changed(&self) {
        let lines: Vec<usize> = self
            .state
            .borrow()
            .model
            .widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| !matches!(w, Widget::Task { .. }))
            .map(|(i, _)| i)
            .collect();
        for wi in lines {
            self.refresh_space(wi);
        }
        self.unbind_overlays();
    }

    /// The model widget whose visible overlay covers (x, y), in the view's
    /// widget coordinates (§6.1 G5).
    pub(super) fn overlay_at(&self, x: f64, y: f64) -> Option<usize> {
        let pools = self.overlays.borrow();
        let point = graphene::Point::new(x as f32, y as f32);
        pools.bound.iter().find_map(|(wi, slot)| {
            let w = pools.widget(*slot);
            (w.is_visible()
                && w.compute_bounds(&self.view)
                    .is_some_and(|b| b.contains_point(&point)))
            .then_some(*wi)
        })
    }

    /// What a click on widget `wi` does: a checkbox toggles; an image puts
    /// the cursor on its line, which shows its source (ED-11); a table puts
    /// it on its first row, which shows the raw table (ED-12).
    pub(super) fn activate_widget(&self, wi: usize) {
        let target = match self.state.borrow().model.widgets.get(wi) {
            Some(Widget::Task { .. }) => None,
            Some(Widget::Image { line, .. }) => Some(Pos::new(*line, i32::MAX)),
            Some(Widget::Table { first_line, .. }) => Some(Pos::new(*first_line, 0)),
            None => return,
        };
        match target {
            None => self.toggle_task(wi),
            Some(p) => {
                self.buffer.place_cursor(&self.iter(p));
                self.view.grab_focus();
            }
        }
    }

    /// ED-19: toggle `[ ]`/`[x]` in the source: exactly one character, as
    /// one undo step.
    pub(super) fn toggle_task(&self, wi: usize) {
        let (symbol, checked) = match self.state.borrow().model.widgets.get(wi) {
            Some(Widget::Task {
                symbol, checked, ..
            }) => (*symbol, *checked),
            _ => return,
        };
        let mut a = self.iter(symbol);
        let mut b = a;
        b.forward_char();
        self.buffer.begin_user_action();
        self.buffer.delete(&mut a, &mut b);
        self.buffer.insert(&mut a, if checked { " " } else { "x" });
        self.buffer.end_user_action();
    }

    /// ED-23: Ctrl+Enter toggles the task on the cursor's line. Returns
    /// false when the line has no task.
    pub(super) fn toggle_task_at_cursor(&self) -> bool {
        let line = {
            let b = &self.buffer;
            b.iter_at_mark(&b.get_insert()).line()
        };
        let wi = self
            .state
            .borrow()
            .model
            .widgets
            .iter()
            .position(|w| matches!(w, Widget::Task { line: l, .. } if *l == line));
        match wi {
            Some(wi) => {
                self.toggle_task(wi);
                true
            }
            None => false,
        }
    }

    /// For tests: the model widget index of the `n`th task.
    pub(super) fn nth_task(&self, n: usize) -> Option<usize> {
        self.state
            .borrow()
            .model
            .widgets
            .iter()
            .enumerate()
            .filter(|(_, w)| matches!(w, Widget::Task { .. }))
            .nth(n)
            .map(|(i, _)| i)
    }

    /// For tests: the centre of widget `wi`'s overlay, if it's showing.
    pub(super) fn overlay_centre(&self, wi: usize) -> Option<(f64, f64)> {
        let pools = self.overlays.borrow();
        let w = pools.widget(*pools.bound.get(&wi)?);
        if !w.is_visible() {
            return None;
        }
        let b = w.compute_bounds(&self.view)?;
        Some((
            (b.x() + b.width() / 2.0) as f64,
            (b.y() + b.height() / 2.0) as f64,
        ))
    }

    /// For tests: each bound image's size request and whether its picture
    /// (not a placeholder) shows, in model order.
    pub(super) fn image_states(&self) -> Vec<ImageState> {
        let pools = self.overlays.borrow();
        let mut v: Vec<(usize, ImageState)> = pools
            .bound
            .iter()
            .filter(|(_, (kind, _))| *kind == Kind::Image)
            .map(|(wi, (_, k))| {
                let s = &pools.images[*k];
                (*wi, (s.frame.size_request(), s.picture.is_visible()))
            })
            .collect();
        v.sort_by_key(|(wi, _)| *wi);
        v.into_iter().map(|(_, s)| s).collect()
    }
}

/// Rebuild a grid's labels: a header row, then the body rows (ED-12). Cell
/// Markdown shows as raw text (rendered cells are v2).
fn fill_grid(grid: &gtk::Grid, rows: &[Vec<String>]) {
    while let Some(c) = grid.first_child() {
        grid.remove(&c);
    }
    for (r, row) in rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let l = gtk::Label::new(Some(cell));
            l.set_xalign(0.0);
            l.set_hexpand(true);
            l.set_wrap(true);
            l.add_css_class(if r == 0 { "head" } else { "cell" });
            grid.attach(&l, c as i32, r as i32, 1, 1);
        }
    }
}
```

- [x] **Step 6: Wire it into the controller**

`crates/burrow/src/editor/mod.rs`. It does the following:
- records edits from `insert-text` and `delete-range`, after the
  front-matter guard
- drops the old `reparse_now`
- adds the new state, the snapshot and timing helpers, and
  `remove_all_tags` in `load`
- makes `rooms()` reserve space
- makes `refresh_decos` linear, through hash sets (it was quadratic in
  the number of elements, which a 5,000-line note made visible).
```diff
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -11,11 +11,12 @@
 pub mod images;
 mod overlays;
 pub mod palette;
+mod restyle;
 pub mod tags;
 pub mod view;
 
 use burrow_core::markdown::{
-    BlockKind, Caret, Cursor, Deco, ElementKind, Model, Pos, Range, active_elements, parse,
+    BlockKind, Caret, Cursor, Deco, ElementKind, Model, Pos, Range, active_elements,
 };
 use relm4::adw;
 use relm4::gtk::{self, glib, prelude::*};
@@ -52,6 +53,16 @@ struct State {
     last_cursor: Option<Pos>,
     /// A keyboard move by lines is under way: +1 down, -1 up.
     line_move: Option<i32>,
+    /// Lines changed since the last re-parse (PERF-01).
+    pending_edit: Option<burrow_core::markdown::Edit>,
+    /// Per-line model signatures from the last re-parse.
+    sigs: Vec<u64>,
+    /// Lines still to restyle in idle chunks.
+    queue: Vec<burrow_core::markdown::LineSpan>,
+    /// Restyle everything at the next re-parse (raw mode switched).
+    full_restyle: bool,
+    /// How long the last `load` took (PERF-03).
+    load_us: u128,
 }
 
 struct Inner {
@@ -64,8 +75,14 @@ struct Inner {
     overlays: RefCell<overlays::Pools>,
     /// Decoded images by path (ED-11).
     textures: RefCell<std::collections::HashMap<PathBuf, overlays::Texture>>,
+    /// Space-reserving tags, one per height (§6.1 G4, G7).
+    space_tags: RefCell<std::collections::HashMap<i32, gtk::TextTag>>,
+    /// Measured table grid heights, by (rows hash, column width).
+    table_heights: RefCell<std::collections::HashMap<(u64, i32), i32>>,
     /// An idle overlay-positioning pass is queued.
     position_pending: Cell<bool>,
+    /// An idle restyle-chunk handler is queued.
+    chunks_pending: Cell<bool>,
     me: RefCell<Weak<Inner>>,
 }
 
@@ -97,7 +114,10 @@ impl LiveEditor {
             state: RefCell::default(),
             overlays: RefCell::default(),
             textures: RefCell::default(),
+            space_tags: RefCell::default(),
+            table_heights: RefCell::default(),
             position_pending: Cell::new(false),
+            chunks_pending: Cell::new(false),
             me: RefCell::default(),
         });
         *inner.me.borrow_mut() = Rc::downgrade(&inner);
@@ -135,6 +155,7 @@ impl LiveEditor {
         let w = Rc::downgrade(&inner);
         inner.view.connect_width_changed(move |_| {
             if let Some(i) = w.upgrade() {
+                i.column_changed();
                 i.schedule_position();
             }
         });
@@ -242,6 +263,22 @@ impl LiveEditor {
                 b.stop_signal_emission_by_name("delete-range");
             }
         });
+        // PERF-01: note which lines each edit touches. Connected after the
+        // guard, so a refused deletion is never recorded.
+        let w = Rc::downgrade(&inner);
+        inner.buffer.connect_delete_range(move |_, s, e| {
+            if let Some(i) = w.upgrade() {
+                let (a, b) = (s.line().min(e.line()), s.line().max(e.line()));
+                i.note_edit(burrow_core::markdown::Edit::delete(a, b));
+            }
+        });
+        let w = Rc::downgrade(&inner);
+        inner.buffer.connect_insert_text(move |_, at, text| {
+            if let Some(i) = w.upgrade() {
+                let n = restyle::line_breaks(text);
+                i.note_edit(burrow_core::markdown::Edit::insert(at.line(), n));
+            }
+        });
         let w = Rc::downgrade(&inner);
         inner.view.connect_margin_changed(move |m| {
             if let Some(i) = w.upgrade() {
@@ -277,12 +314,24 @@ impl LiveEditor {
     /// first body position (ED-05).
     pub fn load(&self, text: &str) {
         let b = &self.inner.buffer;
+        self.inner.state.borrow_mut().full_restyle = true;
+        // Replacing tagged text is pathologically slow in GTK (17 s for a
+        // fully styled 1 MB note, measured); clearing the tags first takes
+        // a fraction of that.
+        let t = Instant::now();
+        b.remove_all_tags(&b.start_iter(), &b.end_iter());
         b.begin_irreversible_action();
         b.set_text(text);
         b.end_irreversible_action();
         self.inner.reparse_now();
         let first = self.first_body_pos();
         self.place_cursor(first);
+        self.inner.state.borrow_mut().load_us = t.elapsed().as_micros();
+    }
+
+    /// How long the last `load` took, in µs (PERF-03).
+    pub fn load_us(&self) -> u128 {
+        self.inner.state.borrow().load_us
     }
 
     /// The buffer's exact text, hidden syntax included.
@@ -309,7 +358,11 @@ impl LiveEditor {
 
     /// Show Markdown Syntax (ED-06): every marker visible.
     pub fn set_raw(&self, raw: bool) {
-        self.inner.state.borrow_mut().raw = raw;
+        {
+            let mut st = self.inner.state.borrow_mut();
+            st.raw = raw;
+            st.full_restyle = true;
+        }
         self.inner.reparse_now();
     }
 
@@ -341,10 +394,31 @@ impl LiveEditor {
     /// its overlay's centre, then act on what was hit (§6.1 G5). Returns
     /// false if no overlay was found there.
     pub fn click_nth_task(&self, n: usize) -> bool {
-        self.inner.position_overlays();
         let Some(wi) = self.inner.nth_task(n) else {
             return false;
         };
+        // Overlays exist only near the screen: bring the task there first.
+        let line = self.with_model(|m| match &m.widgets[wi] {
+            burrow_core::markdown::Widget::Task { line, .. } => *line,
+            _ => 0,
+        });
+        // scroll_to_mark waits for line heights to be known (scroll_to_iter
+        // doesn't, and lands short on a long note).
+        let b = &self.inner.buffer;
+        let mark = b.create_mark(None, &self.inner.view.iter_at(Pos::new(line, 0)), true);
+        self.inner.view.scroll_to_mark(&mark, 0.0, true, 0.0, 0.5);
+        // Let GTK scroll, then allocate the overlays given positions.
+        let ctx = glib::MainContext::default();
+        for _ in 0..2 {
+            for _ in 0..5 {
+                while ctx.pending() {
+                    ctx.iteration(false);
+                }
+                std::thread::sleep(std::time::Duration::from_millis(20));
+            }
+            self.inner.position_overlays();
+        }
+        b.delete_mark(&mark);
         let Some((x, y)) = self.inner.overlay_centre(wi) else {
             return false;
         };
@@ -364,16 +438,42 @@ impl LiveEditor {
         t.elapsed().as_micros()
     }
 
+    /// One value per character: which editor tags cover it. For checking
+    /// that incremental restyling matches a full one.
+    pub fn style_snapshot(&self) -> Vec<u64> {
+        let tags = self.inner.tags.all();
+        let b = &self.inner.buffer;
+        let mut out = Vec::with_capacity(b.char_count() as usize);
+        let mut it = b.start_iter();
+        while !it.is_end() {
+            let on = it.tags();
+            let bits = tags
+                .iter()
+                .enumerate()
+                .filter(|(_, t)| on.contains(t))
+                .fold(0u64, |acc, (i, _)| acc | 1 << i);
+            out.push(bits);
+            it.forward_char();
+        }
+        out
+    }
+
+    /// Restyle the whole note from scratch, synchronously.
+    pub fn restyle_all(&self) {
+        self.inner.state.borrow_mut().full_restyle = true;
+        self.inner.reparse_now();
+        self.drain_restyle();
+    }
+
     /// Run any restyling still queued for idle time to completion, and
-    /// return how long each idle chunk took, in µs (PERF-01). Restyling is
-    /// all synchronous for now, so there is nothing to drain.
+    /// return how long each idle chunk took, in µs (PERF-01).
     pub fn drain_restyle(&self) -> Vec<u128> {
-        Vec::new()
+        std::iter::from_fn(|| self.inner.restyle_chunk()).collect()
     }
 
     /// Each image widget's displayed size, and whether its picture (rather
     /// than a placeholder) shows, in model order.
-    pub fn image_states(&self) -> Vec<((i32, i32), bool)> {
+    pub fn image_states(&self) -> Vec<overlays::ImageState> {
         self.inner.image_states()
     }
 
@@ -459,29 +559,6 @@ impl Inner {
         b.text(&b.start_iter(), &b.end_iter(), true).to_string()
     }
 
-    fn reparse_now(&self) -> Timing {
-        let t0 = Instant::now();
-        let model = parse(&self.text());
-        let t1 = Instant::now();
-        let active = active_elements(&model, self.cursor());
-        {
-            let mut st = self.state.borrow_mut();
-            st.scheduled = false;
-            st.model = model;
-            st.active = active;
-        }
-        self.restyle_lines(0, self.buffer.line_count() - 1);
-        self.refresh_decos();
-        self.rebind_overlays();
-        self.schedule_position();
-        let timing = Timing {
-            parse_us: (t1 - t0).as_micros(),
-            style_us: t1.elapsed().as_micros(),
-        };
-        self.state.borrow_mut().timing = timing;
-        timing
-    }
-
     /// The cursor or selection, as the reveal rules see it.
     fn cursor(&self) -> Cursor {
         let b = &self.buffer;
@@ -523,22 +600,41 @@ impl Inner {
     /// - a hidden image's or table's last newline, collapsed to carry the
     ///   widget's reserved space (§6.1 G7)
     /// - a revealed table, in monospace so its columns line up (ED-12).
-    fn rooms(&self, st: &State, i: usize) -> Vec<(&gtk::TextTag, Range, bool)> {
+    fn rooms(&self, st: &State, i: usize) -> Vec<(gtk::TextTag, Range, bool)> {
         let el = &st.model.elements[i];
         let active = st.active.get(i).copied().unwrap_or(false);
         let shown = Self::shown(st, i);
         let first = el.range.start.line;
         let line = Range::new(Pos::new(first, 0), Pos::new(first + 1, 0));
         let last = el.range.end.line;
+        let last_line = Range::new(Pos::new(last, 0), Pos::new(last + 1, 0));
         let newline = Range::new(Pos::new(last, i32::MAX), Pos::new(last + 1, 0));
+        let t = |tag: &gtk::TextTag| tag.clone();
+        // The widget's reserved height, for images and tables.
+        let space = || {
+            st.model
+                .widgets
+                .iter()
+                .find(|w| w.element() == i)
+                .and_then(|w| self.reserved_height(w))
+                .map(|h| self.space_tag(h))
+        };
         match el.kind {
-            ElementKind::Task => vec![(&self.tags.task_line, line, st.raw || !active)],
-            ElementKind::Callout => vec![(&self.tags.callout_room, line, !shown)],
-            ElementKind::Image => vec![(&self.tags.collapse, newline, !shown)],
-            ElementKind::Table => vec![
-                (&self.tags.collapse, newline, !shown),
-                (&self.tags.table_raw, el.range, shown),
-            ],
+            ElementKind::Task => vec![(t(&self.tags.task_line), line, st.raw || !active)],
+            ElementKind::Callout => vec![(t(&self.tags.callout_room), line, !shown)],
+            ElementKind::Image => {
+                let mut v = vec![(t(&self.tags.collapse), newline, !shown)];
+                v.extend(space().map(|s| (s, last_line, true)));
+                v
+            }
+            ElementKind::Table => {
+                let mut v = vec![
+                    (t(&self.tags.collapse), newline, !shown),
+                    (t(&self.tags.table_raw), el.range, shown),
+                ];
+                v.extend(space().map(|s| (s, last_line, !shown)));
+                v
+            }
             _ => Vec::new(),
         }
     }
@@ -548,7 +644,7 @@ impl Inner {
     fn restyle_lines(&self, first: i32, last: i32) {
         let span = Range::new(Pos::new(first, 0), Pos::new(last + 1, 0));
         let (s, e) = (self.iter(span.start), self.iter(span.end));
-        for t in self.tags.all() {
+        for t in self.tags.all().iter().chain(&self.space_tags()) {
             self.buffer.remove_tag(t, &s, &e);
         }
         self.buffer.apply_tag(&self.tags.body, &s, &e);
@@ -587,7 +683,7 @@ impl Inner {
             }
             for (tag, r, wanted) in self.rooms(&st, i) {
                 if wanted && let Some(r) = clip(&r) {
-                    self.apply(tag, r);
+                    self.apply(&tag, r);
                 }
             }
         }
@@ -748,9 +844,9 @@ impl Inner {
             }
             for (room, r, wanted) in self.rooms(&st, i) {
                 if wanted {
-                    self.apply(room, r);
+                    self.apply(&room, r);
                 } else {
-                    self.unapply(room, r);
+                    self.unapply(&room, r);
                 }
             }
             decos_changed |= matches!(
@@ -774,27 +870,56 @@ impl Inner {
     /// revealed bullet shows its `-`, a revealed rule its `---`, and a
     /// revealed code block its fence instead of the language label.
     fn refresh_decos(&self) {
+        use std::collections::{HashMap, HashSet};
         let st = self.state.borrow();
-        let shown_at = |kind: ElementKind, line: i32, col: Option<i32>| {
-            st.model.elements.iter().enumerate().any(|(i, e)| {
-                e.kind == kind
-                    && e.range.start.line == line
-                    && col.is_none_or(|c| e.range.start.col == c)
-                    && Self::shown(&st, i)
-            })
-        };
+        // Where shown bullets, rules and code blocks start, and which line
+        // starts each callout: one pass each, so a cursor move stays well
+        // under PERF-04's 1 ms on long notes.
+        let mut shown: HashSet<(ElementKind, i32, i32)> = HashSet::new();
+        for (i, e) in st.model.elements.iter().enumerate() {
+            if Self::shown(&st, i)
+                && matches!(
+                    e.kind,
+                    ElementKind::ListItem | ElementKind::Rule | ElementKind::CodeBlock
+                )
+            {
+                let col = if e.kind == ElementKind::ListItem {
+                    e.range.start.col
+                } else {
+                    0
+                };
+                shown.insert((e.kind, e.range.start.line, col));
+            }
+        }
         let decos: Vec<Deco> = st
             .model
             .decos
             .iter()
             .filter(|d| match d {
-                Deco::Bullet { at, .. } => !shown_at(ElementKind::ListItem, at.line, Some(at.col)),
-                Deco::Rule { line } => !shown_at(ElementKind::Rule, *line, None),
-                Deco::CodeLang { line, .. } => !shown_at(ElementKind::CodeBlock, line - 1, None),
+                Deco::Bullet { at, .. } => {
+                    !shown.contains(&(ElementKind::ListItem, at.line, at.col))
+                }
+                Deco::Rule { line } => !shown.contains(&(ElementKind::Rule, *line, 0)),
+                Deco::CodeLang { line, .. } => {
+                    !shown.contains(&(ElementKind::CodeBlock, line - 1, 0))
+                }
                 _ => true,
             })
             .cloned()
             .collect();
+        let callout_kinds: HashMap<i32, burrow_core::markdown::CalloutKind> = st
+            .model
+            .decos
+            .iter()
+            .filter_map(|d| match d {
+                Deco::Block {
+                    kind: BlockKind::Callout(k),
+                    first,
+                    ..
+                } => Some((*first, *k)),
+                _ => None,
+            })
+            .collect();
         // A hidden callout's icon goes where its title text starts.
         let icons = st
             .model
@@ -803,16 +928,8 @@ impl Inner {
             .enumerate()
             .filter(|(i, e)| e.kind == ElementKind::Callout && !Self::shown(&st, *i))
             .filter_map(|(_, e)| {
-                let line = e.range.start.line;
-                let kind = st.model.decos.iter().find_map(|d| match d {
-                    Deco::Block {
-                        kind: BlockKind::Callout(k),
-                        first,
-                        ..
-                    } if *first == line => Some(*k),
-                    _ => None,
-                })?;
-                Some((e.markers.first()?.end, kind))
+                let kind = callout_kinds.get(&e.range.start.line)?;
+                Some((e.markers.first()?.end, *kind))
             })
             .collect();
         drop(st);
```

`crates/burrow/src/dev/bench.rs` (PERF-03 from the start-up open, plus the
re-load figure):
```diff
--- a/crates/burrow/src/dev/bench.rs
+++ b/crates/burrow/src/dev/bench.rs
@@ -78,17 +78,22 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
     let (parse_ms, _) = stats(samples);
     println!("info parse: median {parse_ms:.2} ms (PERF-01 re-parses per block above 8 ms)");
 
-    // PERF-03: open a note; the first screen is styled when load returns.
-    let samples: Vec<u128> = (0..5)
-        .map(|_| {
-            let t = Instant::now();
-            ed.load(original);
-            let us = t.elapsed().as_micros();
-            pump(300);
-            us
-        })
-        .collect();
+    // PERF-03: opening a note. The window opened this one at start-up, in
+    // a fresh editor, and the first screen was styled when load returned.
+    let samples = vec![ed.load_us()];
     ok &= verdict("PERF-03 open, first screen styled", samples, 200.0);
+    // Re-loading into an editor that already shows a long note is slower
+    // (GTK work on the realized view); milestone 3 opens each note in a
+    // fresh buffer. Reported, not judged.
+    ed.load("");
+    pump(50);
+    let t = Instant::now();
+    ed.load(original);
+    println!(
+        "info re-load into a shown editor: {:.2} ms",
+        t.elapsed().as_micros() as f64 / 1000.0
+    );
+    pump(300);
     if original.len() > 512 * 1024 {
         // §6.2 defines PERF-01, 02 and 04 on the 5,000-line note; the 1 MB
         // note is PERF-03's.
@@ -116,7 +121,8 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
     ed.load(original);
     pump(300);
 
-    // PERF-01, structural: open a fence near the top. The visible region is
+    // PERF-01, structural: open a four-backtick fence near the top. Nothing
+    // closes it, so every line after it changes. The visible region is
     // styled synchronously; the rest in idle chunks.
     let line = plain.iter().copied().find(|l| *l > 5).unwrap_or(0);
     let mut sync = Vec::new();
@@ -127,7 +133,7 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
         pump(300);
         let mut it = ed.view().iter_at(Pos::new(line, 0));
         let t = Instant::now();
-        b.insert(&mut it, "```\n");
+        b.insert(&mut it, "````\n");
         ed.reparse_now();
         sync.push(t.elapsed().as_micros());
         let chunks = ed.drain_restyle();
```

- [x] **Step 7: Run everything**

```bash
cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings
for f in target/fixtures/r1.md docs/spike/home-server.md target/fixtures/long-5000.md; do
  tools/xvfb/run.sh --fidelity $f | grep -E '^(PASS|FAIL|SKIP)'
done
tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md | grep -E '^(PASS|FAIL|info|==|text)'
tools/xvfb/run.sh --release --bench target/fixtures/big-1mb.md | grep -E '^(PASS|FAIL|info|==|text)'
tools/xvfb/shot.sh deep --dev-open target/fixtures/long-5000.md --scroll 2400
```
Expected:
- every check `PASS`, with figures close to those above
- `shots/deep.png` shows a table grid, images and a styled R1 copy at
  line 2,400, with every overlay in place.

- [x] **Step 8: Commit**

```bash
git add crates
git commit -m "perf(editor): diff-driven restyle, idle chunks, on-screen overlays (PERF-01, PERF-02, PERF-03, PERF-04)"
```

### Task 19: Key-binding audit and G2 audit (§14, §6.1 G2)

**Verification:** container-verified.
- `--bindings` printed 132 bindings from GTK 4.24.1 and GtkSourceView
  5.22.0; they're quoted in full in `docs/editor-notes.md`.
- These opened on a line with hidden markers, with no abort and no
  GTK warning:
  - the context menu: a right-click, and Shift+F10
  - the emoji chooser (Ctrl+.)
  - Ctrl+Space.
- Root-window screenshots show the menu and the chooser.

**Files:**
- Create: `crates/burrow/src/dev/bindings.rs`, `docs/editor-notes.md`
- Modify: `crates/burrow/src/dev/args.rs` (`Mode::Bindings`,
  `--bindings`), `crates/burrow/src/dev/mod.rs`,
  `crates/burrow/src/dev/window.rs`, `tools/xvfb/drive.sh` (`rclick`;
  `shot` captures the root window so popovers show)

**Interfaces:**
- Produces: `dev::bindings::run(&LiveEditor)`, which reads the view's
  `ShortcutController`s through `observe_controllers()`.
- Findings for later milestones, recorded in `docs/editor-notes.md`:
  - **Ctrl+/** is `select-all`: override it in milestone 7 (ED-13).
  - **Ctrl+Shift+X** is GtkSourceView's `change-number`: override it in
    milestone 7 (ED-17).
  - **Alt+Left/Right** is GtkSourceView's `move-words`, which the view
    handles before any window shortcut. Milestone 3 must claim it in the
    capture phase for back and forward (NAV-07).

- [x] **Step 1: Add the `--bindings` mode**

`crates/burrow/src/dev/bindings.rs`:
```rust
//! `burrow --bindings FILE`: list the key bindings GtkTextView and
//! GtkSourceView install on the editor view, for the §14 binding audit.
//! They live in the shortcut controllers GTK attaches to the widget.

use crate::editor::LiveEditor;
use relm4::gtk::{self, prelude::*};

pub fn run(ed: &LiveEditor) {
    let controllers = ed.view().observe_controllers();
    let mut lines = Vec::new();
    for i in 0..controllers.n_items() {
        let Some(c) = controllers
            .item(i)
            .and_downcast::<gtk::ShortcutController>()
        else {
            continue;
        };
        for j in 0..c.n_items() {
            let Some(s) = c.item(j).and_downcast::<gtk::Shortcut>() else {
                continue;
            };
            let trigger = s
                .trigger()
                .map(|t| t.to_str().to_string())
                .unwrap_or_default();
            let action = s
                .action()
                .map(|a| a.to_str().to_string())
                .unwrap_or_default();
            let args = s
                .arguments()
                .map(|v| v.print(false).to_string())
                .unwrap_or_default();
            lines.push(format!("binding {trigger}\t{action} {args}"));
        }
    }
    lines.sort();
    lines.dedup();
    for l in lines {
        println!("{l}");
    }
}
```

`crates/burrow/src/dev/args.rs`, `mod.rs` and `window.rs`:
```diff
--- a/crates/burrow/src/dev/args.rs
+++ b/crates/burrow/src/dev/args.rs
@@ -15,6 +15,9 @@ pub enum Mode {
     /// `--fidelity FILE`: run the TEST-02 checks, print PASS/FAIL, and exit
     /// non-zero on any failure.
     Fidelity,
+    /// `--bindings FILE`: print the editor view's built-in key bindings
+    /// (the §14 binding audit) and quit.
+    Bindings,
 }
 
 #[derive(Clone, Debug, PartialEq, Eq)]
@@ -33,7 +36,7 @@ pub struct DevArgs {
     pub header_spike: bool,
 }
 
-pub const USAGE: &str = "usage: burrow (--dev-open | --bench | --nav | --fidelity) FILE \
+pub const USAGE: &str = "usage: burrow (--dev-open | --bench | --nav | --fidelity | --bindings) FILE \
 [--raw] [--cursor LINE:COL] [--scroll LINE] [--dark | --light] [--header-spike]";
 
 pub fn parse(args: impl IntoIterator<Item = String>) -> Result<DevArgs, String> {
@@ -55,6 +58,7 @@ pub fn parse(args: impl IntoIterator<Item = String>) -> Result<DevArgs, String>
             "--bench" => Some(Mode::Bench),
             "--nav" => Some(Mode::Nav),
             "--fidelity" => Some(Mode::Fidelity),
+            "--bindings" => Some(Mode::Bindings),
             _ => None,
         };
         if let Some(m) = m {
@@ -112,6 +116,7 @@ mod tests {
         assert_eq!(p("--bench b.md").unwrap().mode, Mode::Bench);
         assert_eq!(p("--nav b.md").unwrap().mode, Mode::Nav);
         assert_eq!(p("--fidelity b.md").unwrap().mode, Mode::Fidelity);
+        assert_eq!(p("--bindings b.md").unwrap().mode, Mode::Bindings);
         assert!(p("--bench").is_err());
     }
 
```
```diff
--- a/crates/burrow/src/dev/mod.rs
+++ b/crates/burrow/src/dev/mod.rs
@@ -3,6 +3,7 @@
 
 pub mod args;
 pub mod bench;
+pub mod bindings;
 pub mod fidelity;
 pub mod nav;
 pub mod window;
```
```diff
--- a/crates/burrow/src/dev/window.rs
+++ b/crates/burrow/src/dev/window.rs
@@ -122,6 +122,10 @@ fn run_mode(args: &DevArgs, editor: &LiveEditor, text: &str) {
                     1
                 }
             }
+            Mode::Bindings => {
+                super::bindings::run(&ed);
+                0
+            }
             Mode::Open => 0,
         };
         std::process::exit(code);
```

Run: `cargo test -p burrow dev::args && cargo clippy --workspace --all-targets -- -D warnings`
Expected: pass; clean.

- [x] **Step 2: Add right-clicks and whole-screen shots to `drive.sh`**

```diff
--- a/tools/xvfb/drive.sh
+++ b/tools/xvfb/drive.sh
@@ -1,8 +1,10 @@
 #!/bin/sh
 # Open a note in the container, drive it with xdotool, then screenshot.
 # Usage: tools/xvfb/drive.sh NAME "ACTION; ACTION; ..." FILE-AND-OPTIONS...
-# Actions: click X,Y | down X,Y | up | type TEXT | key KEYS... | wait SECONDS
-#          | shot NAME (an extra screenshot, to shots/NAME.png, mid-run)
+# Actions: click X,Y | rclick X,Y | down X,Y | up | type TEXT | key KEYS...
+#          | wait SECONDS
+#          | shot NAME (an extra screenshot of the whole screen, popovers
+#            included, to shots/NAME.png, mid-run)
 #   e.g. tools/xvfb/drive.sh title "click 300,110; type XYZ; key Tab; type QQ" \
 #          --dev-open docs/spike/home-server.md
 # Keys arrive only because the window is given X input focus first
@@ -21,9 +23,10 @@ timeout 1.5 tail -f /dev/null || true
 echo "$ACTIONS" | tr ";" "\n" | while read -r verb rest; do
   case "$verb" in
     click) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 1 ;;
+    rclick) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 3 ;;
     down) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" mousedown 1 ;;
     up) xdotool mouseup 1 ;;
-    shot) timeout 10 import -window "$W" "/src/shots/$rest.png" ;;
+    shot) timeout 10 import -window root "/src/shots/$rest.png" ;;  # root: popovers are windows of their own
     type) xdotool type --delay 40 "$rest" ;;
     key) xdotool key --delay 40 $rest ;;
     wait) timeout "$rest" tail -f /dev/null || true ;;
```

- [x] **Step 3: Dump the bindings and probe the G2 risks**

```bash
tools/xvfb/run.sh --bindings target/fixtures/r1.md | grep '^binding' | sed 's/^binding //' > /tmp/bindings.txt
wc -l /tmp/bindings.txt
tools/xvfb/drive.sh g2 "rclick 300,366; wait 1; shot g2-menu; key Escape; click 300,366; key shift+F10; wait 1; key Escape; key ctrl+period; wait 1; shot g2-emoji; key Escape; key ctrl+space; wait 1" --dev-open target/fixtures/r1.md
grep -iE 'gtk-(warning|critical)|off the end' shots/g2.log
```
Expected:
- 132 bindings
- `drive.sh` prints `shots/g2.png`, not `CRASHED`
- the `grep` prints nothing
- `shots/g2-menu.png` shows the context menu, and `shots/g2-emoji.png`
  the emoji chooser.

Line 366 is the `==highlighted==` line in `r1.md`. Check that against a
screenshot if fonts differ.

- [x] **Step 4: Write `docs/editor-notes.md`**

Put the dumped list in the file's last section:
```markdown
# Editor notes

Findings from building the live editor (milestone 2). The spec's §6.1 lists
the GTK constraints the spike found (G1–G7). This file records what came out
of milestone 2: the §14 key-binding audit, the G2 audit, and GTK behaviours
measured under Xvfb.

## Key-binding audit (spec §14)

`burrow --bindings FILE` prints every shortcut GtkTextView and GtkSourceView
install on the editor view (run it with `tools/xvfb/run.sh --bindings
target/fixtures/r1.md`). The full list, from GTK 4.24.1 and GtkSourceView
5.22.0, is at the end of this file. Against Burrow's shortcuts:

| Burrow shortcut (§14) | Built-in binding on the view | Resolution | Milestone |
|---|---|---|---|
| Ctrl+/ (insert menu) | `select-all` (also Ctrl+KP_Divide) | Override in the capture phase, as ED-13 says; Ctrl+A still selects all | 7 |
| Ctrl+Shift+X (strikethrough) | GtkSourceView `change-number` (−1) | Override in the capture phase | 7 |
| Alt+Left / Alt+Right (back / forward, NAV-07) | GtkSourceView `move-words` (−1 / +1) | The view handles the key before a window shortcut sees it. Claim Alt+Left/Right in a capture-phase controller on the window | 3 |
| Ctrl+Enter (toggle task) | none | Handled by the editor in the capture phase (Task 14) | 2 |
| Tab / Shift+Tab (tables, list indent) | Tab inserts a tab; Ctrl+Tab and Ctrl+Shift+Tab move focus | Capture-phase handling in tables and list items (ED-14, ED-17) | 7 |
| Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K, Ctrl+M, Ctrl+F, Ctrl+N, Ctrl+O, Ctrl+Shift+B, Ctrl+Shift+F, Ctrl+Shift+H, Alt+Enter, F2, F9 | none | No clash | — |
| Ctrl+Z, Ctrl+Shift+Z | `text.undo`, `text.redo` (also Ctrl+Y) | The same meaning; keep them | — |

Built-in bindings to keep, but know about:
- **Alt+Up / Alt+Down** (`move-lines`) moves the current line, editing the
  text. It's an ordinary undoable edit, so it's harmless; keep it unless Ben
  objects.
- **Ctrl+Shift+A** (`change-number` +1, and `select-all` false) and
  **Ctrl+%** (matching bracket) are GtkSourceView extras; no clash.
- **Ctrl+Space** (`show-completion`) does nothing, because no completion
  providers are registered. Burrow's own autocomplete is a `GtkPopover`
  (ED-16).
- **Ctrl+. and Ctrl+;** open the emoji chooser. **Shift+F10** and **Menu**
  open the context menu.
- **F7** toggles caret browsing (only matters if the view is made
  read-only).

## G2 audit

`gtk_text_view_get_iter_at_location` aborts on lines with invisible text.
Status of each feature on the spec's list:

| Feature | Status | How it was checked |
|---|---|---|
| GtkSourceView `snapshot_layer` | Not chained up to (`LiveView`) | Code review; the spike's crash |
| Context menu (right-click, Shift+F10) | **Safe:** opens on a line with hidden markers, no abort | `drive.sh` with `rclick` on the `==highlighted==` line, root screenshot (milestone 2) |
| Emoji chooser (Ctrl+.) | **Safe:** opens beside the cursor | `drive.sh`, same line |
| Completion (Ctrl+Space) | Inert (no providers) | Binding list; Burrow uses its own popovers |
| Clicks in text, drag selection | Safe (the spike), and with ED-04's deferral | Spike, `drive.sh` |
| Hover providers, gutters, space drawing | Not used | Never enabled |
| `GtkSourceSearchContext` | **To audit** before ED-21 | Milestone 6 |
| libspelling menu and word-at-pointer | **To audit** before ED-22 | Milestone 7 |
| Drop positions (drag and drop) | **To audit**; use Burrow's own hit-testing (ED-18) | Milestone 7 |

## GTK behaviours found in milestone 2

- **Keyboard input works under Xvfb** once the window has X input focus
  (`xdotool windowfocus --sync`), even with no window manager. The spike
  thought keys never arrive. `tools/xvfb/drive.sh` relies on this.
- **Overlay children don't follow a top-margin change.**
  `gtk_text_view_set_top_margin` leaves the overlay children's scroll offset
  stale, so they sit off by the change until the next scroll. Workaround:
  emit `value-changed` on the vertical adjustment on `notify::top-margin`
  (`LiveEditor::new`).
- **Line heights are validated lazily.** Overlays positioned early drift as
  lines above are measured. The adjustment's `changed` signal (its upper
  bound moves) is the cue to re-position.
- **`scroll_to_iter` lands short on long notes** before the heights are
  known; use `scroll_to_mark`.
- **Collapsed tables are jumped over.** With every table line hidden or
  collapsed (G7), Down from the line above lands *after* the table. The
  editor watches `move-cursor` and redirects into the first row (down) or
  the last row (up) (ED-12).
- **Replacing styled text is very slow.** `set_text` over a fully styled
  1 MB buffer took 17 s. `remove_all_tags` first brings it to about
  0.3 s. Loading into an editor that already shows a long note is still
  about 2 s for 1 MB, against 69 ms for a fresh editor, so milestone 3
  should open each note in a fresh buffer.
- **Overlays scale badly.** GTK allocates every overlay child on every
  layout. A 1 MB note's thousands of checkboxes, images and grids cost
  0.3 to 0.8 s per re-parse, so overlays are bound only near the screen
  (`overlays.rs`).
- **Pango treats a foreground alpha of 0 as unset.** The `ghost` tag (for a
  bullet's `-`) uses alpha 1/65535.
- **Adwaita's `dialog-information-symbolic` is a light bulb.** Notes use
  `help-about-symbolic`, and tips use `emoji-objects-symbolic`.
- **GtkSourceView's default style scheme paints a fixed light
  background.** The buffer has no style scheme, so the view follows
  libadwaita's light and dark.

## Full binding list

```
<Alt>Down	signal(move-lines) (true,)
<Alt>KP_Down	signal(move-lines) (true,)
<Alt>KP_Left	signal(move-words) (-1,)
<Alt>KP_Right	signal(move-words) (1,)
<Alt>KP_Up	signal(move-lines) (false,)
<Alt>Left	signal(move-words) (-1,)
<Alt>Right	signal(move-words) (1,)
<Alt>Up	signal(move-lines) (false,)
<Control>BackSpace	signal(delete-from-cursor) (1, -1)
<Control>Delete	signal(delete-from-cursor) (1, 1)
<Control>Down	signal(move-cursor) (5, 1, false)
<Control>End	signal(move-cursor) (8, 1, false)
<Control>Home	signal(move-cursor) (8, -1, false)
<Control>Insert	signal(copy-clipboard) 
<Control>KP_Delete	signal(delete-from-cursor) (1, 1)
<Control>KP_Divide	signal(select-all) (true,)
<Control>KP_Down	signal(move-cursor) (5, 1, false)
<Control>KP_End	signal(move-cursor) (8, 1, false)
<Control>KP_Home	signal(move-cursor) (8, -1, false)
<Control>KP_Insert	signal(copy-clipboard) 
<Control>KP_Left	signal(move-cursor) (2, -1, false)
<Control>KP_Next	signal(move-cursor) (9, 1, false)
<Control>KP_Page_Up	signal(move-cursor) (9, -1, false)
<Control>KP_Right	signal(move-cursor) (2, 1, false)
<Control>KP_Space	signal(show-completion) 
<Control>KP_Tab	signal(move-focus) (0,)
<Control>KP_Up	signal(move-cursor) (5, -1, false)
<Control>Left	signal(move-cursor) (2, -1, false)
<Control>Page_Down	signal(move-cursor) (9, 1, false)
<Control>Page_Up	signal(move-cursor) (9, -1, false)
<Control>Right	signal(move-cursor) (2, 1, false)
<Control>Tab	signal(move-focus) (0,)
<Control>Up	signal(move-cursor) (5, -1, false)
<Control>a	signal(select-all) (true,)
<Control>backslash	signal(select-all) (false,)
<Control>c	signal(copy-clipboard) 
<Control>percent	signal(move-to-matching-bracket) (false,)
<Control>period	action(misc.insert-emoji) 
<Control>semicolon	action(misc.insert-emoji) 
<Control>slash	signal(select-all) (true,)
<Control>space	signal(show-completion) 
<Control>v	signal(paste-clipboard) 
<Control>x	signal(cut-clipboard) 
<Control>y	action(text.redo) 
<Control>z	action(text.undo) 
<Shift><Alt>Down	signal(move-viewport) (0, 1)
<Shift><Alt>End	signal(move-viewport) (2, 1)
<Shift><Alt>Home	signal(move-viewport) (2, -1)
<Shift><Alt>KP_Down	signal(move-viewport) (0, 1)
<Shift><Alt>KP_End	signal(move-viewport) (2, 1)
<Shift><Alt>KP_Home	signal(move-viewport) (2, -1)
<Shift><Alt>KP_Next	signal(move-viewport) (1, 1)
<Shift><Alt>KP_Page_Up	signal(move-viewport) (1, -1)
<Shift><Alt>KP_Up	signal(move-viewport) (0, -1)
<Shift><Alt>Page_Down	signal(move-viewport) (1, 1)
<Shift><Alt>Page_Up	signal(move-viewport) (1, -1)
<Shift><Alt>Up	signal(move-viewport) (0, -1)
<Shift><Control>BackSpace	signal(delete-from-cursor) (5, -1)
<Shift><Control>Delete	signal(delete-from-cursor) (5, 1)
<Shift><Control>Down	signal(move-cursor) (5, 1, true)
<Shift><Control>End	signal(move-cursor) (8, 1, true)
<Shift><Control>Home	signal(move-cursor) (8, -1, true)
<Shift><Control>KP_Delete	signal(delete-from-cursor) (5, 1)
<Shift><Control>KP_Down	signal(move-cursor) (5, 1, true)
<Shift><Control>KP_End	signal(move-cursor) (8, 1, true)
<Shift><Control>KP_Home	signal(move-cursor) (8, -1, true)
<Shift><Control>KP_Left	signal(move-cursor) (2, -1, true)
<Shift><Control>KP_Next	signal(move-cursor) (9, 1, true)
<Shift><Control>KP_Page_Up	signal(move-cursor) (9, -1, true)
<Shift><Control>KP_Right	signal(move-cursor) (2, 1, true)
<Shift><Control>KP_Tab	signal(move-focus) (1,)
<Shift><Control>KP_Up	signal(move-cursor) (5, -1, true)
<Shift><Control>Left	signal(move-cursor) (2, -1, true)
<Shift><Control>Page_Down	signal(move-cursor) (9, 1, true)
<Shift><Control>Page_Up	signal(move-cursor) (9, -1, true)
<Shift><Control>Right	signal(move-cursor) (2, 1, true)
<Shift><Control>Tab	signal(move-focus) (1,)
<Shift><Control>Up	signal(move-cursor) (5, -1, true)
<Shift><Control>a	signal(change-number) (1,)
<Shift><Control>a	signal(select-all) (false,)
<Shift><Control>x	signal(change-number) (-1,)
<Shift><Control>z	action(text.redo) 
<Shift>BackSpace	signal(backspace) 
<Shift>Delete	signal(cut-clipboard) 
<Shift>Down	signal(move-cursor) (3, 1, true)
<Shift>End	signal(move-cursor) (4, 1, true)
<Shift>Home	signal(move-cursor) (4, -1, true)
<Shift>Insert	signal(paste-clipboard) 
<Shift>KP_Delete	signal(cut-clipboard) 
<Shift>KP_Down	signal(move-cursor) (3, 1, true)
<Shift>KP_End	signal(move-cursor) (4, 1, true)
<Shift>KP_Home	signal(move-cursor) (4, -1, true)
<Shift>KP_Insert	signal(paste-clipboard) 
<Shift>KP_Left	signal(move-cursor) (1, -1, true)
<Shift>KP_Next	signal(move-cursor) (7, 1, true)
<Shift>KP_Page_Up	signal(move-cursor) (7, -1, true)
<Shift>KP_Right	signal(move-cursor) (1, 1, true)
<Shift>KP_Up	signal(move-cursor) (3, -1, true)
<Shift>Left	signal(move-cursor) (1, -1, true)
<Shift>Page_Down	signal(move-cursor) (7, 1, true)
<Shift>Page_Up	signal(move-cursor) (7, -1, true)
<Shift>Right	signal(move-cursor) (1, 1, true)
<Shift>Up	signal(move-cursor) (3, -1, true)
BackSpace	signal(backspace) 
Clear	action(text.clear) 
Copy	signal(copy-clipboard) 
Cut	signal(cut-clipboard) 
Delete	signal(delete-from-cursor) (0, 1)
Down	signal(move-cursor) (3, 1, false)
End	signal(move-cursor) (4, 1, false)
F7	signal(toggle-cursor-visible) 
Home	signal(move-cursor) (4, -1, false)
Insert	signal(toggle-overwrite) 
KP_Delete	signal(delete-from-cursor) (0, 1)
KP_Down	signal(move-cursor) (3, 1, false)
KP_End	signal(move-cursor) (4, 1, false)
KP_Home	signal(move-cursor) (4, -1, false)
KP_Insert	signal(toggle-overwrite) 
KP_Left	signal(move-cursor) (1, -1, false)
KP_Next	signal(move-cursor) (7, 1, false)
KP_Page_Up	signal(move-cursor) (7, -1, false)
KP_Right	signal(move-cursor) (1, 1, false)
KP_Up	signal(move-cursor) (3, -1, false)
Left	signal(move-cursor) (1, -1, false)
Menu|0x100811b6|<Shift>F10	action(menu.popup) 
Page_Down	signal(move-cursor) (7, 1, false)
Page_Up	signal(move-cursor) (7, -1, false)
Paste	signal(paste-clipboard) 
Redo	action(text.redo) 
Right	signal(move-cursor) (1, 1, false)
Undo	action(text.undo) 
Up	signal(move-cursor) (3, -1, false)
```
```

- [x] **Step 5: Commit**

```bash
git add crates/burrow docs/editor-notes.md tools/xvfb/drive.sh
git commit -m "docs(editor): key-binding and G2 audits, GTK findings (§14, G2)"
```

### Task 20: Accessibility and IME probes (ED-23, §18, TEST-05)

Spec §18 lists two risks that need a real session: what a screen reader
gets from invisible text, and IME input across hidden markers. The first
can be probed headlessly over AT-SPI. Both still go on Ben's checklist.

**Verification:** container-verified for AT-SPI. Ben verifies Orca and IME
by hand (Task 21's checklist). The probe on `r1.md` printed:
```
a11y text box …: 2 characters
a11y   starts: 'r1'
a11y text box …: 619 characters
a11y   starts: '# Heading 1\n\nHeading 2\n\nHeading 3\n\nSome bold, italic, struck, highlighted and inline code.\n\nNetwork notes · the network notes · Router manual · Podman docs\n\n'
a11y   contains '**': False
a11y   contains '[[': False
a11y   contains ']]': False
a11y   contains '- [': False
a11y   contains '> [!': False
a11y   contains '```': False
a11y   contains '---\nstatus': False
```
**GTK 4.24 leaves invisible text out of a text view's accessible text.** The
buffer has 1,054 characters, but AT-SPI sees 619. The rendered text is what
a screen reader gets (ED-23), and revealed markers (here the `# ` of the
heading under the cursor) are included. Record this in spec §20 (Step 3).

**Files:**
- Create: `tools/xvfb/a11y-probe.sh`, `tools/xvfb/a11y-walk.py`
- Modify: `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§20),
  `docs/editor-notes.md`

**Interfaces:**
- Produces: `tools/xvfb/a11y-probe.sh FILE`. It runs Burrow with its
  accessibility bridge on (no `NO_AT_BRIDGE`), walks the AT-SPI tree with
  `gdbus`, and prints each text box's text and which Markdown markers it
  contains. The container has no python-gobject and no network, so the
  walker talks D-Bus through the `gdbus` command-line tool.

- [x] **Step 1: Write the walker and the probe**

`tools/xvfb/a11y-walk.py`:
```python
#!/usr/bin/env python3
"""Walk Burrow's AT-SPI tree with gdbus (no python-gobject needed) and print
what a screen reader gets from the editor: its text, and whether the hidden
Markdown markers are in it (spec ED-23, §18). Runs inside the container's
D-Bus session, next to a running Burrow."""
import re
import subprocess
import sys
import time


def gdbus(*args):
    r = subprocess.run(["gdbus", "call", *args], capture_output=True, text=True)
    if r.returncode != 0:
        raise subprocess.CalledProcessError(r.returncode, args, r.stdout, r.stderr)
    return r.stdout


def main():
    addr = re.search(r"'([^']+)'", gdbus("--session", "--dest", "org.a11y.Bus",
                                         "--object-path", "/org/a11y/bus",
                                         "--method", "org.a11y.Bus.GetAddress")).group(1)

    def call(dest, path, method, *args):
        return gdbus("--address", addr, "--dest", dest, "--object-path", path,
                     "--method", method, *args)

    def children(dest, path):
        out = call(dest, path, "org.a11y.atspi.Accessible.GetChildren")
        return re.findall(r"\('([^']+)', (?:objectpath )?'([^']+)'\)", out)

    def role(dest, path):
        return re.search(r"'([^']*)'", call(dest, path, "org.a11y.atspi.Accessible.GetRoleName")).group(1)

    for _ in range(40):
        apps = children("org.a11y.atspi.Registry", "/org/a11y/atspi/accessible/root")
        if apps:
            break
        time.sleep(0.5)
    found = []
    stack = list(apps)
    while stack and len(found) < 50:
        dest, path = stack.pop()
        try:
            r = role(dest, path)
        except subprocess.CalledProcessError:
            continue
        if "-v" in sys.argv:
            print(f"a11y role {r} {dest} {path}")
        if r in ("text", "text box", "entry", "paragraph", "document text"):
            found.append((r, dest, path))
        stack.extend(children(dest, path))
    for r, dest, path in found:
        try:
            out = call(dest, path, "org.a11y.atspi.Text.GetText", "int32 0", "int32 -1")
        except subprocess.CalledProcessError as e:
            print(f"a11y {r} {path}: no Text interface ({e.stderr.strip()[:120]})")
            continue
        text = out.strip()[2:-3].encode().decode("unicode_escape")
        print(f"a11y {r} {path}: {len(text)} characters")
        print(f"a11y   starts: {text[:160]!r}")
        for marker in ("**", "[[", "]]", "- [", "> [!", "```", "---\nstatus"):
            print(f"a11y   contains {marker!r}: {marker in text}")


if __name__ == "__main__":
    sys.exit(main())
```

`tools/xvfb/a11y-probe.sh`:
```sh
#!/bin/sh
# What does a screen reader get from the editor? (ED-23, spec §18)
# Runs Burrow with its accessibility bridge on, then walks the AT-SPI tree
# over D-Bus and prints the editor's accessible text.
# Usage: tools/xvfb/a11y-probe.sh FILE
. "$(dirname "$0")/common.sh"
up
build
podman exec "$C" sh -c 'pkill -x burrow || true'
podman exec "$C" sh -c "cd /src && DISPLAY=:99 GDK_BACKEND=x11 GSK_RENDERER=cairo timeout 120 dbus-run-session -- sh -c '
  ./target-container/debug/burrow --dev-open $1 >/dev/null 2>&1 &
  sleep 3
  python3 tools/xvfb/a11y-walk.py
  kill %1' 2>&1" | grep '^a11y'
```

Then run `chmod +x tools/xvfb/a11y-probe.sh tools/xvfb/a11y-walk.py`.

- [x] **Step 2: Run it**

```bash
tools/xvfb/a11y-probe.sh target/fixtures/r1.md
```
Expected: the output above. If any `contains` line says `True` with the
cursor elsewhere, stop and raise it with Ben before going further (§18).

- [x] **Step 3: Record the result**

Add to the "Decided in milestone 2" group in spec §20:
```markdown
- **Screen readers get the rendered text.** GTK 4.24 leaves invisible text
  out of a text view's accessible text, so hidden Markdown markers aren't
  read (probed over AT-SPI under Xvfb; Orca itself is on Ben's checklist).
```
Add the same finding to the "GTK behaviours" list in `docs/editor-notes.md`.

- [x] **Step 4: Commit**

```bash
git add tools/xvfb docs
git commit -m "test(editor): AT-SPI probe: hidden markers aren't exposed (ED-23)"
```

### Task 21: Close out milestone 2

**Verification:** container-verified. After this task:
- `cargo test --workspace` runs 151 tests
- clippy and `cargo fmt --check` are clean
- `--fidelity` passes 18 checks on `r1.md`, `home-server.md` and
  `long-5000.md`
- the release bench passes every target, and adds an
  `info keystroke split: parse median 2.86 ms, restyle median 0.67 ms`
  line.

**Files:**
- Modify: `crates/burrow/src/editor/mod.rs` (drop `#![allow(dead_code)]` and
  the unused `active_count`), `crates/burrow/src/dev/fidelity.rs` (the
  local-image check), `crates/burrow/src/dev/bench.rs` (reports
  `Timing`), and this plan (As built)

- [x] **Step 1: Remove the dead-code allowance, and use what it hid**

```diff
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -3,11 +3,6 @@
 //! The buffer always holds exactly the file's text (ED-01). Styling is tags;
 //! syntax hides with an invisible tag unless its element is active (ED-03).
 
-// `burrow` is a binary, so editor API that only later tasks and milestones
-// call (developer modes, the window in milestone 3) counts as dead code.
-// Task 21 removes this once everything is wired.
-#![allow(dead_code)]
-
 pub mod images;
 mod overlays;
 pub mod palette;
@@ -482,16 +477,6 @@ impl LiveEditor {
         self.inner.state.borrow().active.clone()
     }
 
-    pub fn active_count(&self) -> usize {
-        self.inner
-            .state
-            .borrow()
-            .active
-            .iter()
-            .filter(|a| **a)
-            .count()
-    }
-
     /// Read the current model.
     pub fn with_model<R>(&self, f: impl FnOnce(&Model) -> R) -> R {
         f(&self.inner.state.borrow().model)
```
```diff
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -174,6 +174,15 @@ fn images(ed: &LiveEditor, r: &mut Report) {
         remote_ok,
         || format!("{states:?}"),
     );
+    let local_ok = sources.iter().zip(&states).all(|(s, (_, picture))| {
+        let exists = crate::editor::images::resolve(ed.base_dir(), s).is_some_and(|p| p.exists());
+        *picture == exists
+    });
+    r.check(
+        "local images that exist show as pictures, others as placeholders",
+        local_ok,
+        || format!("{states:?}"),
+    );
 }
 
 /// ED-19: clicking a checkbox changes exactly one character, and one undo
```
```diff
--- a/crates/burrow/src/dev/bench.rs
+++ b/crates/burrow/src/dev/bench.rs
@@ -105,6 +105,7 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
     // HIGH_IDLE restyle (run here synchronously: the same work).
     let plain = plain_lines(ed);
     let b = ed.buffer().clone();
+    let (mut parse_us, mut style_us) = (Vec::new(), Vec::new());
     let samples: Vec<u128> = (0..30)
         .map(|i| {
             let line = plain[(i * 7919) % plain.len()];
@@ -113,11 +114,18 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
             b.begin_user_action();
             b.insert(&mut it, "a");
             b.end_user_action();
-            ed.reparse_now();
+            let timing = ed.reparse_now();
+            parse_us.push(timing.parse_us);
+            style_us.push(timing.style_us);
             t.elapsed().as_micros()
         })
         .collect();
     ok &= verdict("PERF-01 keystroke", samples, 16.0);
+    println!(
+        "info keystroke split: parse median {:.2} ms, restyle median {:.2} ms",
+        stats(parse_us).0,
+        stats(style_us).0
+    );
     ed.load(original);
     pump(300);
 
```

- [x] **Step 2: The definition of done**

```bash
cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check
for f in target/fixtures/r1.md docs/spike/home-server.md target/fixtures/long-5000.md; do
  tools/xvfb/run.sh --fidelity $f | grep -E '^(PASS|FAIL|SKIP)'
done
tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md | grep -E '^(PASS|FAIL|info)'
tools/xvfb/run.sh --release --bench target/fixtures/big-1mb.md | grep -E '^(PASS|FAIL|info)'
tools/xvfb/a11y-probe.sh target/fixtures/r1.md
tools/xvfb/down.sh
```
Expected: all pass, as listed under **Verification**.

- [x] **Step 3: Write "As built"**

Add an "As built" section at the end of this plan:
- the test and check counts
- the final bench figures
- every deviation from this plan's code, and the reason for each.

Tick the checkboxes.

- [x] **Step 4: Hand Ben the checklist**

Give Ben these commands. They're for his own session, where running the app
is his call: fish shell, run from the repository.
```fish
cargo run -q -p burrow-core --example fixtures -- target/fixtures
cargo run --release -p burrow -- --dev-open target/fixtures/r1.md
cargo run --release -p burrow -- --dev-open target/fixtures/long-5000.md
cargo run --release -p burrow -- --dev-open target/fixtures/r1.md --header-spike
```
**Checklist** (spec TEST-05 and the roadmap's exit list):
1. **Typing feel** on `long-5000.md`: type and delete at the top, middle and
   end. Then type ```` ``` ```` on a line near the top and watch the rest
   restyle. No flicker of unstyled text; no lag.
2. **Clicks don't select** (ED-04): click into `**bold**`, a link and a tag.
   The text mustn't shift between press and release, and a click must never
   become a selection. Drag-select across a line with hidden syntax.
   Ben's drag-select crashed the app (G11); fixed in Checklist fixes,
   Task 1.
3. **Light and dark:** switch the system style and the accent colour while
   the note is open. Links, tag pills, checkboxes, the cursor and the
   selection follow the accent; callouts and code follow the style
   (THEME-01).
4. **R1 side by side:** open `design/mockups/R1-Reference-light.png` next to
   `r1.md`, then R2 in dark. Move the cursor into each element and compare
   both columns. Known differences:
   - the paragraph gap is approximate
   - the text column is 760 px of text (Ben confirmed, 2026-11-08).
5. **Line height against R1:** body lines currently look looser than R1
   (about 29 px against 24 px). Should it be tuned (ED-08)?
   **Answer (2026-11-10):** tightened to match R1; see Checklist fixes,
   Task 3.
6. **Note header:** with `--header-spike`, scroll a long note quickly. The
   title and the "Due" row must move exactly with the text. Click the title,
   type, and press Tab into the body. Open the "Due" popover. (Corrected
   2026-11-10: Tab from the title goes to the properties first, by design,
   and then to the body (ED-24). The probe now needs `--probe` too.)
7. **Back from the body to the header:** press Ctrl+Shift+Tab, then
   Shift+Tab, from the body. Neither was probed automatically. Shift+Tab
   currently inserts a tab character, because the view accepts tabs.
   **Question:** should Shift+Tab move focus back to the header, or stay a
   text key (milestone 7 gives it list outdent, ED-17)?
   **Answer (2026-11-10):** Shift+Tab does nothing (it doesn't insert a
   tab); Ctrl+Shift+Tab goes back to the header. Both are fine.
8. **Orca:** turn on Orca and arrow through `r1.md`. It should read the
   rendered text, without `**`, `[[` or `- [ ]`. It should read a revealed
   marker only while it's on screen. Check a checkbox and the table: the
   grid is a display widget, so say whether Orca reads anything useful there
   (ED-23).
9. **Orca and the drawn bullet:** does Orca read a list item's hidden `-`
   (also `1.`, `> ` and `|`)? The AT-SPI probe doesn't cover it.
10. **IME:** with ibus, type Japanese (or use the emoji picker, Ctrl+.)
    directly after a hidden `**` and directly before a hidden `]]`. The
    pre-edit text must appear in place, and committing must insert exactly
    what was chosen, with markers intact. (The AT-SPI result doesn't cover
    IME, §20.)
11. **Copy with front matter:** in `r1.md`, press Ctrl+A then Ctrl+C, and
    paste into another app (a text editor). The paste must include the front
    matter and every Markdown marker, byte for byte (Ruling 17).
12. **Checkbox clicks and focus:** clicking a checkbox currently doesn't
    focus the editor. Should it?
13. **Narrow window:** shrink the window to 360 px wide. The margins drop to
    18 px, and the header, checkboxes, images and tables stay in the column
    (ED-09).
14. **Large note:** `big-1mb.md` opens quickly and scrolls smoothly. Its
    overlays (checkboxes, images, tables) appear about 0.6 s after it opens,
    because GTK must measure the whole note first (ruling 15). **Question:**
    is that delay acceptable? Typing in it takes about 64 ms per keystroke
    (it re-parses 1 MB); §6.2 only sets PERF-01 on the 5,000-line note, Ben
    accepted this for v1 (2026-11-08), and per-block re-parsing is logged
    for v1.x.
15. **Header-area artefact:** switch Show Markdown Syntax (Ctrl+M) on and
    off a few times on `r1.md`. Under Xvfb (cairo renderer) a faint, dim
    glyph was sometimes left in the header area afterwards. Is it visible on
    your desktop?
    **Answer (2026-11-10):** the artefact was the stale title selection
    (G13); fixed.

Log anything Ben reports as a task in "As built", or fix it before the
milestone is merged.

- [x] **Step 5: Commit**

```bash
git add crates/burrow docs/superpowers/plans/2026-11-08-burrow-m2-editor.md
git commit -m "chore(editor): close out milestone 2: dead code, final checks, as built"
```

---

## Requirement coverage

| Requirement | Task(s) | How it's checked |
|---|---|---|
| ED-01 the view, exact buffer, no language, overlays, `snapshot_layer` | 10, 11, 14 | Fidelity "open keeps the text byte-identical"; code review (no language, no chain-up) |
| ED-02 positions, clamping, dropped bad positions | 10 (`iter_at`), core M1 | View code; property tests (M1) |
| ED-03 reveal rules, ancestors, several at once | 2, 3, 6, 11 | `tests/reveal.rs`; `--nav`; screenshots |
| ED-04 reveal on release | 13 | Fidelity "reveal waits for the button release"; `drive.sh` press and release |
| ED-05 front matter: never revealed, cursor and deletion guard, cursor at first body position | 6, 11, 13 | Fidelity: three checks |
| ED-06 Show Markdown Syntax | 11, 14, 16 | `--raw` and Ctrl+M screenshots. Remembered setting and menu: milestone 3 (§12 storage, WIN-03) |
| ED-07 element rendering | 4, 5, 10, 11, 14, 15, 16 | Screenshots against R1/R2; Ben's checklist item 4 |
| ED-08 spacing, padding, radii | 10, 11 | Screenshots; checklist item 4 |
| ED-09 text column | 10 | `column_margin` unit tests; checklist item 8 (760 px of text, Ben confirmed) |
| ED-10 clicking rendered elements | — | Milestone 4 (roadmap). Table and image clicks place the cursor (Tasks 15, 16) |
| ED-11 images (local, hints, placeholders, remote, off-thread) | 3, 15, 18 | `images.rs` tests; fidelity image checks; screenshots. Vault-root and `![[ ]]` resolution: milestone 4 |
| ED-12 tables | 4, 16 | Fidelity table checks; `--nav`; screenshots |
| ED-19 checkboxes | 14 | Fidelity: one character, one undo |
| ED-23 accessibility | 14 (Ctrl+Enter), 16 (arrowing into tables), 20 | AT-SPI probe; Orca and IME on Ben's checklist. Alt+Enter: milestone 4 |
| ED-24 note header | 1 | Spike probe (Tab order, typing, popover, zero scroll drift); checklist item 5 |
| §6.1 G1 `cursor_locations` | 10 | `pos_rect`; pills and checkboxes line up |
| §6.1 G2 no aborting API | 10, 19 | No chain-up; audit table in `docs/editor-notes.md` |
| §6.1 G3 clamping | 10 | `LiveView::iter_at`; sweep with column 1000 in fidelity |
| §6.1 G4 pooled overlays and tags | 14, 15, 16, 18 | Pools; space tags keyed by height |
| §6.1 G5 routed clicks | 14 | `click_nth_task` goes through the hit-test |
| §6.1 G6 cursor skips invisible text | 2, 16 | Caret tests; `--nav` walks; table redirect |
| §6.1 G7 collapsing lines | 5, 15, 16 | Setext test; image and table `collapse` |
| PERF-01 typing and structural edits | 7, 17, 18 | Bench; fidelity incremental-versus-full checks |
| PERF-02 overlays | 14, 18 | Bench |
| PERF-03 opening 1 MB | 8, 17, 18 | Bench on `big-1mb.md` |
| PERF-04 cursor moves | 17, 18 | Bench |
| PERF-05 indexing and search | — | Milestones 4 and 6 (roadmap) |
| THEME-01 palette, accent, live updates | 9, 11 | Palette tests; dark screenshots; checklist item 3 |
| THEME-02 values from the generator | 9 | Palette tests compare against `components.py` |
| THEME-03 fonts | 11 | `monospace_family()` from libadwaita; CSS 12 pt |
| §14 binding audit | 19 | `--bindings` dump; `docs/editor-notes.md` |
| TEST-02 fidelity | 12–18, 21 | `--fidelity` (18 checks) |
| TEST-03 benchmarks | 8, 17, 18 | `--bench` |
| TEST-04 GUI checks in a container | 1 | `tools/xvfb/` |
| TEST-05 Ben's checklist (with Orca and IME) | 21 | Checklist |

## Milestone 1's carried findings

| Finding | Resolution |
|---|---|
| `Range::touches`/`overlaps` at line edges and triple-click (G6) | Task 2 |
| `Element` has no parent link (ED-03) | Task 3 |
| Derive `Eq` and `Hash` for diffing (PERF-01) | Task 3 |
| Setext headings unstyled | Task 5 |
| Nested quote, quote-in-list and heading-in-quote markers | Task 4 |
| Tables inside callouts get a spurious `>` column | Task 4 |
| Remote images need an `ImageSource` variant (ED-11) | Task 3 |
| Fence close ignores fence length | Task 5 (comrak's own `closed`) |
| `pos_of` overlong column spill | **Deferred to milestone 4.** Positions past a line's end are clamped by `Src::pos_of` and filtered by `Src::valid`, and the editor clamps again (G3). No milestone 2 test or screenshot showed a wrong position. Milestone 4's link rewriting writes text back at model positions, so add a property test there. |
| Lone `===` title | **Deferred to milestone 3.** Title derivation (NOTE-03) isn't used until the title field is wired in milestone 3. |
| Grapheme-splitting truncation | **Deferred to milestone 3**, for the same reason. Truncate at a grapheme boundary there (`unicode-segmentation`). |

---

## As built

Milestone 2 was built on branch `m2-editor` (base `79185e5`) by subagent-driven
development with a review after every task. The plan's code was prototyped
first, so most tasks transcribed cleanly. The deviations below came out of
review rounds. Each is a controller ruling in the milestone's ledger
(`.superpowers/sdd/2026-11-08-burrow-m2-editor/progress.md`).

### Counts

- `cargo test --workspace`: 166 tests pass (the plan said 151; the fix rounds
  and the final-review fixes added tests). `cargo clippy --workspace
  --all-targets -- -D warnings` and `cargo fmt --check` are clean.
- `--fidelity` runs 41 checks (the plan said 18; fix rounds and the
  final-review fixes added more). All 41 pass on `r1.md`, `home-server.md`
  and `long-5000.md`, under Xvfb in the container.
- `tools/xvfb/a11y-probe.sh target/fixtures/r1.md`: no hidden marker (`**`,
  `[[`, `]]`, `- [`, `> [!`, fences, front matter) appears in the
  accessible text (ED-23).

### Final performance (release build, container, Xvfb)

| Check | Target | `long-5000.md` | `big-1mb.md` |
|---|---|---|---|
| PERF-03 open, first screen styled | 200 ms | 18.15 ms median | 114.58 ms median |
| PERF-01 keystroke | 16 ms | 5.92 ms median, 7.26 p95 | 63.73 ms median, 65.15 p95 (info only) |
| PERF-01 structural edit, visible region | 16 ms | 2.10 ms | n/a |
| PERF-01 structural edit, idle chunk | 8 ms | 5.94 ms | n/a |
| PERF-01 structural edit, whole note | 250 ms | 19.97 ms | n/a |
| PERF-02 position overlays after scroll | 4 ms | 0.36 ms | n/a |
| PERF-02 re-place all | 4 ms | 0.05 ms | n/a |
| PERF-04 cursor move | 1 ms | 0.04 ms | n/a |
| PERF-04 `active_elements` alone | 1 ms | 0.00 ms | n/a |

Also: open at start-up with a fresh editor 7.82 ms (5k) and 71.13 ms (1 MB);
re-parse median 2.41 ms (5k) and 41.97 ms (1 MB); keystroke split on the 5k
note: parse median 3.25 ms, restyle median 0.51 ms; first overlay placed
after a load 57.96 ms (5k) and 617.46 ms (1 MB). Every judged target passes,
and the "no restyle left pending" and "0 mismatches" checks pass.

### Deviations from the plan, and why

- **Caret neighbours are grapheme clusters** (ruling 4). `Caret::new` steps to
  the neighbouring extended grapheme cluster (`unicode-segmentation`), not a
  `char`. Same signature. GTK's cursor positions are grapheme-like, and NFD
  text is plausible.
- **Block boxes are flush with the text column** (ruling 6): x = margin,
  width = width - 2 x margin, as R1 draws them. Block text is inset by
  `BLOCK_INSET` (16 px) with 12 px above and below, which gives ED-08's
  12 x 16 padding.
- **`clamp_col`** (ruling 7). `LiveView::iter_at` snaps the clamped column
  down to a UTF-8 char boundary (G3), with a GTK-free helper test.
- **Undo and redo bypass the front-matter guard** (ruling 8). The ED-05
  deletion guard is skipped while the buffer performs undo or redo (a flag
  set from GtkTextBuffer's undo and redo signals), so raw-mode edits to the
  front matter can be undone without clearing history. A fidelity check
  covers it. Also fixed: `pointer_down` clears on focus-out, and the active
  set refreshes after the guard moves the cursor.
- **Overlay `placed` rule** (ruling 9). An overlay slot is shown and
  hit-tested only once it has been positioned for the current binding, so a
  stale overlay can't toggle a far-away task. Toggling a task keeps the caret
  in place.
- **Placeholders are 240 x 60 whatever the size hint** (ruling 10). A missing,
  failed, embedded or remote image's placeholder is always 240 x 60 (ED-11);
  the hint only sizes the space reserved while a real image decodes. The
  plan's `display_size` test for a hinted placeholder was overridden.
- **Table cells are raw text** (ruling 11). Inside table lines core emits no
  inline elements, styles or decorations, so a revealed table lines up with
  the grid (ED-12). `LinkRef`s and `TagRef`s are still emitted so milestone
  4's index sees links in tables.
- **Tables inside callouts are inset** (ruling 12) by `BLOCK_INSET` on each
  side (x + 16, width - 32), matching block text.
- **A revealed table is drawn in the body colour**, per Ben's "match R1"
  (Task 16 amendment).
- **Bench fixes** (Task 17 fix round): keystroke samples are non-structural
  lines, driven through the real scheduled path (cursor, scroll,
  `HIGH_IDLE`) and judged on the visible lines being styled afterwards;
  PERF-02 times a real positioning pass, not a cached no-op; the idle-chunk
  PASS is no longer vacuous (`REQUIRE_IDLE_CHUNKS = true`); PERF-03 checks that
  the first screen is styled and has no stale chunks.
- **Task 18, measured-layout overlay placement** (ruling 14). Overlays are
  placed only after GTK has measured the lines, never synchronously after a
  load. Queued lines scrolled into view are restyled first (above-screen
  lines in descending order); the redundant post-load reparse is gone; a
  permanent mid-chunk fidelity sequence was added. New GTK behaviours found
  were added to spec section 6.1 as **G8** (heavily tagged `set_text` is
  pathologically slow: remove tags first), **G9** (unmeasured lines count as
  0 px: count the first screen from the viewport height and place overlays
  after GTK's validation idle) and **G10** (`scroll_to_iter` lands short on a
  long note: use `scroll_to_mark`). The **G4** row was reworded to say overlays
  are pooled and space tags are shared per height.
- **Overlays on a 1 MB note** (ruling 15) appear about 0.6 s after open,
  because GTK must measure the whole note first. Accepted for v1; on Ben's
  checklist.
- **Task 21:** `active_count` and the module-wide `#![allow(dead_code)]` are
  removed. The bench reports the keystroke split through a new
  `LiveEditor::last_timing()` (the plan's `reparse_now()` call no longer
  matched, because the bench now drives the real scheduled path). The
  local-image check was added to `--fidelity` as written.

### Final-review fixes (data safety)

The whole-branch review reproduced four ways to lose or corrupt text. Each
has a fidelity check that failed before its fix:
- **Toggles on a stale model** (ED-19, ED-23). A key or click between an
  edit and its `HIGH_IDLE` re-parse toggled an old position. Ctrl+Enter and
  the checkbox click now re-parse first (`reparse_if_stale`), and a toggle
  refuses a position that doesn't hold ` `, `x` or `X`. The rule for later
  handlers is in docs/editor-notes.md.
- **Front-matter guard off while a re-parse is pending** (ED-05). The guard
  now keeps the model's range when every pending edit is below it, and
  otherwise re-reads it from the buffer's leading lines with
  `burrow_core::markdown::front_matter_in_lines`.
- **Cursor left in hidden front matter** (ED-05) after an undo of a raw-mode
  YAML edit, and (found on the way) after switching Show Markdown Syntax off
  with the cursor in the YAML. Both now move it to the body.
- **Copy and cut dropped hidden text.** Ruling 17 (§20): the clipboard gets
  the raw Markdown. The editor handles the view's `copy-clipboard` and
  `cut-clipboard` itself.

The bench figures above were re-run after these fixes and are unchanged
within noise (5k keystroke median 5.76 ms, 1 MB open 115.86 ms).

### Deferred (logged in the ledger; none blocks the milestone)

| Item | Target |
|---|---|
| Image paths: absolute and `../` paths, and vault-rooted `/x` | M4 |
| Drag and drop: the drop target while live, and a drag source that carries only visible text | M7 (drop audit) |
| Space tags and table heights don't grow back on resize | v1.x (moved from M3; M3 Task 13 ruling) |
| `shown_lines` with long front matter | M5 |
| Icon cache ignores theme and size | Done in M3 (7e4a5fe) |
| Edit-pass overlays use stale heights for one frame; `restyle_shown_queue` re-sort; the bench's 10 s wait on notes without overlays | v1.x |
| Task 12/13 test weaknesses: vacuous `reveal_sweep`, a SKIP that should fail, `block_on` without a timeout (the clipboard checks now time out; Ruling 17 fix), nav check only prints, tautological open-cursor check, no real-pointer check, no save check | Done in M3 (7e4a5fe), except the real-pointer check: M7 and Ben's checklist |
| Compact nested quote (`> > a` then `>> b`) leaves the inner `>` visible | M7 |
| Thin tests for quoted fences and setext headings | M4 |
| `iter_at` allocation, O(N²) image rebind, late table heights | v1.x |
| Bullet glyph and code-label geometry | M7, after Ben's R1 check |
| Task 1 tooling items | any time |
| Note header over-measures at width 0 | Done in M3 (7e4a5fe, 712377e) |
| `StyleManager` handlers aren't disconnected; the monospace font change isn't followed | Done in M3 (7e4a5fe) |
| A re-parse ignores `pointer_down` | Done in M3 (7e4a5fe) |
| Bench: the structural edit's whole-note figure is summed sync chunks, not wall-clock; the 1 MB PERF-03 single sample stops at `load()` return; PERF-04 excludes overlay sync | v1.x (bench work) |
| Texture cache never evicts; a failed image load is permanent | M4 / M7 |
| Per-block re-parsing for 1 MB notes (keystroke about 64 ms there) | v1.x |
| Editor notes: the §14 "none" row misses several shortcuts; the binding dump can't see the hard-coded Tab, Enter and Esc | any time (docs) |
| Accessibility probe: add a cursor-on-bold probe; warn on image decode fallback | any time (tooling) |
| The PRIMARY selection (middle-click paste) still carries GTK's visible text; Ruling 17 covers copy and cut only | M7 (with the drag source) |
| Shift+Tab back to the header, checkbox-click focus, line height against R1 | Ben's checklist (items 5, 7, 12) |

### For milestone 3

- `base_dir` is fixed at `LiveEditor::new` (`editor/mod.rs`): use one editor
  per note, or add a setter.
- `load()` always resets the scroll and the cursor and clears undo. The
  reload after an external change needs a keep-position reload.
- The `StyleManager` and adjustment handlers each editor connects are never
  disconnected: store their IDs and disconnect them on drop.
- Space tags and table heights are never evicted.
- Autosave must read `LiveEditor::text()`, which includes the hidden text.
- The model is stale between an edit and its `HIGH_IDLE` re-parse. A key or
  click handler that reads it must re-parse first (`reparse_if_stale()`;
  docs/editor-notes.md, "Rule: re-parse before reading the model").

### Checklist fixes

Ben's checklist (2026-11-10) found six problems. Fixed on `m2-editor`, with
his answers recorded in spec §20 ("Decided at milestone 2's checklist") and
G11 to G13 added to §6.1.

| Task | Fix | Commits |
|---|---|---|
| 1 | Drag-select crash: no bottom margin on lines with hidden text (G11). Spacing is totalled per line by `space_around` and `own_space`; the fidelity runner sweeps every pixel of the visible lines | `5f86b17`, `f7bc7d2` |
| 2 | Tag, code and highlight pills missing or wrong; padding and gap from letter-spacing on the neighbouring character; per-line rounded highlights; line-start pills flush with the column | `b0ebfe6`, `92d402a`, `aea0c4f` |
| 3 | Line height tightened to R1 (checklist item 5); heading and code block spacing; prose fixtures | `19b4b3d`, `0b70f17` |
| 4 | The window couldn't shrink (G12, ED-09) | `c6bf169` |
| 5 | Stale title selection drawn grey (G13, ED-24); the spike probe needs `--probe` | `45b100c` |
| 7 | Code block follow-ups from Ben's re-check: even padding when a fenced block is revealed (`BlockFirst` moved to the opening fence), the cursor on the empty last line no longer overlaps a block's box (G14), and a block with no code lines is a one-line empty box (`ElementKind::EmptyCodeBlock`, its opening fence drawn with the `ghost` tag) | `7825358` |

The final review found that revealing syntax left pill room and indent
stale (PERF-01); fixed, with a fidelity check against a full restyle. The
structural G11 guard (no hidden text on a line with space below) now runs in
fidelity after the reveal sweep, raw mode and the edit checks.

Deviations and notes:
- Spaces that meet on one line sum (an H2 after an H2 is 7 px, its 2 below
  plus the next's 5 above, not the larger 5); a revealed image keeps its picture below its source when the
  line holds no hidden text.
- The GtkGizmo "snapshot without a current allocation" warnings Ben saw
  weren't reproduced under Xvfb (cairo, debug). If he sees them again, run
  under gdb with `G_DEBUG=fatal-warnings` to catch the widget.

Deferred to milestone 3 (outcome in M3's As built):
- The bench check (`style_mismatches`) doesn't check pill-room or indent
  tags. Done in M3 (7e4a5fe).
- `SPACE_WIDTH` is hard-coded at 5.0, so a different font size skews pill
  room. Done in M3 (7e4a5fe, 712377e): measured from the font.
- A fence directly after a heading sits about 2 px below it. Moved to M7.
- Real images wider than the column at a narrow width are untested. Moved
  to M4.
- The reveal path doesn't follow a hidden run forward for adjacent fenced
  blocks. Moved to M7.

### Ben's checklist

The commands are under Task 21, Step 4. Anything Ben reports is logged here
or fixed before merge.

**Checklist** (spec TEST-05 and the roadmap's exit list):
1. **Typing feel** on `long-5000.md`: type and delete at the top, middle and
   end. Then type ```` ``` ```` on a line near the top and watch the rest
   restyle. No flicker of unstyled text; no lag.
2. **Clicks don't select** (ED-04): click into `**bold**`, a link and a tag.
   The text mustn't shift between press and release, and a click must never
   become a selection. Drag-select across a line with hidden syntax.
   Ben's drag-select crashed the app (G11); fixed in Checklist fixes,
   Task 1.
3. **Light and dark:** switch the system style and the accent colour while
   the note is open. Links, tag pills, checkboxes, the cursor and the
   selection follow the accent; callouts and code follow the style
   (THEME-01).
4. **R1 side by side:** open `design/mockups/R1-Reference-light.png` next to
   `r1.md`, then R2 in dark. Move the cursor into each element and compare
   both columns. Known differences:
   - the paragraph gap is approximate
   - the text column is 760 px of text (Ben confirmed, 2026-11-08).
5. **Line height against R1:** body lines currently look looser than R1
   (about 29 px against 24 px). Should it be tuned (ED-08)?
   **Answer (2026-11-10):** tightened to match R1; see Checklist fixes,
   Task 3.
6. **Note header:** with `--header-spike`, scroll a long note quickly. The
   title and the "Due" row must move exactly with the text. Click the title,
   type, and press Tab into the body. Open the "Due" popover. (Corrected
   2026-11-10: Tab from the title goes to the properties first, by design,
   and then to the body (ED-24). The probe now needs `--probe` too.)
7. **Back from the body to the header:** press Ctrl+Shift+Tab, then
   Shift+Tab, from the body. Neither was probed automatically. Shift+Tab
   currently inserts a tab character, because the view accepts tabs.
   **Question:** should Shift+Tab move focus back to the header, or stay a
   text key (milestone 7 gives it list outdent, ED-17)?
   **Answer (2026-11-10):** Shift+Tab does nothing (it doesn't insert a
   tab); Ctrl+Shift+Tab goes back to the header. Both are fine.
8. **Orca:** turn on Orca and arrow through `r1.md`. It should read the
   rendered text, without `**`, `[[` or `- [ ]`. It should read a revealed
   marker only while it's on screen. Check a checkbox and the table: the
   grid is a display widget, so say whether Orca reads anything useful there
   (ED-23).
9. **Orca and the drawn bullet:** does Orca read a list item's hidden `-`
   (also `1.`, `> ` and `|`)? The AT-SPI probe doesn't cover it.
10. **IME:** with ibus, type Japanese (or use the emoji picker, Ctrl+.)
    directly after a hidden `**` and directly before a hidden `]]`. The
    pre-edit text must appear in place, and committing must insert exactly
    what was chosen, with markers intact. (The AT-SPI result doesn't cover
    IME, §20.)
11. **Copy with front matter:** in `r1.md`, press Ctrl+A then Ctrl+C, and
    paste into another app (a text editor). The paste must include the front
    matter and every Markdown marker, byte for byte (Ruling 17).
12. **Checkbox clicks and focus:** clicking a checkbox currently doesn't
    focus the editor. Should it?
13. **Narrow window:** shrink the window to 360 px wide. The margins drop to
    18 px, and the header, checkboxes, images and tables stay in the column
    (ED-09).
14. **Large note:** `big-1mb.md` opens quickly and scrolls smoothly. Its
    overlays (checkboxes, images, tables) appear about 0.6 s after it opens,
    because GTK must measure the whole note first (ruling 15). **Question:**
    is that delay acceptable? Typing in it takes about 64 ms per keystroke
    (it re-parses 1 MB); §6.2 only sets PERF-01 on the 5,000-line note, Ben
    accepted this for v1 (2026-11-08), and per-block re-parsing is logged
    for v1.x.
15. **Header-area artefact:** switch Show Markdown Syntax (Ctrl+M) on and
    off a few times on `r1.md`. Under Xvfb (cairo renderer) a faint, dim
    glyph was sometimes left in the header area afterwards. Is it visible on
    your desktop?
    **Answer (2026-11-10):** the artefact was the stale title selection
    (G13); fixed.
