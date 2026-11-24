# Burrow Milestone 6: Finding Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Find notes and text: the quick switcher (Ctrl+O), full-text search in the sidebar with matches highlighted in the opened note, the Tags section and tag filter with tag clicks in notes and properties, and find in note (Ctrl+F).

**Architecture:**
- **burrow-core gains the pure parts, test-first:**
  - `search`: a `Corpus` of every note's text (with a folded copy), `Query` (words and quoted phrases, case- and accent-folded substring matching), `Results` grouped by note with snippets, and `matches_in` for one note's highlights.
  - `tags::tag_lines` and `Index::notes_with_tag` for the tag filter.
  - The PERF-05 search timings join `examples/index_bench.rs`.
- **burrow:**
  - A search service owns the `Corpus` on a worker thread, filled by its own read at vault open and fed every index change; windows ask through `Vault::search` / `Vault::tagged` and get `WinMsg::Found`, with stale generations dropped.
  - The sidebar becomes a stack: the tree with the Tags section, the search page (C2, C4), and the tag filter (C3).
  - The editor gains a match layer (a G1/G2-safe deco) shared by sidebar search highlights and find in note; the properties block can highlight a row.
  - The quick switcher is an `adw::Dialog` reusing the link popup's ranking (aliases included) and its row look.
  - Find in note is a `GtkSearchBar` over a `GtkSourceSearchContext` (after the G2 audit), drawn with Burrow's match layer.

**Tech Stack:** Rust 2024, Relm4 0.11 (`libadwaita`, `gnome_49`), gtk4-rs 0.11, libadwaita-rs 0.9, sourceview5 0.11 (`v5_22`), comrak 0.59, saphyr =0.3.4, gettext-rs 0.8. GNOME 51 runtime (GTK 4.24, libadwaita 1.10, GtkSourceView 5.22).

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Read these first:
- §9: NAV-01, NAV-04, NAV-05, NAV-06
- §6: ED-10, ED-21, §6.1 (G1, G2, G10, G11), §6.2 PERF-05
- §8: LINK-04; §7: PROP-02 (tags chips)
- §14 (shortcuts), §15 (copy)
- §20, especially "Decided while planning milestone 6".

**Roadmap:** `docs/superpowers/plans/2026-11-08-burrow-v1.md`, milestone 6. Boards C1–C4, and A1 for the Tags section.

## Global Constraints

The constraints are in `.superpowers/sdd/2026-11-24-burrow-m6-finding/global-constraints.md`, and every task is bound by them. In short:
- Milestone 5's constraints still hold: versions, files on disk are the truth, buffer integrity, GTK safety (G1, G2, G3, G11), no colour literals, §15 copy through gettext, `view!` for static UI, re-entrancy, and the Xvfb-only GUI.
- Search and tag lookups over the vault never block the main thread.
- Match highlights are Burrow's own deco layer, never GtkSourceView's scheme styles (the editor has no style scheme).
- Controls for later milestones stay out: Insert…, Preferences, Keyboard Shortcuts (M8), the callout picker (M7), the backlinks sheet, the properties summary row and the narrow search layout (M8).

## Execution order and parallelism

| Stage | Tasks | How |
|---|---|---|
| A | 1, 2, 4 | In parallel, each in its own worktree off `m6-draft`, then merged. |
| B | 3, 5, 6, 7 | In order on `m6-draft`. |
| C | 8 | The close-out, on `m6-finding` after Ben approves the plan. |

Each task is drafted by building it for real, test-first, then writing its section from the verified code; each is reviewed before the next starts.

## Tasks

The sections below replace these draft briefs once each task is built (the briefs are in the workspace, `task-N-brief.md`):

1. Full-text search in burrow-core (NAV-05, PERF-05)
2. Tag lookups in burrow-core (NAV-06, LINK-04)
3. The search service on a worker thread (NAV-05, NAV-06, PERF-05)
4. The quick switcher (NAV-04, C1)
5. Search in the sidebar, and matches highlighted in the note (NAV-05, C2, C4)
6. The Tags section, the tag filter and tag clicks (NAV-01, NAV-06, ED-10, C3)
7. Find in note (ED-21, after the G2 audit)
8. Close out milestone 6

### Task 8: Close out milestone 6

- [ ] **Step 1: Merge.** Merge `m6-draft` into `m6-finding` once Ben has approved this plan.
- [ ] **Step 2: Verify.** `cargo test --workspace`, clippy and fmt; fidelity r1, spacing, home-server and long-5000 (release) at 0 FAIL; the bench; PERF-05 indexing and search (`cargo run --release -p burrow-core --example index_bench`); the leak probe; the pot.
- [ ] **Step 3: Final review** of the whole branch on the most capable model; one fix round, one scoped re-review.
- [ ] **Step 4: As built.** Append an "As built" section to this plan.
- [ ] **Step 5: Ben's checklist.** Hand it to Ben, in fish. Anything he reports is fixed or logged before the merge.

**Ben's checklist (exit: search a large vault, and use the switcher with only the keyboard):**
1. Quick switcher: Ctrl+O, recents on an empty query, fuzzy titles and aliases, Enter, Shift+Enter, Ctrl+Enter to create, Esc; keyboard only; compare with C1, light and dark.
2. Search: Ctrl+Shift+F, words, a "quoted phrase", accents, a front-matter value, opening results (highlights, scroll, the property row), editing clears highlights, Esc; compare with C2 and C4.
3. A large vault: the fixture vault (`cargo run --release -p burrow-core --example fixtures -- $HOME/burrow-fixtures`), searching while it opens and once ready; typing speed in the entry.
4. Tags: the Tags section, the tag filter (C3), body tag clicks, property tag chips, nested tags, Back and Esc.
5. Find in note: Ctrl+F, Enter/Shift+Enter, matches inside bold and link targets, front-matter matches, Esc.
6. Feel: dark mode across everything new, focus after each close, screen reader names if you use Orca.
