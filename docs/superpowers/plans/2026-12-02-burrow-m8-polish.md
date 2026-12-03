# Burrow Milestone 8: Adaptive and Polish Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Burrow works as a complete narrow side window (WIN-04, boards G1–G5), has its Preferences (§12, F1, F2) and Keyboard Shortcuts (§14) dialogs, passes an accessibility pass across every screen (ED-23), and its copy is reviewed against the HIG and the mockups (§15).

**Architecture:**
- **Adaptive layout:** the window's `AdwNavigationSplitView` gets `AdwBreakpoint`s on the window:
  - below 600 sp it collapses into separate sidebar and note pages (G3, G1);
  - below 500 sp backlinks open in an `AdwBottomSheet` (G5) and the properties block collapses to a summary row (G1).
  - F9's hide-while-expanded is kept for wide windows.
  - The minimum size is 360 × 360.
- **Preferences:** an `AdwPreferencesDialog` (a Relm4 component) with an Editor page bound to the existing GSettings keys and a Vault page that edits `.burrow/settings.json` through the vault service. Open editors follow font and line-width changes live.
- **Keyboard Shortcuts:** an `AdwShortcutsDialog` declared from §14's table, with a guard test that every accelerator the app registers is listed.
- **Accessibility:**
  - An AT-SPI audit under Xvfb checks that every control has an accessible name and role and can be reached from the keyboard.
  - The editor's accessible text is checked for hidden markers (ED-23's open question).
  - Ben does the Orca pass on his desktop.
- **Copy:** a unit test over `po/burrow.pot` enforces §15's punctuation. Each msgid is then reviewed against the HIG and the mockups.

**Tech Stack:** Rust 2024, Relm4 0.11 (`libadwaita`, `gnome_49`), gtk4-rs 0.11, libadwaita-rs 0.9 (`AdwBreakpoint`, `AdwBottomSheet`, `AdwPreferencesDialog`, `AdwShortcutsDialog`), sourceview5 0.11 (`v5_22`), gettext-rs 0.8. GNOME 51 runtime (GTK 4.24, libadwaita 1.10, GtkSourceView 5.22).

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Read these first:
- WIN-04 (§10)
- PROP-01's narrow summary row
- LINK-03's bottom sheet
- the breadcrumb (WIN-02)
- ED-23
- §12 Preferences
- §13 Theming (THEME-03 fonts)
- §14 Shortcuts
- §15 Copy
- ED-09 (line widths)
- §6.1 G12 (the text view's minimum width)
- §20, especially "Decided while planning milestone 8".

**Roadmap:** `docs/superpowers/plans/2026-11-08-burrow-v1.md`, milestone 8. Boards G1–G5, F1, F2, D4 (main menu), A1/A2 for comparison.

## Global Constraints

The constraints are in `.superpowers/sdd/2026-12-02-burrow-m8-polish/global-constraints.md`, and every task is bound by them. In short:
- Milestone 7's constraints still hold:
  - versions
  - files on disk are the truth
  - buffer integrity
  - GTK safety (G1, G2, G3, G11, G12)
  - no colour literals
  - §15 copy through gettext
  - `view!` for static UI
  - re-entrancy
  - GUI runs only under Xvfb
  - helper edits are one undo step.
- **Every narrow layout is checked at 360 × 640 and 480 × 640 under Xvfb in light and dark, next to its G board.**
- **Popovers** still go through `popover_anchor` (the guard test enforces it). This includes the narrow layouts.
- **Unbuilt controls rule ends here:** M8 builds Preferences, Keyboard Shortcuts, the bottom sheet, the summary row and the narrow search. Nothing visible is left for later milestones except packaging.

## Execution order and parallelism

| Stage | Tasks | How |
|---|---|---|
| A | 1, 2, 3 | In parallel, each in its own worktree off `m8-draft`, then merged. Task 1 owns the window layout; 2 and 3 only add menu items, actions and their dialogs. |
| B | 4, then 5 | On `m8-draft`, in order. Both sweep every screen, so they run after the layout and the dialogs exist. |
| C | 6 | The close-out, on `m8-polish` after Ben approves the plan. |

Each task is drafted by building it for real, test-first, on `m8-draft`, then its section is written from the verified code. Each task is reviewed, and its fixes are folded into its section.

## Tasks

### Task 1: Adaptive layout (WIN-04, boards G1–G5)

**Requirements:**
- **WIN-04:**
  - `AdwBreakpoint` at 600 sp: the split view collapses into separate sidebar and note pages, with a back arrow in the note header (G1, G3).
  - At 500 sp: backlinks in an `AdwBottomSheet` (LINK-03, G5), and the properties block as a summary row that expands when tapped (PROP-01, G1).
  - Minimum size 360 × 360. "Narrow side windows must feel complete, not cramped."
- **Ben, 2026-12-02:** separate pages, as drawn, not a floating sidebar.
- **Ben's M3 feedback:** the sidebar collapses on its own; opening it never widens the window; at the minimum width the sidebar no longer takes two thirds of the window.
- **Search and tag filter narrow (G4).**
- **WIN-02's narrow breadcrumb:** checked. It was already built and trims as specified ("… / Clients / Acme Corporation" at 360 px).
- **§6.1 G12:** the window still shrinks back after a wide note.

**Planning rulings** (§20, "Decided while planning milestone 8"): narrow pages; crossing the breakpoint keeps the wide choice; the summary row. Task 1's own draft rulings are recorded there under "Drafting Task 1 (controller, draft)" (see **Rulings** below).

**Files:**
- Modify `crates/burrow/src/app/window/mod.rs`:
  - `MIN_WINDOW` width and height requests.
  - The breakpoints, built by `breakpoint()`:
    - `NARROW_SP` (600) is on the window, with the setter `collapsed = true`.
    - `COMPACT_SP` (500) is on an `adw::BreakpointBin` (size request 300 × 300) around the sheet.
    - A window applies only one breakpoint at a time. With both on the window, crossing 500 sp handed over between them and expanded the split view for a moment, which lost the focus.
  - `LayoutCells` (narrow and compact cells) gives a `Layout` (`Wide`, `Narrow`, `Compact`). The breakpoints set it in `apply`/`unapply`, then send `WinMsg::Layout`.
  - The bin's breakpoint unmaps its contents for a frame as it applies, so the focus drops. The focus is noted in the handler (`LayoutCells::note_focus`), and given back by `give_back_focus` (a tick callback, at most 10 frames, only onto a mapped widget, and only if the focus was dropped).
  - `reveal_note_page` makes Ctrl+F show a narrow window's note page first. `TitleMoved` and the disk-banner refocus go through `PendingFocus::Body`.
  - The split view is created before `view!` (`local_ref`) and held in the model. `want_content: Option<bool>` replaces `reset_content`, and is applied after `update_view`.
  - The `AdwBottomSheet` wraps the split view, inside the breakpoint bin, inside the toast overlay.
  - The note header's back arrow follows narrow (no longer `sidebar_shown`). The Hide Sidebar and Show Sidebar buttons hide while narrow.
  - A second `Breadcrumb` is the header's title widget while narrow.
  - New helpers: `show_note_page`, `reveal_sidebar` and `layout_changed`.
- Modify `crates/burrow/src/app/window/backlinks.rs`:
  - Init is `(Vault, adw::BottomSheet)`; new `Msg::Compact(bool)`.
  - The list box (`panel`) moves between the popover and the sheet.
  - Below 500 sp the menu button has no popover, and its `create_popup_func` opens the sheet. The sheet's `open` notify unchecks the button and sends `Opened`.
- Modify `crates/burrow/src/app/window/pane.rs`: `Pane::set_compact`.
- Modify `crates/burrow/src/properties/display.rs`: `Part`, `SUMMARY_PARTS`, `summary(&[RowModel]) -> Vec<Part>` (pure, unit-tested).
- Modify `crates/burrow/src/properties/mod.rs`:
  - The summary button (`property-summary`), declared in `view!`.
  - `set_compact`, `unfold`, `folded` and `summary_text` (gettext and plurals).
  - The `folded` CSS class. A find match unfolds the block.
- Modify `crates/burrow/src/properties/date.rs`: `short_date` (`%-e %b`) and `short_date_time`.
- Modify `crates/burrow/src/app/window/find_bar.rs`: the entry is `width_chars` 6 and `max_width_chars` 28, with no hexpand (hexpand would stretch it across the bar). Its natural width is M6's 28 characters; hidden, the bar used to hold the note page at 526 px.
- Modify `crates/burrow/src/style.css`: `button.property-summary`, `.properties-block.folded + separator`, `.backlinks-sheet`.
- Modify `crates/burrow/src/app/vault.rs`: `Vault::window_for_checks`.
- Modify `crates/burrow/src/app/app.rs` and `crates/burrow/src/dev/mod.rs`: the probe hook.
- Create `crates/burrow/src/dev/layout.rs`: the layout probe, `BURROW_LAYOUT_PROBE=1`.
- Create `tools/xvfb/vaults/Notes/`: the G-board sample vault. "Home server setup" has G1's properties and three backlinks. It also has a wide-table note, a deep folder, and `.burrow/state.json` opening a 360 × 720 window.
- Modify `po/burrow.pot`: regenerated.
- Modify the spec: §20 draft rulings.

**Interfaces other tasks rely on:**
- `WinMsg::Layout` and `pub enum Layout` (window width class).
- Tasks 2 and 3 only add menu items and actions; `main_menu` is untouched.
- The backlinks component's init is now `(Vault, adw::BottomSheet)`.
- `PropertiesBlock::set_compact(bool)` and `Pane::set_compact(bool)`.
- Task 4's AT-SPI audit should cover:
  - the summary button: label "Properties: {summary}", tooltip "Show Properties";
  - the sheet.

**Tests (written first, seen failing):**

1. Unit tests in `crates/burrow/src/properties/display.rs`. They failed to compile before `summary` existed (and, in fix round 1, before `Part::Date { key, iso }` and `short_date_has_year`). 7 pass now.

```rust
fn parts(yaml: &str) -> Vec<Part> {
    summary(&rows(&block(yaml), &none))
}

#[test]
fn the_summary_is_the_first_three_non_empty_values_in_order() {
    let p = parts(
        "status: In progress\ntags: [homelab, server]\nnotes:\ndue: 2026-11-14\nowner: Ben\n",
    );
    assert_eq!(
        p,
        [
            Part::Text("In progress".into()),
            Part::Count { tags: true, n: 2 },
            Part::Date {
                key: "Due".into(),
                iso: "2026-11-14".into()
            },
        ]
    );
}

#[test]
fn the_summary_says_lists_as_counts_and_checkboxes_by_their_key() {
    assert_eq!(
        parts("parts: [a, b, c]\naliases: [Home]\n"),
        [
            Part::Count { tags: false, n: 3 },
            Part::Count { tags: false, n: 1 }
        ]
    );
    // A checkbox counts only when it is true, as its key (PROP-01's key
    // display), and an empty list doesn't count.
    assert_eq!(
        parts("done: false\nordered parts: true\ntags: []\n"),
        [Part::Key("Ordered parts".into())]
    );
}

#[test]
fn the_summary_keeps_numbers_times_and_odd_values_as_written() {
    assert_eq!(
        parts("size: 12\nat: 2026-11-14T09:30\n"),
        [
            Part::Text("12".into()),
            Part::DateTime {
                key: "At".into(),
                iso: "2026-11-14T09:30".into()
            }
        ]
    );
    // A value that doesn't fit its type, and one Burrow can't edit,
    // show their text as written.
    let types = |k: &str| (k == "due").then_some(PropType::Date);
    assert_eq!(
        summary(&rows(&block("due: soon\n"), &types)),
        [Part::Text("soon".into())]
    );
    assert_eq!(parts("deep: {a: 1}\n"), [Part::Text("{a: 1}".into())]);
}

#[test]
fn a_multi_line_value_is_one_line_in_the_summary() {
    assert_eq!(
        // A block scalar is read-only: its raw text, as its row shows it.
        parts("notes: |\n  First line\n  second  line\n"),
        [Part::Text("| First line second line".into())]
    );
}

#[test]
fn a_summary_date_says_its_key_as_the_row_does() {
    assert_eq!(
        parts("due date: 2026-11-14\n"),
        [Part::Date {
            key: "Due date".into(),
            iso: "2026-11-14".into()
        }]
    );
}

#[test]
fn a_short_date_names_the_year_only_when_it_isnt_this_one() {
    assert!(!short_date_has_year("2026-11-14", 2026));
    assert!(short_date_has_year("2024-11-14", 2026));
    // Not a date: shown as written, no year to add.
    assert!(!short_date_has_year("soon", 2026));
}

#[test]
fn an_empty_or_unchecked_block_has_no_summary() {
    assert_eq!(parts("a:\nb: false\nc: \"\"\n"), []);
}
```

2. The layout probe, `crates/burrow/src/dev/layout.rs`:
   - It drives window 1 through its sizes with `set_default_size`, and through its pages with `WinMsg`s and the header's real back button (`navigation.pop`).
   - It reads mapped pages, mapped buttons, the window surface's width, the summary label, and whether the sheet or the popover is open.
   - Before the change it gave 19 PASS / 28 FAIL. The window opened 798 px wide, so nothing paged.
   - Fix round 1 added checks that fail first. With the C1 guard disabled, the six C1 checks fail: the focus is in `BurrowLiveView`, and the typed text reaches the file. With the strong captures put back, the window-close check fails ("alive true").
   - Its checks (70 in all; the three Esc checks run once each for search, the tag filter and the quick switcher):
  - minimum size is 360 × 360
  - opened narrow at 360 px
  - opened narrow on a note: the note page
  - narrow: the back arrow shows
  - narrow: no sidebar toggle on the note page
  - narrow F9: the sidebar page
  - narrow: the sidebar page fills the window
  - narrow: no sidebar toggle on the sidebar page
  - narrow F9 leaves the wide choice
  - narrow: picking the open note shows the note page
  - narrow: the back arrow shows the sidebar page
  - narrow: picking a note shows the note page
  - narrow: Alt+Left with history stays on the note page
  - narrow: Alt+Left at the top of history shows the sidebar page
  - narrow F9 again: the note page
  - narrow: search shows the sidebar page
  - narrow: search leaves the wide choice
  - narrow: closing the search, then F9: the note page
  - narrow: the tag filter shows the sidebar page
  - narrow: Esc from <search | the tag filter | the quick switcher> stays on the sidebar page
  - narrow: after Esc from <search | the tag filter | the quick switcher>, the focus is on the sidebar page
  - narrow: typing after Esc from <search | the tag filter | the quick switcher> doesn't reach the note
  - narrow: Ctrl+F on the sidebar page shows the note page, find focused
  - narrow: trash, then the next note, stays on the sidebar page
  - narrow: trash, then the next note: the focus stays on the sidebar page
  - narrow: typing after a trash doesn't reach any note
  - narrow: a quick switcher pick shows the note page, focused
  - narrow: a search result shows the note page
  - narrow: closing the search from the note page focuses the note
  - compact: the summary row says G1's values
  - compact: the rows are folded
  - compact: tapping the summary opens the block
  - compact: another note folds the block again
  - compact: backlinks open a bottom sheet
  - compact: Ctrl+Shift+B puts the focus in the sheet
  - compact: the sheet lists the three linking notes
  - compact: closing the sheet gives the focus back to the note
  - 560 px: still separate pages
  - 560 px: the full block
  - 560 px: backlinks open the popover
  - back under 500 sp: the block is folded again
  - crossing 500 sp keeps the note body focused
  - 560 px: a property value has the focus
  - narrowing while a value is edited keeps the block open
  - 1000 px: sidebar and note side by side
  - 1000 px: no back arrow
  - 1000 px: the sidebar's Hide Sidebar button
  - 1000 px: the sidebar is 272 px
  - 1000 px: the backlinks popover opens
  - 1000 px: the find bar's entry is M6's width
  - wide F9: the note alone
  - wide F9: no back arrow
  - wide F9: Show Sidebar in the note header
  - wide F9: the choice is saved
  - hidden, then narrow: the note page
  - hidden, then narrow: no Show Sidebar button
  - hidden, narrow F9: the sidebar page
  - hidden stays hidden after widening
  - hidden: still saved hidden
  - 700 px: side by side
  - 700 px: showing the sidebar keeps the width
  - after a wide note, the window shrinks to 360 px
  - 360 px: the note page fills the window
  - a closed window's widgets are freed

**Commands and expected output:**

```sh
cargo test --workspace                                    # all pass (1174 in the workspace)
cargo clippy --workspace --all-targets -- -D warnings     # clean
cargo fmt --all --check
cargo run -q -p burrow-core --example fixtures -- target/fixtures
BURROW_XVFB_CONTAINER=burrow-xvfb-t1 BURROW_APP_ENV=BURROW_LAYOUT_PROBE=1 \
  tools/xvfb/app.sh layout "wait 30" tools/xvfb/vaults/Notes
grep "LAYOUT PROBE" shots/layout.log                      # LAYOUT PROBE: 70 PASS / 0 FAIL -> PASS
BURROW_XVFB_CONTAINER=burrow-xvfb-t1 tools/xvfb/run.sh --fidelity target/fixtures/r1.md   # 404 PASS, 0 FAIL
BURROW_XVFB_CONTAINER=burrow-xvfb-t1 tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md  # 19 PASS, 0 FAIL
```

**Screenshots** (`tools/xvfb/app.sh` on `tools/xvfb/vaults/Notes`; dark with `BURROW_APP_ENV=ADW_DEBUG_COLOR_SCHEME=prefer-dark`). Light and dark at 360 × 640, 480 × 640 and 1000 × 700, against G1–G5 and A1:
- The note page (G1, G2).
- The sheet (G5).
- The sidebar page (G3).
- Search (G4).
- The deep breadcrumb and the find bar at 360 px.

Use `size W,H`, `act toggle-sidebar`, `act backlinks`, `act search` and `type restic`, then `wshot`.

**Fix round 1** (review: 1 Critical, 2 Important, 10 Minor):
- **C1:** `after_update` drops `Body` and `Title` focus while a narrow window shows its sidebar page, and calls `focus_sidebar_page` instead. That keeps a mapped focus on that page, or focuses the tree (`Sidebar::grab_focus`) or the search or tag page. This covers every source: `close_search`, `close_tag`, `QuickClosed`, and `show()` after a trash.
- **I1:** `hexpand` is gone from the find entry.
- **I2:** `create_popup_func` and the sheet's `open` notify capture each other weakly. A probe check closes a second window and checks that its sheet is freed.
  - Leak probe (`BURROW_LEAK_PROBE=20 BURROW_LEAK_PROBE_FIND=the`, `target/m7-vault`): 20 switches, 0 alive, PASS.
- **Summary dates:** `Part::Date { key, iso }` gives "Due 14 Nov". The year shows when it isn't this one (`short_date_has_year`). `Part::Text` folds whitespace, and the label is single-line.
- **Minors fixed:**
  - the chevron is dim and 14 px;
  - narrowing while a value is edited unfolds the block;
  - the sheet takes the focus on open and gives it back on close;
  - translator comments;
  - the `breakpoint()` helper;
  - screenshots re-taken (`shots/f1-*`).
- **Minors not fixed:**
  - Minor 6, the Tags row's extra line at about 615 px. It comes from the FlowBox's height-for-width, outside this task; logged.
  - Minor 8, the summary living in the `burrow` crate. Accepted, as a deviation.
  - Minor 4: the window opened narrow with no note has no probe check. A second window can't be opened at a set size before its first frame. A tag-result pick and a followed link also aren't driven; their paths share `open_at` with the picks that are.

**Last minors** (re-review):
- **N1:** Ctrl+F shows the note page. Its check failed first: the page stayed on the sidebar, and the hidden find entry had the focus.
- **N2:** `TitleMoved` goes through `PendingFocus::Body`.
- **N3:** checks for trash then next note, and for folding while a value is edited. The second exposed the 500 sp handover and the dropped focus, both fixed as above.
- The expected summary follows the year (`summary_now`).
- The 14 `AdwBottomSheet exceeds AdwBreakpointBin width: requested 549 px` warnings while the quick switcher is open at 360 px also show on round 1's code (`4d4ac7e`). They predate this change, and are not fixed.

**Rulings** (spec §20, "Drafting Task 1 (controller, draft)"):
- The summary row folds again below 500 sp. A find match unfolds it.
- Dates show as "Due 14 Nov" (G1; PROP-01's wording differs, and the mockups set copy), with the year only when it isn't this one. An all-empty block shows "N properties". Multi-line values fold to one line.
- C1: a narrow window's hidden note never takes the focus. Esc from the search, the tag filter or the switcher stays on the sidebar page. The sheet takes and returns the focus.
- The narrow breadcrumb is centred as G1 draws it, with WIN-02's text.
- A narrow window has no sidebar toggle buttons. Search and the tag filter show the sidebar page without touching the wide choice.
- These show the note page: the open note picked again, F2 or Rename Note…, New Note, and history steps. An empty narrow window shows the sidebar page.
- Platform look kept over G3 and G1: the collapsed sidebar background, and Adwaita's back chevron.
- The backlinks button is checked while the sheet is open.
- The find bar entry shrinks.

**Deviations:**
- The summary text is built in `properties::display` (in the `burrow` crate, pure and unit-tested), not `burrow-core`. That is where the row models it summarises live.
- The breadcrumb keeps the vault name where it fits, unlike G1.
- The find bar (M6) changed, so the window can go below 798 px.

**Open:** `Gtk-WARNING: Trying to snapshot GtkGizmo … without a current allocation`.
- It fires intermittently after resizes in the probe.
- It is now identified: the note pane scroller's vertical scrollbar trough (`GtkScrollbar` < `GtkScrolledWindow` < `GtkOverlay` < pane box < `pane_bin`).
- This is likely the unexplained warning in `docs/editor-notes.md`. Not fixed here.

### Task 2: Preferences dialog (§12, boards F1, F2)

**Requirements:**
- **§12 Editor page** (app-wide, GSettings):
  - Use System Font
  - Editor Font, insensitive while Use System Font is on
  - Line Width: Narrow 640, Medium 760, Wide 960, Full (ED-09)
  - Spell Check
  - Show Markdown Syntax (what new windows start with; Ben, 2026-11-11)
- **§12 Vault page** (per vault, `.burrow/settings.json`):
  - Location, with Show in Files
  - Create New Notes In
  - Attachment Folder (folder chooser, default `attachments`)
  - Use Obsidian Property Types
- **§14:** Ctrl+, and **Preferences** in the main menu (D4).
- **THEME-03:** the system font by default, base size 12 pt.

**Files (expected):**
- Create `crates/burrow/src/app/preferences.rs`: a Relm4 component declared with `view!`.
- Modify:
  - `app/app.rs` or `window/mod.rs`: the action, the menu item, the accelerator.
  - `editor/view.rs` and `editor/tags.rs`: line width and font from settings, live.
  - `app/vault.rs`: save VaultSettings and tell windows.
  - `burrow-core/src/vault/state.rs`: TDD for any new rule.
  - `data/tech.benpaulsen.Burrow.gschema.xml`, only if a key is missing.
- Fidelity checks: changing each setting updates an open editor; the vault settings round-trip.

**Planning rulings (controller):**
- **Every change applies at once** to every open window. Nothing needs a restart.
- **Editor Font:** a `GtkFontDialogButton` choosing family and size. The size is the body size that the headings and code scale from (THEME-03's 12 pt is the default).
- **Location** is read-only. Changing a vault's folder is Open Folder as Vault…, not this field.
- **A new Attachment Folder** applies to new attachments only. Existing files aren't moved, and links aren't rewritten.
- **Use Obsidian Property Types** switched off: properties show the types Burrow infers. Switched on: Obsidian's `.obsidian/types.json` wins (PROP-02). Open notes re-render.
- **Spell Check off** stops checking in every open editor and hides the right-click language menu. Show Markdown Syntax doesn't change open windows (Ctrl+M stays per window).

**Draft steps:** follow the standard steps below.

### Task 3: Keyboard Shortcuts dialog (§14)

**Requirements:**
- **§14:** an `AdwShortcutsDialog` listing every shortcut in §14's table, opened with Ctrl+? and from **Keyboard Shortcuts** in the main menu (D4).

**Files (expected):**
- Create `crates/burrow/src/app/shortcuts.rs`: the dialog, from a `.ui` resource or `view!`, whichever libadwaita 1.10's API allows.
- Add the action, the menu item and the accelerator.
- **Guard unit test:** every accelerator set on the app (`set_accels_for_action`) and every editor key in §14 appears in the dialog. A shortcut added later without a dialog entry fails the test.

**Planning rulings (controller):**
- **Sections:** General (windows, switcher, search, preferences, shortcuts, quit), Notes (new, rename, backlinks, Markdown syntax, sidebar, back and forward), Editing (formatting, task, links, insert menu, find), Tables, Sidebar.
- **Shortcuts that work only in one place** say so in their title, for example "Indent list item (outside tables)".

**Draft steps:** follow the standard steps below.

### Task 4: Accessibility pass (ED-23)

**Requirements:**
- **ED-23:**
  - Every control can be reached from the keyboard.
  - The overlay widgets have keyboard equivalents.
  - Screen readers read the rendered text without the hidden markers. This is still unverified; settle it now.
- **Every screen:**
  - main window, wide and narrow
  - every popover and menu
  - dialogs: Preferences, Keyboard Shortcuts, Move To…, rename, delete
  - the welcome window, the quick switcher, search, the tag filter, find, banners and toasts.

**Files (expected):**
- A dev mode or script that walks the AT-SPI tree under Xvfb. It adds `at-spi2-core` and python3-gi Atspi to `tools/xvfb/Containerfile` if missing. It reports controls with no name, icon-only buttons with no label, and widgets the keyboard can't reach (focus chain).
- Fixes across the app.
- A finding on the editor's accessible text: what GTK 4.24's `GtkTextView` `AccessibleText` exposes for invisible-tagged text, and a fix or a documented limit, brought to Ben as a ruling if it can't be fixed.

**Planning rulings (controller):**
- The automated audit is the gate. Ben's Orca pass on his desktop is on the exit checklist. Orca isn't run under Xvfb unless its debug output proves useful for the editor question.

**Draft steps:** follow the standard steps below.

### Task 5: Copy review (§15)

**Requirements:**
- **§15:**
  - Header capitalisation for buttons and menu items, sentence case for body text.
  - Real ellipses (…) and typographic quotes (“ ”).
  - Every string through gettext.
- **The mockups' wording, where they draw a string.**

**Files (expected):**
- A unit test over `po/burrow.pot`: no `...` or straight quotes in msgids, plus the header-capitalisation rule for strings marked as menu items or buttons (by msgctxt or a list).
- String fixes across the app.
- A regenerated `po/burrow.pot`.
- A table in the task's section: every changed string, old → new, and why.

**Draft steps:** follow the standard steps below.

### Task 6: Close out milestone 8

- [ ] **Step 1: Merge** `m8-draft` into `m8-polish`.
- [ ] **Step 2: Verify:**
  - `cargo test --workspace`, clippy and fmt
  - fidelity r1, spacing, home-server (`docs/spike/home-server.md`), eof-quote, eof-callout and long-5000 (release), all at 0 FAIL
  - the bench
  - PERF-05 (`cargo run --release -p burrow-core --example index_bench`)
  - the leak probe
  - the pot.
- [ ] **Step 3: Final review** of the whole branch on the most capable model, then one fix round and one scoped re-review.
- [ ] **Step 4: As built.** Append an "As built" section to this plan.
- [ ] **Step 5: Ben's checklist.** Hand it to Ben, in fish. Anything he reports is fixed or logged before the merge.

**Ben's checklist (exit):**
1. Use Burrow in a narrow side window for a day:
   - 360 and 480 px wide
   - the tree page and the note page
   - the back arrow and F9
   - backlinks in the bottom sheet
   - the properties summary row
   - search and the tag filter.
2. Dark mode on every screen, wide and narrow.
3. Keyboard only:
   - every control reached with Tab
   - every popover and dialog opened and closed without the mouse
   - the shortcuts dialog with Ctrl+?.
4. Preferences:
   - each Editor setting changes open notes at once
   - each Vault setting is kept after a restart.
5. Orca: read a note with links, a table and a callout. No `[[`, `**` or `|` is read aloud.

## Standard draft steps (Tasks 1–5)

- [ ] Read the spec sections and boards named in the task, the global constraints and §20.
- [ ] Write failing tests first: burrow-core unit tests for pure rules, fidelity checks for GTK behaviour. Run them and see them fail.
- [ ] Build the task. Run fmt, clippy, the tests, and fidelity r1 at 0 FAIL. Run the release bench if editor code changed.
- [ ] Screenshot every changed screen under Xvfb (light and dark; 360, 480 and 1000 px where layout changed) and compare it with its board.
- [ ] Record new rulings in spec §20 under "Decided while planning milestone 8", in the same commit as the code.
- [ ] Commit, naming the requirement IDs.
- [ ] Write the task's section here from the verified code: files, interfaces, the tests and their code, the commands with expected output, and any deviation.
