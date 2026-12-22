# Burrow R6: Editor and properties structure Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** close the last nine findings of the 2026-12-13 slop audit:

| Finding | Area |
|---|---|
| F10 | LiveEditor split |
| F20 | `markdown::parse`'s `visit()` |
| F25 | one wikilink controller |
| F36 | the large properties files |
| F39 | keys, preedit, list stepping |
| F40 | `edit.rs` |
| F82 | debounce |
| F88 | token tags |
| F89 | stale `Set` edits |

It also adds R3's parked chips-row test. This is the last milestone of the
rectification sweep.

**Architecture:**
- **Core first, as pure moves.** `edit.rs` and `parse.rs` are split by
  concern without changing behaviour (Tasks 1 and 2). They run in parallel
  with the small editor and properties tasks.
- **One input vocabulary.** Task 4 adds `crate::ui::keys`: what a key means
  (Enter, Up, Down, keypad included) and one preedit tracker per widget.
  Every popup and entry uses them, and every list steps the same way, by
  Ben's rule.
- **One wikilink controller.** Task 5 factors the editor's completion
  controller over a small text-and-cursor trait, implemented for
  `TextBuffer` and `Entry`. The property link entry uses it instead of its
  copy.
- **LiveEditor by concern** (Task 7). The constructor becomes per-concern
  `install_*` functions, and the restyle and spacing engine and the
  front-matter guard leave `editor/mod.rs`.

**Tech Stack:** Rust 2024, comrak, Relm4/GTK 4, GtkSourceView 5.

**Spec:** `docs/superpowers/specs/2026-12-13-burrow-rectification-design.md`
(§3 rules, §4 R6). Behaviour is defined by
`docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Each finding's
evidence is in `docs/superpowers/audit/2026-12-13-slop-audit.json`. Line
numbers there predate R3–R5, so find each site by name.

**Roadmap and ledger:** `docs/superpowers/plans/2026-12-13-burrow-rectification.md`.

## Ben's decisions for R6 (2026-12-22)

Each goes in the v1 spec's §20, in a new group
`**Decided for the rectification sweep (R6, 2026-12-22):**`, in the same
commit as its code.

1. **Up and Down wrap in every list** (Task 4). That covers:
   - wikilink completion
   - the Insert menu
   - the callout picker
   - the property link entry and the property suggestions
   - the quick switcher and Move To…
   - spell suggestions, if they step

   Property suggestions still start with nothing selected: Down selects the
   top row, Up the bottom row, and from there they wrap. This replaces
   §20's "Up from the top clears the selection".
2. **Typing `]` steps over only the `]]` Burrow inserted** (Task 5): the
   editor's rule, now in the property link entry too. A `]` typed before
   brackets the user wrote is inserted.
3. **A text property's edit is refused when its value changed meanwhile**
   (Task 6). Today a text field that kept typed text across a change on
   disk overwrites the newer value. It is now refused like a list edit,
   with "This property has changed, so the edit wasn’t made", and the field
   shows the newer value.
4. **R5's Preferences toast is confirmed.** Remove "awaiting his
   confirmation" from that §20 bullet (Task 6, as a docs line).

F39's keypad backfill is a defect fix, not a decision: keypad Enter does
whatever Enter does in every handler, as it already does in the handlers
written from M6 on.

## Global Constraints

- **Plans name interfaces, tests and files, not code bodies** (rectification
  spec §3). Read the code around each change and match its idiom.
- **Behaviour is preserved.** The only user-visible changes are Ben's
  decisions and F39's keypad backfill. Any other change a user could see
  stops the task and goes to the controller. That includes keys, focus,
  caret position, undo steps, what is revealed, timings and what the
  screen reader hears.
- **Before touching the editor**, read `docs/spike/FINDINGS.md`,
  `docs/editor-notes.md` and spec §6.1 (AGENTS.md). The GTK sharp edges
  they work around stay worked around.
- **When copies disagree, choose explicitly.** Before merging copies, write
  a table of the cases where they differ, with a test per case showing
  which behaviour wins. Keep the behaviour users see today unless a
  decision says otherwise. If a visible change has no decision behind it,
  stop and report. The table goes in the report.
- **Relm4 for static UI** (AGENTS.md), and layout follows `design/mockups/`.
- **No coverage is lost.** A test that pinned moved code moves with it.
- **Checks against the baselines recorded in Task 1:**

  ```sh
  make container-fidelity
  tools/xvfb/fidelity-names.sh build > /tmp/after.txt
  diff build/r6-fidelity-baseline.txt /tmp/after.txt
  make container-layout     # 145 PASS, 0 FAIL at the branch point
  make container-a11y       # 0 FAIL; LIMIT lines = build/r6-container-a11y-baseline.txt
  ```

  Editor changes need the full fidelity run (AGENTS.md). Every task that
  touches `crates/burrow` runs `make container-check`, the layout probe and
  `make container-a11y` before its last commit. The diffs must be empty
  unless the task names its new checks.
- **Your own Xvfb container.** Run `tools/xvfb/*` with
  `BURROW_XVFB_CONTAINER=burrow-xvfb-r6t<N>`. `common.sh` refuses a
  container made from another checkout. Remove yours when you're done.
- **Performance:** Tasks 2 and 7 run the release bench (`index_bench`, and
  the editor's long-5000 timings in the fidelity log) before and after, and
  report both. A slowdown over 10% stops the task.
- **Audit IDs go in commit messages only**, as `SA-<id>`, never in code.
- **Every commit passes** `cargo fmt --all --check`, both clippy runs (with
  and without default features) and `cargo test -p burrow-core --locked`.
  Run `-p burrow` tests only through `make container-check`.
- **Never run the app or `-p burrow` tests on a desktop session.** Never
  amend, rebase or force-push pushed commits.
- Rust edition 2024, `rust-version = "1.93"`.

## Order and parallelism

Each task runs in its own worktree, and the controller merges branches into
`r6-editor-structure`. A task starts as soon as what it needs has landed.

| Wave | Tasks | Main files |
|---|---|---|
| A | 1, 2, 3, 6 | 1: `burrow-core/src/edit.rs`. 2: `burrow-core/src/markdown/parse.rs`. 3: `editor/highlight.rs`, `editor/find.rs`. 6: `properties/{mod,date,chips,editors}.rs`. |
| B | 4 | Every popup and entry's key handling, and a new `ui/keys.rs`. |
| C | 5, 7 | 5: `editor/complete.rs`, `properties/link_entry.rs`. 7: `editor/mod.rs`, `editor/restyle.rs`. |
| D | 8 | Close-out. |

---

### Task 1: `edit.rs` by concern (and the baselines)

**Findings:** F40.

**Files:**
- Move: `crates/burrow-core/src/edit.rs` → `crates/burrow-core/src/edit/mod.rs`
  (keeping `Splice`, `prefix` and the shared types), plus
  `edit/{enter,lists,format,paste,place}.rs`
- Move: the inline tests go with the code they test, or into an
  `edit/tests.rs` per module if that's the crate's idiom
- Create: `build/r6-fidelity-baseline.txt` and
  `build/r6-container-a11y-baseline.txt` (not committed)

**Interfaces:**
- The public API of `burrow_core::edit` is unchanged, through re-exports
  from `edit/mod.rs`. No caller changes.

- [x] **Step 1: Record the baselines** on the branch point:
  - `make container-fidelity`, then
    `tools/xvfb/fidelity-names.sh build > build/r6-fidelity-baseline.txt`
  - `make container-a11y`, then
    `grep -E '^A11Y: LIMIT' build/a11y.log | sort > build/r6-container-a11y-baseline.txt`
  - `make container-layout`, which must show 145 PASS

  As soon as they're written, copy them to the controller's checkout:
  `/home/ben/.t3/worktrees/burrow/b2c3a4e2-a19014cff55933e5/build/`.
- [x] **Step 2: Move the code.** It's a pure move, with each item's doc
  comment kept with it.
- [x] **Step 3: Verify.** The core test count is unchanged, and fmt and
  clippy are clean.
- [x] **Step 4: Commit.** `refactor(core): edit split by concern (SA-F40, ED-06, ED-07)`

### Task 2: `visit()` by node kind

**Findings:** F20.

**Files:**
- Modify: `crates/burrow-core/src/markdown/parse.rs`. Split into
  `markdown/parse/{mod,blocks,inline,links,tables}.rs` (or similar) if it
  grows.

**Interfaces:**
- `visit()`'s match arms become per-kind functions (`heading`,
  `code_block`, `quote`, `wikilink`, `image`, `item`, `table` and so on).
  Each takes a small context struct holding what the arms share (the
  model being built, the source, the cell and standalone flags, the marker
  list). `visit()` becomes the dispatch.
- `markdown::parse`'s output is byte-for-byte the same.

- [x] **Step 1: Pin it, if it isn't pinned already.** A test parses every
  fixture (`build/fixtures/*.md`, `docs/spike/home-server.md` and the core
  test corpus) and compares the `Model` with one saved before the change.
  If the existing tests already do this, say which.
- [x] **Step 2: Split one arm group at a time.**
- [x] **Step 3: Verify.** Run the core tests and `index_bench` before and
  after. The editor's `long-5000` fidelity timings are unchanged within
  10%.
- [x] **Step 4: Commit.** `refactor(core): the parser's visit is a dispatch over one function per node kind (SA-F20, ED-02)`

### Task 3: Highlight and find helpers

**Findings:** F82, F88.

**Files:**
- Modify: `crates/burrow/src/editor/highlight.rs`, `crates/burrow/src/editor/find.rs`
- Create: a small `Debounce` helper in the editor, or in `crate::ui` if the
  app uses one too

**Interfaces:**
- **F88:** one `apply_tokens(s, e, clip_lo, clip_hi, lang)`, called by both
  `highlight_edited` and `highlight_block`.
- **F82:** `Debounce` holds a `glib::SourceId`, cancels it on re-arm and
  runs once. Find and highlighting both use it. Highlighting's generation
  ticket goes, unless it guards something besides the timer: check first,
  and say what it guards in the report.

- [x] **Step 1: Do it.** Run the full fidelity run and compare the names.
  The code-block highlighting checks must pass, as must the find checks.
- [x] **Step 2: Commit.** `refactor(editor): one token-tag routine and one debounce (SA-F88, SA-F82, ED-17, ED-21)`

### Task 4: One key vocabulary, one preedit tracker, wrapping lists

**Findings:** F39. Ben's decision 1.

**Files:**
- Create: `crates/burrow/src/ui/keys.rs`
- Modify every handler that reads Enter, Up or Down, or tracks preedit,
  in the app and the editor. `rg 'Key::Return|Key::Up|Key::Down|preedit'`
  finds them. Today they include:
  - `editor/complete.rs`, `editor/insert_menu.rs`, `editor/callout.rs`,
    `editor/mod.rs` (Ctrl+Enter's task toggle, and the preedit cell)
  - `properties/link_entry.rs`, `properties/chips.rs`,
    `properties/suggest.rs`
  - `app/quick_switcher.rs`, `app/move_dialog.rs`, `app/list_page.rs`,
    `editor/spell.rs`
- Modify: §20 (decision 1)

**Interfaces:**
- `ui::keys::Nav::of(key, mods) -> Option<Nav>`, where
  `enum Nav { Enter, Up, Down, … }`, treats `Return`, `KP_Enter` and
  `ISO_Enter` as Enter, and the keypad arrows as arrows.
- `ui::keys::step(current: Option<usize>, by: i32, count: usize) -> Option<usize>`
  wraps. With nothing selected, Down gives the first row and Up the last.
- `ui::keys::Preedit` is one tracker per widget. It connects to a
  `TextView` or an `Entry`'s preedit signals and answers `composing()`.
  It replaces the four `Cell`s, including the two on one chip entry.
  Handlers that check preedit before acting on Enter, Up or Down all ask
  it.

- [x] **Step 1: Write the table** of every handler: the keys it reads,
  whether it wraps or stops, and how it tracks preedit.
- [x] **Step 2: Write the failing tests:**
  - `Nav::of` for each Enter keysym
  - `step` wrapping both ways, and from nothing selected
  - the property suggestions' Up from the top (decision 1)
  - the quick switcher and Move To… wrapping, in the layout probe
  - keypad Enter in a handler that ignores it today, by fidelity or
    layout-probe check: the wikilink popup, Ctrl+keypad Enter's task
    toggle, and chip Enter
- [x] **Step 3: Run them.** Expected: FAIL.
- [x] **Step 4: Implement it,** a handler group at a time, and add §20
  decision 1.
- [x] **Step 5: Verify.** Run `make container-check`, the full fidelity
  run (only Task 4's new checks may differ), the layout probe and
  `make container-a11y`.
- [x] **Step 6: Commits,** for example `fix(app): keypad Enter acts as Enter, and every list wraps (SA-F39, ED-16, NAV-04)`.

### Task 5: One wikilink controller

**Findings:** F25. Ben's decision 2.

**Files:**
- Modify: `crates/burrow/src/editor/complete.rs` (the controller becomes
  generic)
- Modify: `crates/burrow/src/properties/link_entry.rs` (its copy goes)
- Modify: §20 (decision 2)

**Interfaces:**
- `trait LinkText` (or similar) is the text-and-cursor surface the
  controller needs: text around the cursor, insert, delete, the cursor
  position, a mark for inserted `]]`, and the popup anchor. It is
  implemented for the editor's `TextBuffer`/`TextView` and for a
  `gtk::Entry`.
- The controller covers:
  - `open_brackets`
  - backspace pairs
  - waiting
  - `selected_target`, `choose`, `tab`, `pipe`, `hash`
  - Up, Down, Enter and Tab handling, through `ui::keys` from Task 4

  It is written once, over the trait.
- The `]` rule is the editor's: it steps over only the `]]` the controller
  inserted (decision 2).

- [x] **Step 1: Write the copies-disagree table** between the two
  controllers. The `]` rule is one known row, and there may be others.
- [x] **Step 2: Write the failing test** for decision 2 in the property
  link entry: a `]` typed before user-written `]]` is inserted.
- [x] **Step 3: Implement it.** Run the editor's completion checks
  (fidelity) and the property link entry's tests.
- [x] **Step 4: Verify.** Run the full fidelity run, `make container-check`,
  the layout probe and a11y, and look at screenshots of B3 and the
  property link popover.
- [x] **Step 5: Commit.** `refactor(app): the property link entry uses the editor's wikilink controller (SA-F25, ED-16, PROP-04)`

### Task 6: Properties by concern; stale `Set` edits refused

**Findings:** F36, F89. Ben's decisions 3 and 4. R3's parked chips-row
test.

**Files:**
- Split `crates/burrow/src/properties/mod.rs` into:
  - `properties/edit.rs`: `PropEdit`, `splice_for` and `refusal_text`
  - `properties/summary.rs`: the narrow-window summary
  - the block, which stays in `mod.rs`
- Split `crates/burrow/src/properties/date.rs` into:
  - `properties/date/locale.rs`: locale formatting, the glibc FFI and
    GSettings
  - the picker widget, in `date/mod.rs`
- Modify: `crates/burrow/src/properties/chips.rs`. `ChipField::connect`
  becomes named handler functions.
- Modify: `crates/burrow/src/properties/editors.rs` and `mod.rs` (F89)
- Modify: §20 (decisions 3 and 4)

**Interfaces:**
- **F89.** `PropEdit::Set` gains `base: Option<Value>` (or the raw text):
  the value the field started from. The edit is refused with
  `Refusal::Stale` when the note's value has changed since, as `SetList`
  is, and the field then shows the newer value (decision 3).
- **The parked test.** A GTK-hub test checks that a typed digit-only tag
  marks the chip entry invalid. The R3 rule is the message "A tag needs at
  least one letter".

- [x] **Step 1: Write the failing tests:**
  - F89: a text field whose value changes on disk while it holds typed
    text; on commit, the edit is refused and the newer value stays
  - the parked chips-row test
- [x] **Step 2: Run them.** Expected: F89 fails. The chips test may pass,
  since it pins existing behaviour; say so.
- [x] **Step 3: Implement F89, then the splits,** with a commit each. The
  splits are pure moves.
- [x] **Step 4: Verify.** Run `make container-check`, the full fidelity run
  (the properties block is in the editor's header), the layout probe,
  a11y, and screenshots of B1 and B2.
- [x] **Step 5: Commits,** for example `fix(properties): a text edit made against a changed value is refused (SA-F89, PROP-03)`.

### Task 7: LiveEditor by concern

**Findings:** F10.

**Files:**
- Modify: `crates/burrow/src/editor/mod.rs`
- Modify or create:
  - `editor/restyle.rs` (all of the restyle)
  - `editor/spacing.rs` (the vertical-space algebra, G11/G14)
  - `editor/front_guard.rs` (the front-matter guard, ED-05)
  - `editor/clipboard.rs`, if it's large enough
- Read first: `docs/spike/FINDINGS.md`, `docs/editor-notes.md`, spec §6.1

**Interfaces:**
- `LiveEditor::new` becomes a sequence of `install_*` functions, one per
  concern (keys, clipboard, reveal, restyle, spacing, front-matter guard,
  find, spell, overlays), as `complete` and `attach` already are. Each
  takes what it needs from `Inner`.
- `Inner`'s fields are grouped into small per-concern structs where they
  belong together. A field that every concern uses stays in `Inner`.
- `LiveEditor`'s public API is unchanged.
- Target: `editor/mod.rs` under about 1,000 non-test lines. Report the
  number.
- **Borrow and signal order.** GTK runs handlers in connection order. Keep
  the order in which signals are connected exactly as it is, and the
  order of every `borrow`/`borrow_mut` within a handler. List any change.

- [x] **Step 1: Write the map:** each signal handler `new` connects, in
  order, and the `Inner` fields it uses.
- [x] **Step 2: Move one concern at a time,** with a commit each. Run the
  full fidelity run after the restyle and spacing moves.
- [x] **Step 3: Verify.** Run the full fidelity run and compare the names,
  plus the `long-5000` timings before and after (within 10%),
  `make container-check`, the layout probe and a11y.
- [x] **Step 4: Commits,** for example `refactor(editor): the restyle and spacing engine leave mod.rs (SA-F10, ED-02, ED-08)`.

### Task 8: Close-out (and the sweep's)

- [x] **Step 1: Run every check.**
  - `make container-check`
  - the full fidelity run, plus the names comparison against the Task 1
    baseline: only the differences the tasks listed
  - the layout probe and `make container-a11y`, against the baselines
  - `index_bench`

  Push, and confirm CI is green.
- [x] **Step 2: Tick the R6 findings** in the rectification ledger, and this
  plan's steps.
- [x] **Step 3: Write As built** for R6. Then add a short "Sweep done"
  section to the roadmap: every finding fixed or waived, and what's left
  for Ben to check by hand across R1–R6.
- [x] **Step 4: Tell Ben what to look at.**
  - Decisions 1 to 3 are visible, as is the keypad Enter backfill.
  - Give him a checklist for what an agent can't judge: IME composing in
    the editor, the chips and the link entry; wrap feel; Orca.

## As built

R6 landed on `r6-editor-structure` on 2026-12-22. All nine R6 findings are
fixed, and R3's parked chips-row test is in.

Every task passed a task review. Tasks 2 and 5 needed a fix first:
- **Task 2:** the new pin test wasn't gated on the `fixture` feature. The
  controller fixed it.
- **Task 5:** one fix round. A selection ending at the inserted `]]` lost
  its mark.

The whole branch passed a final review. Its fixes were docs only.

**How it ran.**
- Tasks 1, 2, 3 and 6 ran in parallel.
- Task 4 ran once Task 6 had merged.
- Tasks 5 and 7 started from Task 4's commit while it was still in review.

Every merge was clean.

**What changed:**
- **`edit.rs`** became `edit/{mod,enter,lists,format,paste,place}.rs`, a pure
  move.
- **The parser.** `visit()` is now a dispatch over one function per node
  kind, with a context struct. A new `tests/parse_pin.rs` pins the whole
  `Model` (a hash) for every fixture and an edge-case note. Any intended
  parser change has to update its fingerprints.
- **Highlighting.** One `apply_tokens` and `clear_tokens`. `ui::debounce::Debounce`
  serves find and highlighting, and highlighting's generation ticket is
  gone.
- **Properties.**
  - `mod.rs` was split into `edit.rs` and `summary.rs`, and `date.rs` into
    `date/{mod,locale}.rs`.
  - `ChipField::connect` became named handler functions.
  - Stale text edits are refused (decision 3).
- **Keys.** `ui::keys::{Nav, step, Preedit}`: every Enter key acts as Enter,
  every list wraps (decision 1), and each widget has one preedit tracker.
- **One wikilink controller.** `Links` is generic over `LinkText`, for the
  editor's buffer and for an `Entry`. The `]` rule is the editor's
  (decision 2).
- **LiveEditor.** `editor/mod.rs` went from 2,384 to 676 lines.
  - `new` is a sequence of `install_*` calls.
  - The restyle engine is in `restyle.rs` (now 1,479 lines), the spacing
    algebra in `spacing.rs`, and the front-matter guard in its own module.
  - `Inner`'s fields are grouped by concern.

**Ben's decisions** (§20, R6 group):
1. Every list wraps.
2. The editor's `]` rule.
3. Stale text edits are refused.
4. R5's Preferences toast is confirmed.

The Enter backfill is recorded there as a defect fix.

**Rulings** (★ = for Ben to confirm):
- ★ **Enter after any refused edit, not only a stale one, shows the newer
  value** if the note's value changed meanwhile. §20 marks it as awaiting
  Ben.
- **Ruling 3.** Add Property's name suggestions wrap too. Decision 1 covers
  it.
- **Ruling 4.** Ctrl+Enter and Alt+Enter still act during IME composition,
  as before.
- **Ruling 6.** Move To…'s list moves by its search entry's GTK key bindings,
  so the keypad arrows there do what GTK does, as before.
- **Ruling 2.** One Task 6 timing question was accepted unverified: when the
  field restore runs relative to the buffer change. It can't lose data.
- **Rulings 1 and 5** were process: running without a fidelity run on a pure
  core move, and starting tasks early.

**Found and fixed:**
- **Task 5's lost mark.** A selection ending at the inserted `]]` dropped its
  mark. A fidelity check now covers that key sequence.
- **`parse_pin` failed to compile without default features.** It is now
  gated on `fixture`, like the other fixture tests.
- **The "Show Markdown Syntax in the text keeps its first line in view"
  flake.** It failed under load in R5 (`r1`) and again at R6's close-out
  (`spacing`). In both, the check's own precondition failed: the first scroll
  to line 120 landed near line 47 on GTK's estimated line heights. The
  switch itself always kept the line in place. The check now scrolls again
  until line 120 is in view. 3 of 3 runs of each fixture pass.

**Records for the reviewers:**
- The undo/redo handlers now connect after the focus controller and
  `watch_popovers`. Nothing else connects to undo or redo, so the order
  handlers run in is unchanged.
- `Debounce` has no direct unit test: glib timers can't run in the test
  binary. The fidelity checks that wait on it cover it.
- **Bisect hazard:** 0adc55c fails one test on its own, and 5c2ccc6 fixes
  it.
- After a forward Delete of the closer's first `]`, the editor still steps
  over the rest, while the property entry inserts. This predates R6 and is
  untested.

**Checks (859d6e6, then the flake fix):**
- `container-check` passes.
- **Fidelity:** 0 FAIL once the flake is fixed. The names diff against the
  Task 1 baseline only adds checks: Task 4's four and Task 5's two on each
  fixture.
- **Layout probe:** 146 PASS / 0 FAIL, up from 145 with Task 4's check.
- **Accessibility:** 0 FAIL, with the LIMIT lines identical to the baseline.
- **`index_bench`:** build 163–167 ms, corpus fill 72–73 ms, common-word
  search 30 ms.

**For Ben, by hand:**
- IME composing (Fcitx or IBus) in the editor, the tag chips and the property
  link entry: Enter, Up and Down must go to the input method while
  composing.
- Wrap feel in every list. In the quick switcher and Move To…, Up with
  nothing selected now goes to the last row.
- Add Property's name suggestions wrapping (Ruling 3).
- The physical keypad arrows in Move To… (Ruling 6).
- A property refused after a change on disk: the toast, and the field
  showing the newer value. Also Enter after another kind of refusal (★).
- Orca on the property link entry's popover.
