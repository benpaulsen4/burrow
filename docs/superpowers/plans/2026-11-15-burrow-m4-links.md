# Burrow Milestone 4: Links Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Obsidian-grade linking:
- links resolve, are styled as resolved or unresolved, and open on click
- wikilink autocomplete and backlinks
- renaming, moving and deleting notes and folders keeps every link right, with Undo.

**Architecture:**
- **burrow-core gains the pure parts, test-first:**
  - link resolution and the link writing rule (`links`)
  - the rewrite engine for renames and moves, with its inverse for Undo (`links::rewrite`)
  - the vault index (`index`): titles, headings, links, unresolved links, tags, aliases and image files, built off the main thread
  - atomic multi-file writes and the delayed-trash queue (`fs::batch`, `trash`)
  - a fuzzy matcher (`fuzzy`).
- **burrow:**
  - The `Vault` service gains an index: built on a worker thread at startup, then kept current from the watcher and Burrow's own writes.
  - The editor resolves links and images through it.
  - Autocomplete is a Burrow-owned `GtkPopover` (§6.1 G2).
  - Backlinks get a header button and popover.
  - Rename, move and delete go through one vault operation that rewrites links atomically and offers Undo.
  - The sidebar gains the context menus, drag and drop, folder rename, New Folder and Move To….

**Tech Stack:** Rust 2024, Relm4 0.11 (`libadwaita`, `gnome_49`), gtk4-rs 0.11, libadwaita-rs 0.9, sourceview5 0.11 (`v5_22`), comrak 0.59, notify 8.2.2, notify-debouncer-full 0.7.0, serde, serde_json, gettext-rs 0.8. A YAML reader for `aliases` and `tags` is chosen in Task 3. GNOME 51 runtime (GTK 4.24, libadwaita 1.10, GtkSourceView 5.22).

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Read these first:
- §5: NOTE-03, and NOTE-05 to NOTE-07
- §6: ED-10, ED-11, ED-16 and §6.1
- §8, all of it
- §9: NAV-01 to NAV-03
- §11, §15, §16, §17
- §20.

**Roadmap:** `docs/superpowers/plans/2026-11-08-burrow-v1.md`, milestone 4. This plan expands that outline. It also takes milestone 2's "wide real images at narrow width" item (Task 6).

## Global Constraints

The constraints are in `.superpowers/sdd/2026-11-15-burrow-m4-links/global-constraints.md`, and every task is bound by them. In short:
- Milestone 3's constraints still hold: versions, files on disk are the truth, buffer integrity, GTK safety (G1, G2, G3, G11), no colour literals, §15 copy through gettext, and the Xvfb-only GUI.
- Static UI is declared with Relm4's `view!`.
- Controls for later milestones stay out until they're built:
  - the Tags section and tag clicks (C3): M6
  - the callout type picker: M7
  - the backlinks bottom sheet (G5): M8.

## Execution order and parallelism

| Stage | Tasks | How |
|---|---|---|
| A1 | 1, 4 | In parallel, each in its own worktree off `m4-draft`. |
| A2 | 2, 3 | In parallel, after Task 1 merges, because both use its `Catalog`. |
| B | 5 → 6 → 7 → 8 → 9 → 10 | One at a time on `m4-draft`. |
| C | 11 | Last. |

## How this plan is built, and how it executes

The plan is built the same way as milestone 3's:
1. Drafter-implementers build each task for real on `m4-draft`.
2. A separate agent reviews each task once, and its findings are fixed.
3. The drafter writes the task's section from the verified code, and that section replaces the "Draft brief" below.

Ben approves the assembled plan. Then execution merges `m4-draft` into `m4-links` and does Task 11.

## File structure

| File | Responsibility | Task |
|---|---|---|
| `crates/burrow-core/src/links/mod.rs` | `Catalog`: LINK-01, LINK-02 and ED-11 resolution, the LINK-06 writing rule, heading matching | 1 |
| `crates/burrow-core/src/links/rewrite.rs` | Rename and move rewriting, and its inverse for Undo (NOTE-05, NOTE-06) | 2 |
| `crates/burrow-core/src/index/mod.rs`, `index/front.rs` | `Index`: per-note info, backlinks, unresolved links, tags, aliases (VLT-07, LINK-03 to LINK-05) | 3 |
| `crates/burrow-core/src/fixture.rs`, `examples/fixture_vault.rs` | The 5,000-note PERF-05 fixture vault | 3 |
| `crates/burrow-core/src/fs.rs` (`batch`) | Atomic multi-file write, rename and rollback (NOTE-05) | 4 |
| `crates/burrow-core/src/trash.rs` | The delayed-trash queue (NOTE-07) | 4 |
| `crates/burrow-core/src/fuzzy.rs` | Fuzzy matching and scoring (ED-16; reused by M6) | 7 |
| `crates/burrow/src/app/vault.rs`, `app/index.rs` | The index service, the worker thread, and the rename, move and delete operations | 5, 9, 10 |
| `crates/burrow/src/editor/*` | Link styling, clicks, Alt+Enter, image resolution | 6 |
| `crates/burrow/src/app/window/autocomplete.rs` | The wikilink popover (B3) | 7 |
| `crates/burrow/src/app/window/backlinks.rs` | The backlinks button and popover (B4) | 8 |
| `crates/burrow/src/app/sidebar.rs`, `app/sidebar/*.rs` | Drag and drop, the folder popovers, context menus | 9, 10 |
| `crates/burrow/src/app/move_dialog.rs` | Move To… | 9 |

---

### Task 0: Plan, decisions and branch (controller)

- [x] **Step 1:** Branch `m4-links` off `main` (0b1719b).
- [x] **Step 2:** Add Ben's answers of 2026-11-15 to spec §20:
  - folder rename and New Folder use a popover on the row
  - Move To… is a filterable folder list
  - the Tags section moves to M6
  - M4 is drafted from code, with the core tasks in parallel.
- [x] **Step 3:** Write the briefs, global constraints and drafter instructions in the workspace, and create `m4-draft`.

### Task 1: Link resolution and the writing rule (LINK-01, LINK-02, LINK-06, ED-11 paths)

**Draft brief:** `.superpowers/sdd/2026-11-15-burrow-m4-links/task-1-brief.md`.

### Task 2: Rename and move rewriting (NOTE-05, NOTE-06)

**Draft brief:** `task-2-brief.md`.

### Task 3: The vault index and the PERF-05 fixture (VLT-07, LINK-03, LINK-04, LINK-05, PERF-05)

**Draft brief:** `task-3-brief.md`.

### Task 4: Atomic batch writes and the delayed trash (NOTE-05 atomicity, NOTE-07)

**Draft brief:** `task-4-brief.md`.

### Task 5: The index in the app (VLT-07, LINK-05, NOTE-03)

**Draft brief:** `task-5-brief.md`.

### Task 6: Links and images in the editor (ED-10, ED-11)

**Draft brief:** `task-6-brief.md`.

### Task 7: Wikilink autocomplete (ED-16)

**Draft brief:** `task-7-brief.md`.

### Task 8: Backlinks (LINK-03)

**Draft brief:** `task-8-brief.md`.

### Task 9: Rename and move with rewriting (NOTE-04, NOTE-05, NOTE-06, NAV-02 Copy Link)

**Draft brief:** `task-9-brief.md`.

### Task 10: Delete and the context menus (NOTE-07, NAV-02, NAV-03)

**Draft brief:** `task-10-brief.md`.

### Task 11: Close out milestone 4

- [ ] **Step 1: Merge.** With Ben's approval of this plan, merge `m4-draft` into `m4-links`.
- [ ] **Step 2: Full verification.** Run:
  - fmt, clippy and the tests
  - the fixtures and fidelity on r1, spacing, home-server and long-5000
  - the bench, including PERF-05 on the fixture vault
  - the pot.
- [ ] **Step 3: Final review.** A whole-branch review on the most capable model, followed by one fix dispatch, one scoped re-review, and adjudication.
- [ ] **Step 4: As built.** Ticks, rulings, deferrals and known limits.
- [ ] **Step 5: Ben's checklist.** It's written once Tasks 5 to 10 have landed, and must cover the roadmap's exit list:
  - a copy of a real Obsidian vault
  - renaming and moving notes and folders that have many links
  - undoing those renames and moves
  - deleting, and undoing the delete.
