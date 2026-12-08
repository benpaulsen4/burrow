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
  - Two windows (final review m1 to m4, m6), window 1 at 560 px on the sample note, Preferences opened over it, window 2 opened on `Homelab/NAS.md` at 480 px:
    - two windows: the second is active
    - Ctrl+, in another window brings Preferences forward (window 1 active again, still one dialog)
    - window 1 is inactive as it crosses 500 sp
    - an inactive window crossing 500 sp keeps its own body focused
    - an inactive window crossing 500 sp leaves the other window's focus. As window 1's breakpoint changes, a handler on its breakpoint bins moves window 2's focus to its back arrow, and window 2 must still have it afterwards. The old code noted the active window's focus and gave that widget back, which pulled window 2's focus back to its body.
    - 1000 px: the tree has the focus
    - narrowing from the tree with a note open: the note page's last focus, the body (libadwaita restores it as the note page shows; §20)
    - 480 px: the summary row has the focus
    - widening past 500 sp from the summary row: the body takes the focus
    - window 2 (compact): backlinks open the sheet
    - Ctrl+? twice: one Keyboard Shortcuts dialog
    - window 2 is active for Ctrl+, (presented after the Shortcuts dialog closes)
    - Ctrl+, in window 2: Preferences over window 2
  - a closed window's widgets are freed: window 2, after it was compact, opened and closed its sheet, and had Keyboard Shortcuts (twice) and then Preferences over it. Both the window and its sheet must be gone.

*Final review fixes, failed first:* before the fixes the probe printed `FAIL Ctrl+, in another window brings Preferences forward: over window 1 true, window 1 active false`, `FAIL an inactive window crossing 500 sp keeps its own body focused: Some("AdwGizmo")`, `FAIL widening past 500 sp from the summary row: the body takes the focus: Some("AdwGizmo")` and `FAIL Ctrl+? twice: one Keyboard Shortcuts dialog: 2 dialogs`. The review's own m2 scenario (wide, the tree focused, then narrow) never drops the focus: the navigation view moves it into the note page as that page shows. It goes to what last had the focus there, a header toggle in the first runs and the body once the m1 fix kept the body focused. The check is pinned to the body. With the old per-active-window recording put back for one run, three checks fail: "keeps its own body focused" (`AdwGizmo`), "leaves the other window's focus" (`moved to GtkButton, now BurrowLiveView`), and the narrowing check (`GtkToggleButton`). The summary row is the case where the widget stays off screen. The freed check fails (`sheet alive true, window alive true`) with a strong capture of the window put back for one run in `shortcuts::present`. The old check never pressed Ctrl+? in the closed window, so it couldn't have seen that capture.

**Commands and expected output:**

```sh
cargo test --workspace                                    # all pass (1174 in the workspace)
cargo clippy --workspace --all-targets -- -D warnings     # clean
cargo fmt --all --check
cargo run -q -p burrow-core --example fixtures -- target/fixtures
BURROW_XVFB_CONTAINER=burrow-xvfb-t1 BURROW_APP_ENV=BURROW_LAYOUT_PROBE=1 \
  tools/xvfb/app.sh layout "wait 60" tools/xvfb/vaults/Notes
grep "LAYOUT PROBE" shots/layout.log                      # LAYOUT PROBE: 83 PASS / 0 FAIL -> PASS (70 before the final review's checks)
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

**Planning rulings (controller):**
- **Every change applies at once** to every open window. Nothing needs a restart.
- **Editor Font** chooses a family and a size. The size is the body size that the headings and code scale from (THEME-03's 12 pt is the default).
- **Location** is read-only. Changing a vault's folder is Open Folder as Vault…, not this field.
- **A new Attachment Folder** applies to new attachments only. Existing files aren't moved, and links aren't rewritten.
- **Use Obsidian Property Types:** off, properties show the types Burrow infers (or stored in `.burrow/types.json`, PROP-03). On, Obsidian's `.obsidian/types.json` wins. Open notes re-render.
- **Spell Check off** stops checking in every open editor and hides the right-click language menu. Show Markdown Syntax doesn't change open windows (Ctrl+M stays per window).
- **Draft rulings** for Ben are in spec §20 (the Bold-face limit noted there), "Drafting Preferences": the Editor Font row, what the font reaches, refused attachment folders, Obsidian's folder, a failed save, the dialog's size, no vault open.

**Files:**
- Create:
  - `crates/burrow/src/app/preferences.rs`: the `Preferences` component (`#[relm4::component(pub)]`, root `adw::PreferencesDialog`, 660 × 700).
  - `crates/burrow/src/editor/prefs.rs`: line-width nicks and labels, `font_css`, `font_label`, `system_font`, `current_font`, and `EditorFont`, the CSS provider that follows the font keys.
  - `crates/burrow/src/dev/prefs.rs`: the fidelity checks.
- Modify:
  - `burrow-core/src/attach.rs`: `folder_setting`, `FolderError` (`Outside`, `Hidden`, `NotUtf8`, `OuterSpace`), `obsidian_override`.
  - `app/app.rs`: the `app.preferences` action, `App::show_preferences`, `EditorFont` installed at startup, the dialog force-closed and its controller dropped on a vault switch.
  - `app/window/mod.rs`: one menu item, "Preferences", before About Burrow.
  - `app/vault.rs`: `Vault::set_settings`. `app/vault/properties.rs`: the types file follows the setting (the `USE_OBSIDIAN` constant is gone).
  - `app/window/pane.rs`: each editor calls `follow_preferences`.
  - `editor/view.rs`: `connect_font_changed`, `font_key`, and a font check in `size_allocate`. After the final review (m5), the check compares a `(FontDescription, scale, DPI)` tuple and formats no string on each allocation (PERF-01). `editor/mod.rs`: `follow_preferences`, and `font_changed`, which clears the measured caches and restyles.
  - `dev/fidelity.rs`, `dev/mod.rs`, `po/POTFILES`, `po/burrow.pot`.
- `editor/tags.rs` is unchanged: tag scales already multiply the body font. The gschema is unchanged: every key existed.

**Interfaces other tasks rely on:**
- `app.preferences` (no parameter), with `<Control>comma` in `ACCELS` (app.rs; added when Tasks 2 and 3 merged) and in the Shortcuts dialog under General. While the dialog is open, Ctrl+, in any window presents the window it is over (`show_preferences`; §20, final review).
- The main menu's last section is Preferences, then About Burrow. Task 3 adds Keyboard Shortcuts between them (D4).
- `LiveEditor::follow_preferences(&gio::Settings)`. `LiveView::connect_font_changed(Fn())`, called when the view's font changes for any reason (the preference, the system font, the text scale).
- `Vault::set_settings(VaultSettings) -> io::Result<()>`. It writes nothing when the settings are unchanged.
- `PrefsMsg::FontChosen(pango::FontDescription)` and `PrefsMsg::AttachmentFolderChosen(PathBuf)` are what the choosers send. The fidelity checks send them directly.

**How it works:**
- The Editor page's rows are bound to GSettings (`settings.bind`). Line Width uses a nick ↔ index mapping, and the font label a mapping that shows "Family Size".
- **The font:** GTK only sets a text view's font through CSS. `EditorFont` keeps a rule like `textview.burrow-editor { font-family: "Serif"; font-size: 18pt; font-weight: 400; font-style: normal; }` on a display provider at APPLICATION+1. With Use System Font on, or no font chosen, the rule is empty, and `style.css`'s 12 pt applies.
- **Restyling after a font change:** GTK applies the new font at the next layout. `LiveView::size_allocate` compares the font key (the description, the scale factor and `gtk-xft-dpi`, so Large Text counts), and on a change the editor clears the table heights, the space width and the code tab key, then schedules a full restyle and an overlay pass. gtk4-rs has no `css_changed` vfunc.
- **Vault settings:** `Vault::set_settings` saves atomically. Then:
  - A new attachment folder updates the sidebar's hidden-attachments rule.
  - A new Use Obsidian Property Types reloads the types file, which sends `PropertyTypesChanged` if a type changed.
  - New notes and attachments read `vault.settings()` when they are made, so they follow at once.

**Tests (written first; seen failing):**

burrow-core, `attach.rs` (they failed to compile before the functions existed):

```rust
    #[test]
    fn a_chosen_folder_becomes_a_vault_relative_setting() {
        let setting = |p: &str| folder_setting(Path::new(V), Path::new(p));
        assert_eq!(setting("/v/attachments").as_deref(), Ok("attachments"));
        assert_eq!(setting("/v/Media/Files").as_deref(), Ok("Media/Files"));
        assert_eq!(setting("/v/Media/Files/").as_deref(), Ok("Media/Files"));
        // The vault's own folder is Obsidian's `/`.
        assert_eq!(setting("/v").as_deref(), Ok("/"));
        // Whatever is chosen, attachments then go there.
        for p in ["/v/attachments", "/v/Media/Files", "/v"] {
            let s = setting(p).unwrap();
            assert_eq!(folder("/v/A/n.md", &s, None), PathBuf::from(p), "{p}");
        }
    }

    #[test]
    fn a_chosen_folder_outside_the_vault_or_hidden_is_refused() {
        let setting = |p: &str| folder_setting(Path::new(V), Path::new(p));
        assert_eq!(setting("/elsewhere"), Err(FolderError::Outside));
        assert_eq!(setting("/vault2/img"), Err(FolderError::Outside));
        assert_eq!(setting("/v/../w"), Err(FolderError::Outside));
        assert_eq!(setting("/v/.burrow"), Err(FolderError::Hidden));
        assert_eq!(setting("/v/a/.git/x"), Err(FolderError::Hidden));
    }

    #[test]
    fn a_chosen_folder_whose_setting_would_be_trimmed_is_refused() {
        let setting = |p: &str| folder_setting(Path::new(V), Path::new(p));
        // The setting is read trimmed, so these would put files elsewhere.
        assert_eq!(setting("/v/ img"), Err(FolderError::OuterSpace));
        assert_eq!(setting("/v/img "), Err(FolderError::OuterSpace));
        assert_eq!(setting("/v/ a/b"), Err(FolderError::OuterSpace));
        assert_eq!(setting("/v/a/b\t"), Err(FolderError::OuterSpace));
        // Spaces inside the setting are kept, and files go where chosen.
        for p in ["/v/My Files", "/v/a/ b", "/v/a /b"] {
            let s = setting(p).unwrap();
            assert_eq!(folder("/v/A/n.md", &s, None), PathBuf::from(p), "{p}");
        }
    }

    #[test]
    fn obsidian_overrides_only_with_a_usable_setting() {
        assert_eq!(obsidian_override(None), None);
        assert_eq!(obsidian_override(Some("{}")), None);
        assert_eq!(obsidian_override(Some("{not json")), None);
        let json = r#"{"attachmentFolderPath": "../outside"}"#;
        assert_eq!(obsidian_override(Some(json)), None);
        let json = r#"{"attachmentFolderPath": "Media/Files"}"#;
        assert_eq!(
            obsidian_override(Some(json)).as_deref(),
            Some("Media/Files")
        );
        let json = r#"{"attachmentFolderPath": "./"}"#;
        assert_eq!(obsidian_override(Some(json)).as_deref(), Some("./"));
    }
```

`app/vault.rs` (they failed to compile before `set_settings` existed):

```rust
    #[test]
    fn unchanged_vault_settings_write_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        v.set_settings(v.settings()).unwrap();
        assert!(!dir.path().join(".burrow/settings.json").exists());
    }

    #[test]
    fn vault_settings_are_saved_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        let mut s = v.settings();
        s.new_notes_in = state::NewNotesIn::VaultRoot;
        s.attachment_folder = "Media/img".into();
        s.use_obsidian_property_types = false;
        v.set_settings(s.clone()).unwrap();
        assert_eq!(v.settings(), s);
        assert_eq!(state::load_settings(dir.path()), s);
        assert_eq!(vault_in(dir.path()).settings(), s);
    }

    #[test]
    fn a_new_attachment_folder_moves_nothing_and_shows_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "attachments/pic.png", "png");
        write(dir.path(), "Media/x.png", "png");
        write(dir.path(), "a.md", "a");
        let v = vault_in(dir.path());
        assert_eq!(top_names(&v), ["Media", "a"]);
        let mut s = v.settings();
        s.attachment_folder = "Media".into();
        v.set_settings(s).unwrap();
        // The old folder is an ordinary folder now; the new one is left out.
        assert_eq!(top_names(&v), ["attachments", "a"]);
        assert!(dir.path().join("attachments/pic.png").is_file());
    }

    #[test]
    fn obsidian_property_types_follow_the_setting() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            ".obsidian/types.json",
            r#"{"types": {"due": "date"}}"#,
        );
        write(
            dir.path(),
            ".burrow/types.json",
            r#"{"types": {"due": "text"}}"#,
        );
        let v = vault_in(dir.path());
        assert_eq!(v.property_type("due"), Some(PropType::Date));
        let mut s = v.settings();
        s.use_obsidian_property_types = false;
        v.set_settings(s.clone()).unwrap();
        assert_eq!(v.property_type("due"), Some(PropType::Text));
        // Stored types go to Burrow's own file now.
        v.set_property_type("size", PropType::Number).unwrap();
        let burrow = std::fs::read_to_string(dir.path().join(".burrow/types.json")).unwrap();
        assert!(burrow.contains("\"size\""), "{burrow}");
        let obsidian = std::fs::read_to_string(dir.path().join(".obsidian/types.json")).unwrap();
        assert!(!obsidian.contains("size"), "{obsidian}");
        // Reopened, the vault reads the file the setting names.
        assert_eq!(
            vault_in(dir.path()).property_type("due"),
            Some(PropType::Text)
        );
        s.use_obsidian_property_types = true;
        v.set_settings(s).unwrap();
        assert_eq!(v.property_type("due"), Some(PropType::Date));
    }
```

`editor/prefs.rs` unit tests cover these:
- line-width nicks round-trip
- the system font needs no rule
- a chosen font gives its family, its size in pt, and its weight and style
- `font_label` falls back to 12 pt
- CSS string escaping.

Fidelity (`dev/prefs.rs`, run at the end of `fidelity::run`). It uses in-memory GSettings and a temporary vault; the dialog is presented over the dev window. The checks:
- Preferences opens on its Editor page (F1)
- Line Width in Preferences changes an open editor's column at once (ED-09)
- the Line Width row follows its setting
- Editor Font is insensitive while Use System Font is on (F1)
- a chosen Editor Font is the open editor's body font at once (§12)
- the body and headings scale from the chosen size (THEME-03)
- a font change restyles the note: tags and overlays are a full restyle's
- Use System Font goes back to the system font at 12 pt (THEME-03)
- Spell Check off stops checking open editors and hides the menu (ED-22)
- Show Markdown Syntax in Preferences saves what new windows start with
- the Vault page shows the vault's folder (F2)
- Create New Notes In is saved and in force at once (§12)
- Use Obsidian Property Types is saved and in force at once (PROP-03)
- a chosen Attachment Folder is saved vault-relative and shown (ED-18)
- a folder outside the vault, hidden, or named with outer spaces is refused, and nothing changes
- the vault settings round-trip through .burrow/settings.json
- Obsidian's attachment folder shows (Files/img; an empty setting shows `/`), and the row can't change it (ED-18)

With `follow_preferences` and the font check stubbed out, "Line Width … at once" and "a font change restyles the note" FAIL, and the rest of the run passes.

**Commands and expected output:**
- `cargo test --workspace`: all pass (burrow 407, burrow-core 433, …).
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `BURROW_XVFB_CONTAINER=burrow-xvfb-t2 tools/xvfb/run.sh --fidelity target/fixtures/r1.md`: 421 PASS, 0 FAIL.
- `BURROW_XVFB_CONTAINER=burrow-xvfb-t2 tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md`: every line PASS (keystroke median 8.8 ms).
- Screenshots: `tools/xvfb/app.sh` on a `tools/sample-vault.sh` vault, opened with `key ctrl+comma` (light, and dark with `BURROW_APP_ENV=ADW_DEBUG_COLOR_SCHEME=prefer-dark`; 1000, 480 and 360 wide). The 480 and 360 runs need the accelerator from the merge, or the menu.

**Deviations:**
- Editor Font is an activatable row (font and chevron, as F1 draws it) that opens `GtkFontDialog`, not a `GtkFontDialogButton`, whose raised "Adwaita Sans Regular 12" button doesn't match F1. A chosen face applies too.
- New copy uses straight apostrophes, like the existing msgids (Task 5's copy review rules on quotes).

### Task 3: Keyboard Shortcuts dialog (§14)

**Requirements:**
- **§14:** an `AdwShortcutsDialog` listing every shortcut in §14's table, opened with Ctrl+? and from **Keyboard Shortcuts** in the main menu (D4).

**Files:**
- Create `crates/burrow/src/app/shortcuts.rs`: `sections()` (the table of every shortcut, by section: General, Notes, Editing, Tables, Sidebar), `present(parent)` (builds `adw::ShortcutsDialog` / `ShortcutsSection` / `ShortcutsItem` from it) and the guard tests. libadwaita-rs 0.9 exposes all three types, so no `.ui` string is needed. The dialog is built in code, not `view!`, because its rows are data shared with the guard tests (one row per key), not static layout.
- Modify `crates/burrow/src/app/app.rs`: the window accelerators move out of `run()` into `pub(super) const ACCELS` (so the test can read them) and gain `("win.shortcuts", &["<Control>question"])`.
- Modify `crates/burrow/src/app/window/mod.rs`: the `win.shortcuts` action (opens the dialog over the window) and one menu item, **Keyboard Shortcuts**, in the last section before About.
- Modify `crates/burrow/src/app/mod.rs`, `po/POTFILES`, `po/burrow.pot`.

**Interfaces other tasks rely on:**
- `shortcuts::sections()` (returns `Section { id, title, entries }`, each `Entry { title, accel, scope }`): a new shortcut anywhere must be added here. The Preferences row (`<Control>comma`) is already listed; Task 2's Preferences menu item and `app.preferences` with `<Control>comma` went into `ACCELS` at the merge, and the guard checks it.
- The menu change is one `app.append(...)` line.

**Tests (crates/burrow/src/app/shortcuts.rs, `cargo test -p burrow shortcuts`):**
- `every_app_accelerator_is_listed`: every accelerator in `app::ACCELS` is in `sections()`.
- `every_spec_key_is_listed_in_its_scope`: `include_str!`s the spec, parses §14's table, and requires every (scope, key) pair (scope: tables, sidebar, other, from the Scope column) to be in the dialog under the same scope, spelled as §14 spells it (`display()` turns `<Control><Shift>n` into `Ctrl+Shift+N`). Covers the editor keys the app doesn't set as accelerators; removing the Tables "Next cell" row fails it although Editing still has Tab.
- `scoped_rows_say_where_they_work`: checks the rows' `Scope` data (section ids, not translated text): Tables rows are `InsideTables`, Sidebar rows `SidebarOnly`, Editing's Tab and Shift+Tab `OutsideTables`, and every scoped row's title has a parenthesised place.
- `accelerators_are_set_only_from_the_listed_table`: walks `src/`; exactly one `set_accels_for_action` (the `ACCELS` loop) and `ShortcutController::new` only in `app/window/mod.rs` (3) and `dev/window.rs` (1), so a new key binding outside the table fails until it is added to the dialog and the allowlist.
- `display_matches_spec_spelling`.
- Fix round 1 also adds Ctrl+G / Ctrl+Shift+G (find next / previous, ED-21) to §14 (corrected in §20) and to Editing.
- Failed first: with the Show Markdown Syntax row removed, both guard tests fail (`win.show-syntax: accelerator <Control>m is not in the Keyboard Shortcuts dialog`; `§14 key Ctrl+M is not in the dialog`).

**Commands:**
- `cargo test -p burrow shortcuts`: 5 passed.
- Under Xvfb (`BURROW_XVFB_CONTAINER=burrow-xvfb-t3 tools/xvfb/app.sh NAME "wait 2; size 1000,700; act shortcuts; wait 2; shot NAME" target/fixtures`): the dialog opens; `key ctrl+question` also opens it; the menu shows **Keyboard Shortcuts** with Ctrl+? beside it.

**Rulings (controller, draft):** recorded in §20 (window action; sentence-case titles; scope suffixes; table-key titles from the B6 hints).

**Deviations:** none from the brief. The menu item sits before About; Task 2's Preferences item goes above it, as D4 shows.

**Final review (m4):** `present(parent: &adw::ApplicationWindow)` returns early if a Keyboard Shortcuts dialog is already presented over `parent` (anywhere in its widget tree, so also under Preferences). Ctrl+? pressed again never stacks a second one. The layout probe checks it ("Ctrl+? twice: one Keyboard Shortcuts dialog"; 2 dialogs before the fix).

### Task 4: Accessibility pass (ED-23)

**Requirements:**
- **ED-23:**
  - Every control can be reached from the keyboard.
  - The overlay widgets have keyboard equivalents.
  - Screen readers read the rendered text without the hidden markers (settled below: the content is right, the offsets aren't; a ruling for Ben).
- **Every screen:** the main window wide (1000 px), narrow (480) and compact (360); every popover and menu; Preferences (both pages, wide and narrow), Keyboard Shortcuts, Move To…, rename (note title, folder popover), new folder, the trash, delete-permanently and unsaved-changes dialogs; the welcome window (with and without the missing-vault banner), the quick switcher, search, the tag filter, find, the disk banner and a toast.

**Files:**
- Create `crates/burrow/src/dev/a11y.rs`: `requested()` (`BURROW_A11Y_AUDIT`), `run(Option<&Vault>)` and the screen list. Each screen opens, settles 700 ms, prints `A11Y-SCREEN name` and waits for a line on stdin (the AT-SPI walk); then the keyboard check (`keys_report`), the close, the next screen. With no vault it audits the welcome window.
- Create `tools/xvfb/a11y-audit.py` (python-gobject's `Atspi`): runs Burrow, walks the showing AT-SPI tree per screen, fails unnamed controls, applies `LIMITS`, and on the "editor text" screens prints what the Text interface gives next to the buffer (`A11Y-BUFFER`, hex).
- Create `tools/xvfb/a11y-audit.sh`: three runs (vault, welcome, missing) with a throwaway HOME, as `app.sh`; prints findings and one total per run; full log in `shots/a11y-audit.log`.
- Modify `tools/xvfb/Containerfile`: `at-spi2-core python-gobject` (the image was rebuilt with `podman build --from localhost/burrow-spike-run -t localhost/burrow-spike-run tools/xvfb`; GTK stays 4.24.1, libadwaita 1.10.0).
- Modify `crates/burrow/src/app/app.rs`: the audit's two hooks (after `restore_windows`, and when the welcome window shows).
- Fixes:
  - `app/sidebar.rs`: a tree row's list item is named by its name (a binding beside the label's, unbound with it); a folder row's description is "Folder"; the Tags heading is named "Tags"; a tag row clears the description.
  - `editor/mod.rs`: the text view is named "Note Text"; its key controller is named `burrow-keys` (so is completion's, `editor/complete.rs`) for the audit's key presses.
  - `note_header.rs`: the title field is named "Note Title".
  - `editor/overlays.rs`: a task's checkbox is named "Task".
  - `app/move_dialog.rs`: the filter entry is named by its placeholder, each folder row by its label.
- Modify `po/POTFILES` (adds `note_header.rs`, `app/window/notice.rs`, `editor/mod.rs`: their strings, the disk banner's among them, were missing from the pot) and `po/burrow.pot`.
- Modify the spec (§20 drafting rulings and the editor-text finding) and `docs/editor-notes.md`.

**Interfaces other tasks rely on:**
- `tools/xvfb/a11y-audit.sh` is Task 6's accessibility gate: `A11Y AUDIT: 0 FAIL / … LIMIT -> PASS` for each of the three runs.
- A new screen (a popover, a dialog) is added to `dev::a11y::screens()`; a new GTK internal that can't be named goes into `LIMITS` in `a11y-audit.py` with its reason.
- The editor's capture-phase key controllers are named `burrow-keys`.

**The checks (the audit is the test):**

*Names* (`a11y-audit.py`): every showing node with a control role (push/toggle button, check box, radio, menu items, entry, editable text, combo box, spin button, slider, link, page tab, list item, tree item, table cell, switch) must have a non-empty `get_name()`.

*Keyboard* (`dev::a11y::keys_report`): the Tab chain is GTK's own focus moves from the screen's root (the open dialog, else the newest open popover, else the open bottom sheet, else the window), forward and back from the current focus, plus the arrow keys from each stop:

```rust
fn tab_chain(root: &gtk::Widget) -> Vec<gtk::Widget> {
    let Some(top) = root.root() else {
        return Vec::new();
    };
    let start = top.focus();
    // Where the focus is now counts: a dialog's entry, focused as it opens,
    // may be its only stop.
    let mut seen: Vec<gtk::Widget> = start
        .iter()
        .filter(|f| *f == root || f.is_ancestor(root))
        .cloned()
        .collect();
    for dir in [gtk::DirectionType::TabForward, gtk::DirectionType::TabBackward] {
        if let Some(s) = &start {
            s.grab_focus();
        }
        for _ in 0..400 {
            if !root.child_focus(dir) {
                break;
            }
            let Some(f) = top.focus() else { break };
            if seen.contains(&f) {
                break;
            }
            seen.push(f);
        }
    }
    // ... the focus is put back
    seen
}
```

A control (a button, check, switch, entry text, text view, list, activatable row, `GtkModelButton`, a focusable widget with a click gesture) is reached if the focus lands on it or in it, or in a list, text view, date grid or chip box around it. Controls in the note's text are `OVERLAY` (their keys are ED-23's: Ctrl+Enter, Alt+Enter, the arrows; the insert menu, the completion and the callout picker keep the focus in the text). A non-focusable list beside a focused entry is `ROUTED` (quick switcher, tag suggestions). A click-gesture widget with no control in, around or beside it is `CLICK-ONLY`.

*Leaving the text* (`leave_text_check`, screen "editor text"): Ctrl+Tab and Ctrl+Shift+Tab, pressed through the `burrow-keys` controllers on a plain line, a list item and a table row, must not be taken; plain Tab on a table row must be (proof the presses arrive).

*Editor text* (`editor_text` in the walker, screens "editor text" and "editor text raw"): character count, `get_text(0, -1)` and `get_text(0, count)`, hidden Markdown counts, and the line, word and character at the caret beside the buffer's text at the same offsets; then the note line by line from 0, as Say All reads. A screen with no "Note Text" node is a FAIL (`[editor text] no note text found`; final review m7). With the label it looks for misspelt for one run, the old walker passed (`0 FAIL`) and the new one fails both screens.

*Failed first:* the first run (before the fixes) reported 27 FAIL on four screens, among them `no name: list item … grouping “Notes”` (tree rows), `no name: text … grouping “Home server setup”` (editor and title), `no name: check box` (tasks), and in Move To… `no name: entry` and `no name: list item`. The harness's false positives on that run (menu items as click-only, the date grid's days, chips, the focused-entry dialogs) were fixed in the harness, each checked against the widget's code.

**Commands:**
- `BURROW_XVFB_CONTAINER=burrow-xvfb-t4 tools/xvfb/a11y-audit.sh` (about a minute; 46 + 1 + 1 screens):
  ```
  == vault
  A11Y AUDIT: 0 FAIL / 13 LIMIT -> PASS
  == welcome
  A11Y AUDIT: 0 FAIL / 1 LIMIT -> PASS
  == missing
  A11Y AUDIT: 0 FAIL / 1 LIMIT -> PASS
  ```
  plus the `LIMIT`, `OVERLAY` and `ROUTED` lines. `--tree` prints every showing node; `--debug` an unnamed node's relations; `BURROW_A11Y_ENV=BURROW_A11Y_DEBUG=1` each Tab chain.
- `grep A11Y-TEXT shots/a11y-audit.log` after a `vault` run (sample note, caret after "Install **Fedora"):
  ```
  A11Y-TEXT buffer 614 chars, 383 shown; cursor at 415 (278 shown before it), line 14
  A11Y-TEXT AT-SPI: 383 characters, caret at 415
  A11Y-TEXT   get_text(0, count) gives 255 characters; get_text(0, -1) gives 383
  A11Y-TEXT   line at caret: 'Install **Fedora Server** on the SSD' [393, 429); buffer there: '- [x] Install **Fedora Server** on t'
  A11Y-TEXT   word at caret: 'Server** ' [410, 419); buffer there: 'edora Ser'
  A11Y-TEXT   char at caret: 'r' [415, 416); buffer there: ' '
  ```
  and in raw mode every offset agrees (614, 614; word 'Fedora ', char ' ').
- `cargo test --workspace`: 1194 passed (fix round 1). Fidelity r1: 422 PASS, 0 FAIL. Release bench (long-5000): 19 PASS, 0 FAIL. Layout probe: 70 PASS / 0 FAIL (the tree rows' new binding is freed with a closed window).

**Limits** (in `LIMITS`, each with its reason; GTK's or libadwaita's own):
- Menu items (`GtkModelButton`) have no AT-SPI name in GTK 4.24: the label has the presentation role, so labelled-by names nothing. Every `GtkPopoverMenu` (the main menu, the context menus, libspelling's). A Burrow workaround is possible and offered to Ben, not built.
- The window's close button isn't a Tab stop (Ctrl+W). GtkSearchBar's close button has no name (Esc). AdwShortcutsDialog's row list items have no name, and its close button isn't a Tab stop (Esc). AdwComboRow's selected-item display has no name (the combo box has).

**Rulings (controller, draft):** in spec §20 under Accessibility: the audit's scope and rule; the new names and their capitalisation; Ctrl+Tab leaves the editor; the limits; **the editor's accessible text** (GTK leaves hidden text out of the content but mixes offset spaces: word and character at the caret are read from the wrong place, and table cells and task states aren't in the text). Options for Ben: (1) a known limit for v1, reported to GTK, with Ctrl+M as the consistent mode; (2) Burrow implements `GtkAccessibleText` on its view later. The controller suggests 1 now.

**Deviations:**
- The brief expected `at-spi2-core` to be added: it was already in the base image; `python-gobject` was added.
- Screenshots: no screen changed visually (accessible names and descriptions only), so none were taken.
- The old `a11y-probe.sh` / `a11y-walk.py` (M2) are kept; the audit's "editor text" screen supersedes them.
- The `po/POTFILES` fix goes beyond the task (three files with strings were missing); Task 5 should re-check the list.

**Fix round 1** (review: spec FAIL on I1–I4, quality PASS):
- **I1, the run must be whole:** the app prints `A11Y-SCREENS n` first; the walker fails a run that walks fewer screens, never prints `A11Y-END`, exits non-zero, or prints `panicked` (read to the end, after `A11Y-END` too). Shown failing with a forced `assert!` at screen 17 (`FAIL the app panicked`, `FAIL 16 of 46 screens were walked`, `FAIL the app never finished (no A11Y-END)`, `FAIL the app exited with -6`), then reverted.
- **I2, each screen's root:** `dev::a11y::expected(name)` gives every screen an `Expect` (`Window(class)`, `WindowNot(shown, hidden)`, `Focus(class)`, `Popover(class)`, `Menu`, `Dialog(class, type or title)`, `Sheet`); a screen missing from it, or whose root doesn't match, prints `UNREACHED the screen didn't open: expected …, the root is …`. The welcome run expects the `AdwBanner` when `BURROW_A11Y_RUN=missing`. Shown failing with the date picker's button class renamed (`FAIL [date picker] unreached: the screen didn't open: expected Some(Popover("date-picker")), the root is AdwApplicationWindow …`), then reverted.
- **I3, the missing screens**, all driven under Xvfb: "image note" (Recipes/Bread.md, now with `![A sourdough loaf|200](loaf.png)` and `![[loaf.png]]`), "editor context menu" (`menu.popup` on the text view: GTK's menu with libspelling's items), "property rename" (`prop.rename`), "link property suggestions" (`[[Net` in Owner's entry), "table hint bar" (the window made 1050 px tall: a bar that wouldn't fit under the table isn't shown), "compact properties unfolded" (the summary row clicked at 360 px), "changed banner" (an unsaved edit, the file changed on disk, then the banner's Reload). Left for Ben's Orca pass: libspelling's suggestions for a misspelt word (they fill on a right-click over the word, which needs a pointer; the menu around them is audited).
- **I4, images:** `burrow-core` `Widget::Image` gains `alt: Option<String>` (the Markdown alt or the embed alias without Obsidian's size hint; `None` for a bare size or nothing; in the diff hash). Test `images_keep_their_alt_text_without_the_size_hint` (crates/burrow-core/tests/markdown.rs) failed to compile first (no `alt` field), passes now. The overlay sets the picture's alternative text and accessible label to the alt text, else the file name, only when it changes (the slot keeps `spoken`), so a keystroke's re-bind costs one string compare. The placeholder's icon has the presentation role. The walker fails an unnamed image directly in the note's text.
- **A crash found on the way:** with the title focused in a note with an image, opening another note aborted in GTK (`quantize_value: assertion failed (GTK_IS_WIDGET (widget))`, or SIGSEGV), with GTK's accessibility off too. gdb: `note_header::set_margin_keeping_view`'s idle resynced an adjustment whose text view was gone. The idle now also holds the view weakly and runs only while it is in a window. Reproduced and checked with the audit (before: 4 of 46 screens; after: 46 of 46); `docs/editor-notes.md` records it.
- **Minors:** M1 the find limit allows one unnamed button a screen (a second fails); M2 the menu-item limit needs a menu item with content under a `menu`; M3 a control in the note's text passes only if it is a task checkbox or a row of the insert menu, the callout picker or the link completion (`keyboard_overlay`), else it fails; M4 and M5 in §20 (Show Markdown Syntax as the lasting mode; the Orca pass decides on menu items before any workaround; images and the revealed caret line in the editor-text ruling); M6 a limit seen on several screens is printed once, then `LIMIT also on …`. Also from the stricter dedup: the AdwDialog close-button limit now names Preferences too (it was hidden before). The arrow-key reach no longer starts from a text view (there the arrows move the cursor). None skipped.
- Numbers: audit `0 FAIL / 13 LIMIT` (vault, 46 screens), `0 FAIL / 1 LIMIT` (welcome, missing); `cargo test --workspace` 1194 passed; fidelity r1 422 PASS, 0 FAIL; release bench 19 PASS; layout probe 70 PASS / 0 FAIL.

### Task 5: Copy review (§15)

**Requirements:** §15 header case for buttons and menu items, sentence case for body text; real ellipses and typographic quotes; every string through gettext; the mockups' wording wins where they draw a string.

**Files:**
- `crates/burrow/src/i18n.rs`: three tests (below), added first; all three failed against the old code.
- `po/POTFILES` (+ `dev/a11y.rs`, which calls gettext), `po/burrow.pot` (regenerated, 323 entries), spec §20 ("Copy review").
- 16 source files: 77 straight apostrophes in msgids became ’; four accessible names re-cased. Tests that assert on the English text were updated (`moving.rs`, `rename.rs`, `properties/mod.rs`, `folder_popover.rs`).

**Tests (`i18n::tests`):**
- `msgids_have_real_ellipses_and_typographic_quotes`: no `...`, `'` or `"` in any msgid of the pot, except `LITERAL_SYNTAX` (empty).
- `button_menu_and_title_strings_use_header_case`: every string in `HEADER_CASE` is in the pot (a stale list fails) and passes `header_case_problem` (every word capitalised except the HIG short words (a, an, and, as, at, but, by, for, in, nor, of, on, or, the, to, up), unless first or last; `{placeholders}` skipped). The checker is itself tested.
- `every_source_file_that_calls_gettext_is_in_potfiles`: scans `crates/**/*.rs` for calls to gettext, gettext_f, ngettext(_f), pgettext, npgettext (ignores comments and definitions; skips `i18n.rs`), and that every POTFILES entry exists.

**Changed strings (old to new):**
| Old | New | Why |
|---|---|---|
| the 51 msgids listed below | same with ’ | §15, controller ruling |
| Note name | Note Name | accessible name of an entry names a control: header case |
| Folder name | Folder Name | same |
| Link suggestions | Link Suggestions | accessible name of a list |
| Search results | Search Results | same |
| Property name (rename popover entry, no placeholder) | Property Name (new msgid; the add popover keeps "Property name" as its placeholder) | accessible name of a control (review I-1) |

**Kept, by rule:** "Move To…" (D1, D2 draw it), "Create note “…”", "Add property", "Choose/Link/Add alias" hint labels, "No notes yet" (E5), "No Notes Yet" (E5); "Search notes", "Filter folders", "Property name" (the add popover's; all also visible placeholders: sentence case); Keyboard Shortcuts rows (Task 3). No wording changed.

**Commands and results:**
- `cargo test --workspace` all pass (burrow 423); clippy and fmt clean.
- fidelity r1: 422 PASS, 0 FAIL; a11y audit: vault 0 FAIL / 13 LIMIT, welcome and missing 0 FAIL / 1 LIMIT; layout probe 70 PASS / 0 FAIL.
- Dev-check messages that quote the old apostrophes are developer text, not UI, and are unchanged.
- Checked, fine: `burrow-core`'s English callout names exist only in test helpers; the UI passes gettext-backed labels.
- `dev/a11y.rs` is in POTFILES because it calls `gettext("Reload")` to find the button; it may only reuse msgids the app already has (it adds none). A dev-only literal would reach translators, so don't add one there. A fourth test, `every_gettext_literal_in_the_source_is_in_the_catalogue`, scans the source for gettext literals and checks each is in the pot, so a stale pot fails (shown failing with a temporary `gettext("Couldn't do it...")`).
- The msgids that changed (apostrophe):
  - "A folder name can’t end with a dot"
  - "A folder name can’t start with a dot"
  - "A property name can’t have line breaks"
  - "Burrow can’t edit this value. Use Show Markdown Syntax to change it."
  - "Burrow couldn’t make this edit safely, so the note wasn’t changed"
  - "“{char}” can’t be used in a folder name"
  - "“{char}” can’t be used in a note title"
  - "Couldn’t attach “{name}”"
  - "Couldn’t create a note"
  - "Couldn’t create the folder"
  - "Couldn’t create the folder at {path}."
  - "Couldn’t find “{name}”"
  - "Couldn’t move “{name}”"
  - "Couldn’t move “{name}” there"
  - "Couldn’t move “{name}” to the trash"
  - "Couldn’t open Files"
  - "Couldn’t open “{name}”"
  - "Couldn’t open the folder chooser."
  - "Couldn’t paste the image"
  - "Couldn’t read the vault’s links, so “{name}” wasn’t moved"
  - "Couldn’t read the vault’s links, so “{name}” wasn’t renamed"
  - "Couldn’t rename “{name}”"
  - "Couldn’t rename the folder"
  - "Couldn’t save “{name}”"
  - "Couldn’t save the pasted image"
  - "Couldn’t save the vault settings"
  - "Couldn’t undo the move"
  - "Couldn’t update links in “{name}”"
  - "Doesn’t match the type {type}"
  - "Links can’t be followed in this vault"
  - "Links in {n} open note couldn’t be updated"
  - +msgid_plural "Links in {n} open notes couldn’t be updated"
  - "“{name}” couldn’t be saved."
  - "Remote images aren’t loaded"
  - "Set in Obsidian’s settings"
  - "The attachment folder can’t be a hidden folder"
  - "The attachment folder’s name can’t start or end with a space"
  - "The property type couldn’t be saved"
  - "The vault at {path} couldn’t be found."
  - "The vault’s property types file isn’t valid, so the type wasn’t changed"
  - "This folder’s name can’t be saved as a setting"
  - "This front matter isn’t valid YAML, so it is shown as text."
  - "This isn’t a number"
  - "This isn’t a time"
  - "This location has no trash. It can’t be undone."
  - "This name can’t be used"
  - "This name can’t be used for a property"
  - "This note isn’t valid UTF-8 text, so Burrow won’t edit it."
  - "This property has changed, so the edit wasn’t made"
  - "This value can’t be written"
  - "“{value}” isn’t a number, so {key} keeps its value"

### Task 6: Close out milestone 8

- [x] **Step 1: Merge** `m8-draft` into `m8-polish`.
- [x] **Step 2: Verify:**
  - `cargo test --workspace`, clippy and fmt
  - fidelity r1, spacing, home-server (`docs/spike/home-server.md`), eof-quote, eof-callout and long-5000 (release), all at 0 FAIL
  - the bench
  - PERF-05 (`cargo run --release -p burrow-core --example index_bench`)
  - the leak probe
  - the pot.
- [x] **Step 3: Final review** of the whole branch on the most capable model, then one fix round and one scoped re-review.
- [x] **Step 4: As built.** Append an "As built" section to this plan.
- [x] **Step 5: Ben's checklist.** Hand it to Ben, in fish. Anything he reports is fixed or logged before the merge.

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

- [x] Read the spec sections and boards named in the task, the global constraints and §20.
- [x] Write failing tests first: burrow-core unit tests for pure rules, fidelity checks for GTK behaviour. Run them and see them fail.
- [x] Build the task. Run fmt, clippy, the tests, and fidelity r1 at 0 FAIL. Run the release bench if editor code changed.
- [x] Screenshot every changed screen under Xvfb (light and dark; 360, 480 and 1000 px where layout changed) and compare it with its board.
- [x] Record new rulings in spec §20 under "Decided while planning milestone 8", in the same commit as the code.
- [x] Commit, naming the requirement IDs.
- [x] Write the task's section here from the verified code: files, interfaces, the tests and their code, the commands with expected output, and any deviation.

## As built

### Commits by task
| Task | Commits |
|---|---|
| 0 Planning decisions, skeleton | f0f1526 |
| 1 Adaptive layout | 31cc789, a655d76, bad1fca, 4d4ac7e, 4b725a2; merge ea6cbc3 |
| 2 Preferences | 001767d, 0cf1f2b, 041a2a9; merge dd5d733 (with `app.preferences` added to `ACCELS`) |
| 3 Keyboard Shortcuts | 9fed37e, 4a48dec, 24d992d; merge 17677e5 |
| Stage A integration | d1d7679 (the shortcuts action held its window strongly) |
| 4 Accessibility | 6f5d139, 47b4a54, 45a6b4b, 671db78, c6cce11 |
| 5 Copy review | 214f45c, 493de53 |
| 6 Close out | 878c1fd (approval, plan tail restored), aff4dcd, e5544ab, dedc772, e2f4f78, f72ca84, d83d981, this commit |

### How it differs from the original plan
- **Drafted from code.** As in milestones 3 to 7, every task was built and reviewed on `m8-draft`, and this plan records that code. Execution was a fast-forward of `m8-polish` to `m8-draft` plus Task 6.
- **Stage A ran in parallel** (Tasks 1, 2 and 3 in worktrees), then Tasks 4 and 5 in order on the merged branch.
- **A leak only the merge showed (d1d7679).** Task 3's `win.shortcuts` action captured its window strongly. Each task passed alone; Task 1's closed-window check failed once both were merged. The action now holds the window weakly.
- **The narrow-width root cause.** The window could not go below about 800 px (Ben's milestone 3 complaint) because the hidden find bar held the note page at 526 px. Its entry now shrinks.
- **Summary row text lives in the `burrow` crate** (`properties::display`), next to the row models, not in `burrow-core`.
- **Two crashes fixed beyond the plan (Task 4).** An idle in `note_header::set_margin_keeping_view`, and one in `editor::replace_keeping_position`, could run after the note's view was gone (opening another note with the title focused; a reload then a note switch). Both now run only while the view is in a window (`docs/editor-notes.md`).
- **Three source files were missing from `po/POTFILES`** (the disk banner's strings among them). A test now fails if a file that calls gettext is missing, and another fails if a source literal isn't in the pot.
- **The plan's tail was lost and restored.** Task 5's fix commit (493de53) dropped Task 6, Ben's checklist and the standard draft steps; 878c1fd put them back unchanged.
- **Close-out fix (aff4dcd).** Task 2's font-scale check looked for r1's sample lines and failed on the other fixtures ("body 0 → 0"); it now skips a note without them.

### Rulings
Every ruling is in spec §20 under "Decided while planning milestone 8"; Ben approved the drafted ones on 2026-12-07. He is most likely to notice:
- **Narrow windows:** separate sidebar and note pages below 600 sp; the backlinks sheet and the properties summary row below 500 sp. A summary date reads "Due 14 Nov" (G1). The breadcrumb is centred and keeps "Notes / Homelab" where it fits. libadwaita's own background and back chevron.
- **Focus:** the note body never takes the focus while its page is hidden. Esc from search, the tag filter or the quick switcher stays on the sidebar page. Each window keeps its own focus across 500 sp.
- **Preferences:** Editor Font is a row that opens GTK's font chooser, and a chosen face applies (with a Bold face, `**strong**` looks like the body). The font is the note's text only. Use Obsidian Property Types off uses `.burrow/types.json`. One Preferences dialog: Ctrl+, from another window brings its window forward.
- **Keyboard Shortcuts:** sentence-case titles with scope suffixes; Ctrl+G and Ctrl+Shift+G added to §14. Ctrl+? while it's shown presents it again.
- **Accessibility:** the editor's accessible text is option 1 for v1 (a known limit; Show Markdown Syntax gives consistent text). Menu items' empty names wait for Ben's Orca pass.
- **Copy:** typographic ’ everywhere; mockups, then the HIG, for casing.

### Final review (Task 6 Step 3)
- **Verdict:** ready to merge; no Critical or Important issues, 9 Minor.
- **Fixed (e5544ab, dedc772, e2f4f78, f72ca84):** focus kept per window across 500 sp, with a fallback when the dropped widget stays off screen; one Keyboard Shortcuts dialog; Ctrl+, brings Preferences forward; the closed-window check now closes a window that was compact, opened the sheet, Keyboard Shortcuts and Preferences; the font check builds no strings per allocation; the audit fails when it finds no note text; doc drift.
- **Left:** an invalid or newer `.burrow/settings.json` is replaced on the first change in Preferences (documented v1 behaviour).
- **Re-review:** no blocking findings. Its minors (Preferences really over the closing window, two-window checks that can fail, §20's wording on libadwaita's focus at 600 sp) are fixed in d83d981.

### Known limits
- **Screen readers:** the editor's word and character at the caret are read from the wrong place when markers are hidden; table cells, task states and images aren't in its text (§20). Menu items have empty accessible names over AT-SPI (GTK 4.24). A few libadwaita controls aren't Tab stops or are unnamed; the audit lists all 13 with their reasons.
- **Warnings:** the intermittent "snapshot GtkGizmo without a current allocation" (the note scroller's scrollbar) still shows; it predates milestone 8.
- **Not driven automatically** (on Ben's checklist): libspelling's suggestions on a right-click; Ctrl+, from a second window under Mutter's focus-stealing prevention; Orca itself.
- **Bench flake:** "keystrokes set no image placeholder icon" fails now and then, as before milestone 8; it passed in the final run.

### Final verification (d83d981)
- **Checks:** `cargo fmt --check`, clippy `-D warnings` and `cargo test --workspace` (1,198 tests) are clean.
- **Fidelity:** r1 422/0, spacing 367/0, home-server 398/0, eof-quote 336/0, eof-callout 342/0, long-5000 (release) 407/0.
- **Bench (release, long-5000):** 19 PASS. Keystroke median 7.5 ms, p95 9.3 ms; with find open p95 10.6 ms; in a code block p95 8.7 ms; open, first screen styled median 24.8 ms; no icon sets.
- **PERF-05:** 7 PASS (heading-phrase search median 21.7 ms; target 150 ms).
- **Leak probe:** 20 switches, 0 alive.
- **Layout probe:** 83 PASS / 0 FAIL.
- **Accessibility audit:** 0 FAIL in all three runs (13, 1 and 1 known limits).
- **pot:** 324 msgids; references regenerated.

### Ben's checklist (2026-12-08)
- **Found:** the quick switcher ran past the right edge of a narrow window. Its footer of key hints wanted 549 px on one line, which also caused the "AdwBottomSheet exceeds AdwBreakpointBin width" warnings at 360 px. The hints now wrap onto a second line (an `AdwWrapBox`); a wide window still shows them on one line, as C1. The layout probe gained "narrow: the quick switcher fits the window" (84/0; it fails on the old footer: 549 px in a 350 px window).
- Nothing else was reported.
