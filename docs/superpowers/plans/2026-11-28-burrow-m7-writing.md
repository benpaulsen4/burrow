# Burrow Milestone 7: Writing Helpers Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Helpers for writing Markdown: the insert menu (`/`, Ctrl+/, Insert…), tables with keyboard helpers, callouts with the type picker, list and quote continuation, formatting shortcuts and URL paste, pasted and dropped images and files, spell check, and code block highlighting.

**Architecture:** to be filled in from the drafted tasks.

**Tech Stack:** Rust 2024, Relm4 0.11 (`libadwaita`, `gnome_49`), gtk4-rs 0.11, libadwaita-rs 0.9, sourceview5 0.11 (`v5_22`), comrak 0.59, saphyr =0.3.4, gettext-rs 0.8, libspelling 0.4. GNOME 51 runtime (GTK 4.24, libadwaita 1.10, GtkSourceView 5.22).

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Read these first:
- §6: ED-12 to ED-15, ED-17, ED-18, ED-20, ED-22, ED-23; §6.1 (G1, G2, G11); §6.2 PERF-01
- §5: FILE-01, FILE-03
- §14 (shortcuts), §15 (copy)
- §20, especially "Decided while planning milestone 7".

**Roadmap:** `docs/superpowers/plans/2026-11-08-burrow-v1.md`, milestone 7. Boards B5, B6 and B7; R1 and R2 for code blocks.

## Global Constraints

The constraints are in `.superpowers/sdd/2026-11-28-burrow-m7-writing/global-constraints.md`, and every task is bound by them. In short:
- Milestone 6's constraints still hold: versions, files on disk are the truth, buffer integrity, GTK safety (G1, G2, G3, G11), no colour literals, §15 copy through gettext, `view!` for static UI, re-entrancy, and the Xvfb-only GUI.
- Every helper edit is one undo step, and helpers never change text they aren't about (FILE-03).
- Editor helper keys are handled in the capture phase, after the link popup and find take theirs; keys a helper doesn't use fall through.
- libspelling is a new system dependency (the Xvfb container now, the Flatpak in milestone 9).
- Controls for later milestones stay out: Preferences (with the spell-check switch and the attachments folder field) and Keyboard Shortcuts (M8).

## Execution order and parallelism

| Stage | Tasks | How |
|---|---|---|
| A | 5, 6, 7 | In parallel, each in its own worktree off `m7-draft`, then merged. |
| B | 4, 2, 3, 1 | In order on `m7-draft`: the key helpers first, then tables and callouts, and the insert menu last, since it inserts their blocks. |
| C | 8 | The close-out, on `m7-writing` after Ben approves the plan. |

Each task is drafted by building it for real, test-first, on `m7-draft`, then writing its section from the verified code; each is reviewed, and its fixes are folded into its section.

## Tasks

### Task 1: The insert menu
Draft brief: `.superpowers/sdd/2026-11-28-burrow-m7-writing/task-1-brief.md`.

### Task 2: Tables: insertion and keyboard helpers
Draft brief: `task-2-brief.md`.

### Task 3: Callout insertion and the type picker
Draft brief: `task-3-brief.md`.

### Task 4: Lists, quotes, formatting shortcuts and URL paste
Draft brief: `task-4-brief.md`.

### Task 5: Pasted and dropped images and files
Draft brief: `task-5-brief.md`.

### Task 6: Spell check
Draft brief: `task-6-brief.md`.

### Task 7: Code block highlighting
Draft brief: `task-7-brief.md`.

### Task 8: Close out milestone 7

- [ ] **Step 1: Merge.** Merge `m7-draft` into `m7-writing` once Ben has approved this plan.
- [ ] **Step 2: Verify.** `cargo test --workspace`, clippy and fmt; fidelity r1, spacing, home-server (`docs/spike/home-server.md`) and long-5000 (release) at 0 FAIL; the bench; PERF-05 (`cargo run --release -p burrow-core --example index_bench`); the leak probe; the pot.
- [ ] **Step 3: Final review** of the whole branch on the most capable model; one fix round, one scoped re-review.
- [ ] **Step 4: As built.** Append an "As built" section to this plan.
- [ ] **Step 5: Ben's checklist.** Hand it to Ben, in fish. Anything he reports is fixed or logged before the merge.

**Ben's checklist (exit: build a note using only the insert menu, paste screenshots into a note inside a folder, check spelling suggestions):**
1. Insert menu: `/` on an empty line, Ctrl+/, Insert…; filter (`/warn`); every item; Esc; keyboard only; compare with B5, light and dark.
2. Tables: insert, Tab, Shift+Tab, Enter, Ctrl+Shift+Enter, Esc; re-alignment only after an edit; compare with B6.
3. Callouts: insert, the picker, Esc keeps Note, reopening from the icon; compare with B7.
4. Lists and quotes: Enter continuing and ending, Tab/Shift+Tab, task lists; formatting keys with and without a selection; Ctrl+K; pasting a URL over text.
5. Images and files: paste a screenshot into a note inside a folder; drop images and a PDF from Files; drop a file already in the vault; undo.
6. Spell check: underlines only in prose, suggestions, Add to Dictionary, switching language.
7. Code blocks: highlighting in a few languages, light and dark.
8. Feel: undo after each helper, dark mode across everything new.
