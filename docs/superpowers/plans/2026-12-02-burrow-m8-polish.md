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
  - At 500 sp: backlinks in an `AdwBottomSheet` (LINK-03, G5) and the properties block as a summary row that expands when tapped (PROP-01, G1).
  - Minimum size 360 × 360.
  - "Narrow side windows must feel complete, not cramped."
- **Ben, 2026-12-02:** separate pages, as drawn, not a floating sidebar.
- **Ben's M3 feedback:**
  - The sidebar collapses on its own.
  - Opening it never widens the window.
  - At the minimum width the sidebar no longer takes two thirds of the window.
- **Search and tag filter narrow (G4).**
- **The breadcrumb's narrow behaviour (WIN-02):** check it, and finish it if it isn't done.
- **§6.1 G12:** the window can still shrink back after a wide note.

**Files (expected):**
- `crates/burrow/src/app/window/mod.rs`: breakpoints, the back button, F9.
- `crates/burrow/src/app/window/backlinks.rs`: popover or bottom sheet.
- `crates/burrow/src/note_header.rs` and `crates/burrow/src/properties/mod.rs`: the summary row (its text built in burrow-core, test-first).
- `crates/burrow/src/style.css`
- New fidelity checks in `crates/burrow/src/dev/`: the layout at 360/480/700/1000 px, the page shown after picking a note, F9 in both modes, the minimum size, the sheet, the summary row.

**Planning rulings (§20, "Decided while planning milestone 8"):**
- **Narrow pages:**
  - Below 600 sp, picking a note in the tree, the switcher, search or a link shows the note page.
  - The note header's back arrow and Alt+Left at the top of history show the sidebar page. Alt+Left elsewhere is history, as now.
  - F9 switches between the two pages.
  - A window opened narrow shows the note page when a note is open, otherwise the sidebar page.
- **Crossing the breakpoint** keeps the wide choice: a sidebar hidden with F9 at a wide size is still hidden after narrowing and widening again. `sidebar_shown` in `.burrow` window state stays the wide choice.
- **Summary row:** PROP-01's text, up to three non-empty values joined by " · ", then a chevron (G1). Tapping it opens the full block in place, and it stays open for that note until the window is wide again or another note opens.

**Draft steps:** follow the standard steps below.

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

**Files:**
- Create `crates/burrow/src/app/shortcuts.rs`: `sections()` (the table of every shortcut, by section: General, Notes, Editing, Tables, Sidebar), `present(parent)` (builds `adw::ShortcutsDialog` / `ShortcutsSection` / `ShortcutsItem` from it) and the guard tests. libadwaita-rs 0.9 exposes all three types, so no `.ui` string is needed. The dialog is built in code, not `view!`, because its rows are data shared with the guard tests (one row per key), not static layout.
- Modify `crates/burrow/src/app/app.rs`: the window accelerators move out of `run()` into `pub(super) const ACCELS` (so the test can read them) and gain `("win.shortcuts", &["<Control>question"])`.
- Modify `crates/burrow/src/app/window/mod.rs`: the `win.shortcuts` action (opens the dialog over the window) and one menu item, **Keyboard Shortcuts**, in the last section before About.
- Modify `crates/burrow/src/app/mod.rs`, `po/POTFILES`, `po/burrow.pot`.

**Interfaces other tasks rely on:**
- `shortcuts::sections()` (returns `Section { id, title, entries }`, each `Entry { title, accel, scope }`): a new shortcut anywhere must be added here. The Preferences row (`<Control>comma`) is already listed; Task 2 adds its Preferences menu item and `app.preferences` with `<Control>comma` to `ACCELS` at merge, and the guard then checks it.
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
