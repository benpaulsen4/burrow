# Burrow rectification sweep: design

**Status:** approved by Ben, 2026-12-13.
**Baseline:** the slop audit of `main` at 9bea0eb, kept in
`docs/superpowers/audit/2026-12-13-slop-audit.json` (the rendered report sits
beside it). Finding IDs below (`D1`–`D11` defects, `F01`–`F91` slop) are that
report's IDs.
**v1 spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. It stays
the source of truth for behaviour; this document only says how the code is
reorganised and which defects are fixed.

## 1. Why

v1 is complete and the core holds up, but the audit found that the code was
written one plan task at a time, and each implementer pasted its own copy of
the helpers it needed. The result:

- **Duplicated rules that have drifted.** Line breaks, list markers, table
  rows, image extensions, dates, case folding and tag splitting are each
  implemented in 2–7 places. Most confirmed defects sit on those seams.
- **Two parallel pipelines** for the index and search, each with its own note
  reader and snippet code.
- **God components.** NoteWindow, the vault service, LiveEditor,
  `Sidebar::new` and `fidelity.rs` hold most of the app's complexity. Relm4 is
  used for the window shells, but most stateful UI (Sidebar, Pane, the
  properties block, LiveEditor) lives outside its model and update loop.
- **A blind spot in CI.** Tests run as root, so every permission-failure test
  of the riskiest data paths skips silently.
- **The dev harness ships in the release binary.**

## 2. Goal and definition of done

Every audit finding ends **fixed** or **waived with a one-line reason**. The
ledger is the roadmap's checklist
(`docs/superpowers/plans/2026-12-13-burrow-rectification.md`). There is no
score target and no re-audit requirement.

A finding that turns out to be wrong during implementation is waived with the
evidence, not forced.

## 3. Rules for every milestone

- **Behaviour is preserved.** The only user-visible changes are the defect
  fixes and the decisions in §5. Anything else that would change what the
  user sees stops the work and goes to Ben.
- **Defect fixes start with a failing test.** Refactors keep
  `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, and the
  full fidelity and benchmark set green. A refactor may merge or move tests,
  but never drop coverage.
- **Audit IDs go in commit messages and plans, never in code.** Example:
  `refactor(core): one line-break rule (SA-F09, ED-04)`. Requirement IDs stay
  in comments where they explain why code is shaped the way it is. Review-round
  and plan-task references are not written into code at all.
- **Plans name interfaces, tests and files, not full code bodies.** Each task
  gives the signatures, the behaviour, the tests that pin it and the files it
  touches. Complete code is fine only for a test the plan expects to fail
  first. (Full code in plans is what let each implementer paste a private copy
  of every helper.)
- **Before adding a helper, search for one.** If a task needs a rule that
  already exists, it calls that rule. If two copies exist, the task merges them
  rather than adding a third.
- **Process as for M1–M9.** A branch per milestone off `main`, a detailed plan
  written at the start of each milestone, subagent-driven execution with the
  lighter process for small items, and Ben's checklist at the end. Ben merges.

## 4. Milestones

They run in this order. R1 and R2 strengthen the safety net before the
structural work in R5 and R6 relies on it.

### R1 · Quick wins and isolated defects (`r1-quick-wins`)

- **CI runs tests as a non-root user,** and a test that can't run in its
  environment fails loudly instead of returning a pass (F12).
- **A `dev` Cargo feature** gates `mod dev`, the editor and app methods only
  the harness calls, the `BURROW_*` environment hooks and the core fixture
  generator (F26, F45, F75). Without the feature, `burrow --help` and
  `--version` reach GApplication's normal handling (D8). `make check`, CI
  fidelity and the Xvfb scripts build with the feature on.
- **Deletions:** stale bench branches, M2 header-spike flags and superseded
  Xvfb scripts (F64, F70, F71), and all process residue and stale scaffolding
  in theme T7 (F15, F29, F52, F55, F60, F62, F65, F69, F73, F74, F81).
  F49 (code embedded in the old plans) is waived: the plans are history, and
  §3 changes the practice.
- **Isolated defects:**
  - D2: Add property stores the vault-wide type only after the add succeeds.
  - D3: image textures are invalidated when vault files change.
  - D4: the parser uses the vault's image-extension list, so `.bmp` embeds
    render.
  - D9: middle-click on a sidebar tree row opens the note in a new window.
  - D10: temporary-file names cannot collide with crash leftovers. Leftovers
    are not swept: after a crash mid-batch, a hidden `.burrow-…tmp` backup
    can be the only copy of a note, so deleting them could lose data.
  - D11: the quick switcher strips `.md` in any case.
  - F84: the date picker's fallback and hand-declared FFI are replaced.
  - F87: trashing a folder no longer counts files on the main thread.
- **D5 (dotted wikilinks):** kept as intended (§5). A test pins the rule.

### R2 · Safety net (`r2-safety-net`)

- **One harness kit:** shared setup, condition waits instead of fixed sleeps,
  one PASS/FAIL reporter and one widget walker (F01, F27, F38, F72).
- **Checks that judge:** the AT-SPI text screen asserts its counts, and the
  layout probe can fail a run and joins CI (F37, F47). Checks that don't
  depend on the fixture run once (F46).
- **`fidelity.rs` split** into per-feature modules (F11).
- **Tests:**
  - shared vault fixtures (F28)
  - `#[cfg(test)]` forks in the vault service replaced by injected seams
    (F33)
  - typed assertions for window messages (F48)
  - the source-grepping lint test and the watcher mega-test rewritten (F85,
    F90)
  - trivial duplicate tests pruned (F91)

### R3 · One rule per concept in core (`r3-core-rules`)

- **Theme T1.** `burrow-core` owns one function for each of these:
  - line breaks (F09)
  - list and task markers (F19)
  - table rows, which fixes D6
  - callout headers (F59)
  - percent-decoding (F24)
  - YAML dates (F03)
  - the YAML line-break set (F57)
  - front-matter reading (F31)
  - case folding (F30)
  - tag splitting, which fixes D7
  - key validation (F68)
  - splice shapes (F79)
  - tab-stop columns (F53)

  The editor, properties and app call these functions instead of their own
  copies. Marker-tag rules, embed scanning and pure text logic move out of
  the GUI crate where they belong in core (F34, F44, F83).
- **D1:** no tags inside HTML blocks, inline HTML or HTML comments (§5).
- **Theme T8:** the small helper copies are merged (F14, F17, F22, F35, F54,
  F56, F58, F63, F67, F78).

### R4 · One note pipeline (`r4-note-pipeline`)

- One note reader with one rule for NUL bytes and size (F05).
- The index and search share one builder, including rename, scoping by folder
  and titles (F06, F21).
- One snippet routine whose output carries structured spans, so the app stops
  re-trimming and re-stripping Markdown (F04, F13).
- Search workers get the parser's stack size, and a failed search fill shows
  a failure state instead of "no results" (F51, F77).
- `search.rs` split by concern, and the remaining small path helpers merged
  (F50, F80).

### R5 · App structure and Relm4 (`r5-app-components`)

- NoteWindow becomes a shell with child components for search, tags, trash,
  moves and history (F07).
- The vault service is split by responsibility (F02).
- Sidebar, Pane, the quick switcher and the move dialog become Relm4
  components that own their state and talk through messages (F08, F32, F42,
  F43).
- The main menu and context menus are declared with `menu!` (F41).
- One open-routing function (F16), and a shared base for SearchView and
  TagView (F18).
- The rest of T4's app findings: F23, F61, F66, F76 and F86.

### R6 · Editor and properties structure (`r6-editor-structure`)

- LiveEditor split by concern (F10).
- `markdown::parse`'s `visit()`, `edit.rs` and the large properties files
  split (F20, F36, F40).
- The property link entry reuses the editor's completion controller (F25).
- Fixes from later milestones backfilled to earlier sites: ISO_Enter, IME
  preedit tracking and list stepping (F39).
- F82, F88 and F89.

## 5. Decisions (Ben, 2026-12-13)

Each is recorded in the v1 spec's §20 in the same commit as its code.

- **Dotted wikilinks (D5).** The heuristic stays: anything after the last dot
  that is 1–5 letters or digits with at least one letter counts as a file
  extension. So `[[2026.Q1]]` gets "Couldn't find". This is intended.
- **No tags inside HTML (D1).** `#word` inside HTML blocks, inline HTML or HTML
  comments is not a tag, in the same way that links there are not links.
- **A `dev` Cargo feature gates the harness.** Release and Flatpak builds leave
  it off. `make check`, CI and the Xvfb scripts turn it on.
- **Plans name interfaces, not code bodies,** from R1 on (§3).

## 6. Out of scope

- New features, and any behaviour change beyond §4's defects and §5.
- Rewriting the old milestone plans.
- A re-audit (Ben may run one, but it is not a gate).
