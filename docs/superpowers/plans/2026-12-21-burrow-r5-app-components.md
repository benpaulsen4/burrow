# Burrow R5: App structure and Relm4 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** close the fourteen R5 findings of the 2026-12-13 slop audit:
F02, F07, F08, F16, F18, F23, F32, F41, F42, F43, F61, F66, F76 and F86.
The changes:
- NoteWindow becomes a shell.
- The vault service is split by responsibility.
- The sidebar, the pane and the modal pickers own their state and talk
  through messages.
- Menus are declared.
- The small copies in the window are merged.

The same branch also carries R4's two follow-ups.

**Architecture:**
- **Shrink before splitting.**
  - Tasks 2 to 4 merge the small copies in `window/mod.rs` and declare
    the menus, so Task 10 splits less code.
  - Tasks 5 to 9 restructure the parts NoteWindow uses: the vault, the
    pane, the sidebar, the side lists and the pickers. Their interfaces are
    settled before the window is cut up.
- **Components where there are widgets, controllers where there aren't.**
  - A part that owns widgets is a Relm4 component (`#[relm4::component]`,
    `view!` for its static tree) with its own input and output messages:
    the side panel (search and tags), the sidebar, the quick switcher and
    the move dialog.
  - A flow with no widgets of its own (trash, moves and renames, history)
    is a controller struct in its own module. Each has its own message enum
    and its own tests, and NoteWindow forwards to it.
  - The aim is that each part can be read, and mostly tested, on its own.
- **The vault keeps one `Rc<RefCell<Inner>>`, but `Inner` holds owned
  sub-states** (Task 5). Each sub-state has its own methods, and `vault.rs`
  only coordinates them.

**Tech Stack:** Rust 2024, Relm4 (`component`, `factory`, `view!`,
`menu!`, `RelmAction`), GTK 4, libadwaita.

**Spec:** `docs/superpowers/specs/2026-12-13-burrow-rectification-design.md`
(§3 rules, §4 R5). Behaviour is defined by
`docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Each finding's
evidence is in `docs/superpowers/audit/2026-12-13-slop-audit.json`. Line
numbers there predate R3 and R4, so find each site by name.

**Roadmap and ledger:** `docs/superpowers/plans/2026-12-13-burrow-rectification.md`.

## Ben's decisions for R5 (2026-12-21)

Each goes in the v1 spec's §20 in the same commit as its code.

1. **R4's snippet rows stay as written** (Task 1). Snippets keep showing
   these as written:
   - note embeds
   - mid-line images
   - block references
   - ordered-list numbers
   - code lines

   Remove "awaiting Ben's confirmation" from that §20 bullet, and say Ben
   confirmed it on 2026-12-21.
2. **The tag filter cuts a long line around its tag** (Task 1). With no
   highlight, the 120-character cut centres on the first omitted tag, as
   R4's cut does around a highlight: the tag first, then a third of the
   room before it. This replaces "cut from its start". Update the §20
   bullet the same way.
3. **"Show in Files" fails the same way everywhere** (Task 2). Today the
   welcome window and the vault switcher only log a failure. They now
   show the window's toast, and a dismissed portal dialog stays silent. If
   one of those windows has no toast overlay, stop and report.

## Global Constraints

- **Plans name interfaces, tests and files, not code bodies** (rectification
  spec §3). Read the code around each change and match its idiom.
- **Behaviour is preserved.** The only user-visible changes are Ben's three
  decisions above. Any other change a user could see stops the task and
  goes to the controller. That includes focus order, keyboard shortcuts,
  toast copy and timing, which window opens what, and what the screen reader
  hears.
- **When copies disagree, choose explicitly.** Before merging copies, write
  a table of the cases where they differ, with a test per case showing
  which behaviour wins. Keep the behaviour users see today. If merging
  would change a visible result, stop and report. Put the table in the
  task's report.
- **Relm4 for static UI** (AGENTS.md): window shells, menus and status pages
  are declared with `#[relm4::component]` and `view!`, and menus with
  `menu!`. Hand-built GTK is only for dynamic parts (a widget per note, a
  list over a model). Layout, spacing and copy follow `design/mockups/`.
- **No coverage is lost.** A test that pinned moved code moves with it.
  Logic that moves out of a GTK closure into a named function or controller
  gets a unit test where it can run without GTK.
- **The fidelity, layout and accessibility checks must not drift.** Run the
  comparisons against the baselines recorded in Task 1:

  ```sh
  make container-fidelity
  tools/xvfb/fidelity-names.sh build > /tmp/after.txt
  diff build/r5-fidelity-baseline.txt /tmp/after.txt
  make container-layout        # 84 PASS, 0 FAIL
  tools/xvfb/a11y-audit.sh     # 0 FAIL; the LIMIT lines match build/r5-a11y-baseline.txt
  ```

  Every task that touches `crates/burrow/src/app` runs all three before its
  last commit. The diffs must be empty unless the task says otherwise.
- **Screenshots are evidence.** Tasks that touch a board (the sidebar, the
  menus, the pickers, the side lists) take Xvfb screenshots of it
  (`tools/xvfb/app.sh`) before and after, and look at them. Name the boards
  in the report.
- **Audit IDs go in commit messages only**, as `SA-<id>`, never in code.
- **Every commit passes:**
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `cargo clippy -p burrow --no-default-features --locked -- -D warnings`
  - `cargo test -p burrow-core --locked`

  Run `-p burrow` tests only through `make container-check`, and run it
  before every task's last commit.
- **Never run the app, `-p burrow` tests or `make check` on a desktop
  session.** Use the containers. Never amend, rebase or force-push commits
  that are already pushed.
- Rust edition 2024, `rust-version = "1.93"`.

## Order and parallelism

Ben wants light parallelism, "especially for these slower tasks". Each task
runs in its own worktree, and the controller merges branches into
`r5-app-components`. Waves are a floor: a task starts as soon as the files
it needs have landed.

| Wave | Tasks | Main files | Why they don't collide |
|---|---|---|---|
| A | 1, 2, 3, 5 | 1: core `snippet.rs`, §20. 2: `window/mod.rs` helpers, `app.rs`, `vault.rs`'s `RenameFailure`. 3: `editor/complete.rs`, a new `ui/` module, imports. 5: `vault.rs`, `vault/*`. | 2 and 5 meet only at `RenameFailure` in `vault.rs`; Task 5 leaves that type alone. |
| B | 4, 6, 7, 8, 9 | 4: menus. 6: `pane.rs`. 7: `search_view.rs`, `tag_view.rs`. 8: `sidebar.rs`. 9: `quick_switcher.rs`, `move_dialog.rs`. | Each touches `window/mod.rs` only at its own call sites. |
| C | 10 | `window/mod.rs` | It needs every part above. |
| D | 11 | Close-out. | |

---

### Task 1: R4 follow-ups and the baselines

**Findings:** none (Ben's R5 decisions 1 and 2).

**Files:**
- Modify: `crates/burrow-core/src/snippet.rs` (the no-highlight cut),
  `crates/burrow-core/src/tags.rs` (pass what the cut needs)
- Modify: `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` §20 (the
  R4 group's snippet bullets)
- Create: `build/r5-fidelity-baseline.txt` and `build/r5-a11y-baseline.txt`
  (not committed; `build/` is ignored)

**Interfaces:**
- `snippet::of_line` (or the tag filter's caller) takes an anchor for the
  cut when there is no mark: the start of the first `omit` range. Keep the
  public surface as small as possible. For example, add `anchor` to an
  existing options argument, or treat the first `omit` range as the anchor
  when `marks` is empty. Say which you chose in the report.

- [ ] **Step 1: Record the baselines** from `main` at the branch point:
  - `make container-fidelity`, then
    `tools/xvfb/fidelity-names.sh build > build/r5-fidelity-baseline.txt`
  - `tools/xvfb/a11y-audit.sh > build/r5-a11y-baseline.txt`
  - `make container-layout`, which must show 84 PASS
- [ ] **Step 2: Write the failing test.** A 400-character line with `#tag`
  near its end gives a tag-filter snippet that shows the words around
  `#tag`'s place, with "…" before them.
- [ ] **Step 3: Run it.** Expected: FAIL (the cut starts at the line's
  start).
- [ ] **Step 4: Implement it.** Update the existing "cut from the start"
  tests to the new rule, and update both §20 bullets (decisions 1 and 2).
- [ ] **Step 5: Verify.** Run the core tests, `make container-check` and
  the three comparisons. The diffs are empty.
- [ ] **Step 6: Commit.** `fix(core): the tag filter cuts a long line around its tag; R4's as-written snippet rows confirmed (SA-F04, NAV-06)`

### Task 2: NoteWindow's small copies

**Findings:** F16, F23, F61, F66, F76. Ben's decision 3.

**Files:**
- Modify: `crates/burrow/src/app/window/mod.rs`
- Modify: `crates/burrow/src/app/vault.rs` (`RenameFailure` and its
  `From` impls only)
- Modify: `crates/burrow/src/app/app.rs` (the app-level show-in-files)
- Modify: the welcome window and vault switcher, if decision 3 needs their
  toast overlays
- Modify: `po/burrow.pot`, if any string moves
- Modify: §20 (decision 3)

**Interfaces:**
- **F16.** One routing function replaces the four copies:
  `fn route(&self, path: &Path, new_window: bool) -> Route`, with
  `enum Route { Here, Owner(WinId), NewWindow }` or an equivalent shape.
  `open_result`, `follow_note`, `open_backlink` and `rename_note_row` call
  it, then send their own follow-up message. Today only `rename_note_row`
  filters `owner != self.id`, so write that row of the copies-disagree
  table first. Keep each caller's visible behaviour.
- **F23.** `RenameFailure` and its variant-for-variant mirror of
  `MoveError` go. The rename path returns
  `enum RenameOutcome { Moved(..), Failed(MoveFailure) }`, or wraps
  `MoveError` in one enum with a `Rename(RenameError)` case, so the window
  builds its text with `failure_text` without a lossy round trip. Every
  failure message stays word for word.
- **F61.** `fn try_show_step(&mut self, rel: &Path) -> Step` (the shared
  Gone/Skip/Shown closure) and `fn show_next_or_empty(&mut self)` (the
  shared "recent unopened, else empty state, and the narrow layout shows
  the sidebar" ending).
- **F66.** `fn behind_dialog(&self, root: &adw::ApplicationWindow) -> bool`
  and `fn toast_busy(&self)`. Every "Still updating links" toast in the app
  uses one constant or helper.
- **F76.** One launcher helper:
  `fn show_launched(launch: impl LaunchWith, parent, on_failure: impl Fn(String))`,
  or a closure-based shape. Drop the `LaunchWith` trait if a closure is
  enough. All three paths use it. A dismissed dialog is silent everywhere,
  and a failure gives the window's toast copy everywhere (decision 3).

- [ ] **Step 1: Write the copies-disagree tables** for F16 and F76.
- [ ] **Step 2: Write the failing tests:**
  - `route`, as a pure function over (shown path, owner of the path, this
    window's id, `new_window`) if you can extract it, for each table row
  - the app-level show-in-files failure toasts (decision 3), at whatever
    seam the welcome window's tests use; if there is none, a GTK-hub test
- [ ] **Step 3: Run them.** Expected: FAIL.
- [ ] **Step 4: Implement it, a finding at a time,** with a commit for each.
- [ ] **Step 5: Verify.** Run `make container-check`, the three
  comparisons, and screenshots of a failed Show in Files from the welcome
  window. A failure can be forced in the container, since it has no file
  manager.
- [ ] **Step 6: Final commit.** Use one commit per finding, for example
  `refactor(app): one open-routing rule for results, links, backlinks and renames (SA-F16, WIN-01)`.

### Task 3: Shared UI helpers

**Findings:** F86.

**Files:**
- Create: `crates/burrow/src/ui/mod.rs` and `crates/burrow/src/ui/suggest.rs`
  (or `ui/rows.rs`; one small module)
- Modify: `crates/burrow/src/editor/complete.rs` (`row_for`, `highlight`
  and `Entry` move out)
- Modify: `crates/burrow/src/app/window/backlinks.rs` (`snippet_attrs`,
  `chipped`, `chipped_all` and `CHIP_PAD` move out)
- Modify: the importers: `app/quick_switcher.rs`, `app/search_view.rs`,
  `properties/suggest.rs`, `properties/link_entry.rs`, and any others
  `rg` finds

**Interfaces:**
- Produces `crate::ui::suggest::{row_for, highlight, Entry}` and
  `crate::ui::snippet::{chipped, chipped_all, snippet_attrs}`, keeping
  today's names and signatures. No feature module imports another's row
  or highlight helper any more.

- [ ] **Step 1: Move the code, with its tests.** Nothing else changes.
- [ ] **Step 2: Verify.** Run `make container-check`, and the three
  comparisons, all empty.
- [ ] **Step 3: Commit.** `refactor(app): shared row and snippet helpers live in ui (SA-F86)`

### Task 4: Declared menus

**Findings:** F41.

**Files:**
- Modify: `crates/burrow/src/app/window/mod.rs` (`main_menu`)
- Modify: `crates/burrow/src/app/context_menu.rs` (`note_menu`,
  `folder_menu`, `root_menu`)
- Test: `context_menu.rs`'s tests, plus a test that the menus' items,
  sections, actions, targets and accel hints are unchanged

**Interfaces:**
- The main menu is declared with `relm4::menu!`. The context menus are
  declared with `menu!` too, with the item's path as each action's target.
- **Spike first.** Today's menus set a display-only `accel` attribute (for
  example Ctrl+/ on Insert…, which is the editor's own key and not an
  application accelerator). `menu!` may not be able to set it. If it can't:
  - declare the structure with `menu!`
  - add the attribute afterwards in one small named function, with a comment
    saying why
  - say so in the report

  If `menu!` can't express the targeted items, stop and report.

- [ ] **Step 1: Write the test that pins today's menus.** Walk each
  `gio::MenuModel` and compare its label, action, target and accel item by
  item, against a fixed table. This test passes before the change.
- [ ] **Step 2: Do the spike, then declare the menus.** The test still
  passes.
- [ ] **Step 3: Verify.** Run `make container-check`, the three
  comparisons, and screenshots of boards D1, D2, D4 and D5 before and after.
- [ ] **Step 4: Commit.** `refactor(app): the main and context menus are declared with menu! (SA-F41, NAV-02)`

### Task 5: The vault service split by responsibility

**Findings:** F02.

**Files:**
- Modify: `crates/burrow/src/app/vault.rs`
- Create, alongside the existing `vault/{effects,moving,properties,trashing}.rs`:
  - `vault/index_hub.rs`: the index and search worker state
  - `vault/windows.rs`: the window registry and claims
  - `vault/trash_state.rs`: the trash queue and the commit bookkeeping
  - `vault/move_state.rs`: move holds, the replay queue and rename
    generations

  If an existing module is the right home, fold the state into it instead.
- Test: the existing `vault` tests (`vault/test_support.rs`) must pass
  unchanged in what they assert

**Interfaces:**
- `Inner`'s ~50 fields become a handful of owned sub-states, each with its
  own `impl`:
  - `IndexHub`: `index`, `index_tx`, `index_started`, `search`,
    `index_reads`, `clock`, `reads_in_flight`, `catalog_gen`, `tags_list`,
    `tags_seen`, `restyle_pending`, `index_pending`, `index_touched`
  - `WindowRegistry`: `entries`, `windows`, `claims`, `next_id`,
    `quitting`, `departed`, `sidebars`
  - `TrashState`: `trash`, `trash_meta`, `committing`, `commit_seq`,
    `commit_win`, `commit_ids`, `undo_requested`
  - `MoveState`: `moving`, `queued`, `rename_gen`, `renames`

  The grouping above follows the field names. Read each field's uses
  before moving it, and put it where its uses are. Report any field that
  belongs elsewhere.
- `Vault`'s public API (its ~60 `pub fn`s) is unchanged, so no caller
  outside `app/vault*` changes.
- Sub-state methods take only what they need: `&mut self` on the
  sub-state, and other sub-states passed explicitly. They never take
  `&mut Inner`.
- Test-only fields move behind the injected seams R2 introduced. Leave no
  `#[cfg(test)]` fields in `Inner`.
- Target: `vault.rs` under about 1,200 non-test lines. Report the number.
- **Borrow order.** Any change to when a `RefCell` borrow is taken or
  released is a risk: a callback that re-enters the vault while a borrow
  is held panics at runtime. Keep every `borrow_mut()` scope the same
  length or shorter. List in the report any place where a scope changed.

- [ ] **Step 1: Map the fields** (the field, its readers, its writers and
  the sub-state it belongs to), in the report.
- [ ] **Step 2: Move one sub-state at a time,** with a commit each. Run the
  vault tests after each.
- [ ] **Step 3: Verify.** Run `make container-check`, the three comparisons
  and `index_bench` (unchanged).
- [ ] **Step 4: Commits,** for example
  `refactor(app): the vault's index state is its own IndexHub (SA-F02, VLT-07)`.

### Task 6: Pane

**Findings:** F32, F42.

**Files:**
- Modify: `crates/burrow/src/app/window/pane.rs`
- Modify: `crates/burrow/src/app/window/mod.rs` (`show()`, the one caller
  of `Pane::open`)

**Interfaces:**
- **One path.** `Pane` keeps a single `Rc<RefCell<PathBuf>>` for the note's
  vault-relative path, which the link resolvers share. `full()` derives the
  absolute path. `set_rel` updates that path and `NoteDoc`'s, and nothing
  else holds a copy.
- **One way to wire callbacks.** `Pane::open(vault, rel, raw, hooks: PaneHooks) -> io::Result<Pane>`.
  `PaneHooks` holds every callback the window gives a pane, whether passed
  at construction today (`on_edit`, `on_title`, `on_notice`, `on_toast`) or
  attached afterwards (`connect_follow`, `connect_tag`, `set_note_folder`,
  `connect_can_insert`). It may be a struct of boxed closures, or a
  `relm4::Sender<WinMsg>` plus the pane's serial, if every callback is a
  message. `show()` loses its `s, s2…s5` sender clones.
- **`open` split** into named steps that return parts, for example
  `build_body`, `wire_properties`, `wire_find`, `track_for_probe` and
  `start_load`. Each step is short enough to read on its own.

- [ ] **Step 1: Write the failing test** for the path rule. After
  `set_rel`, a link resolved from the pane uses the new folder. If no test
  covers this, write it at whatever seam the pane tests use.
- [ ] **Step 2: Implement.** Commit the path change, then the hooks, then
  the split.
- [ ] **Step 3: Verify.** Run `make container-check`, the three
  comparisons, and `make container-fidelity` in full: the pane is the
  editor's host.
- [ ] **Step 4: Commits,** for example `refactor(app): a pane keeps one path and takes one set of hooks (SA-F42, SA-F32, WIN-01)`.

### Task 7: One list page for search and tags

**Findings:** F18.

**Files:**
- Create: `crates/burrow/src/app/list_page.rs`
- Modify: `crates/burrow/src/app/search_view.rs`, `crates/burrow/src/app/tag_view.rs`

**Interfaces:**
- Produces a shared list-page helper, parameterised by the action prefix
  (`"search"`, `"tagfilter"`) and the row type. It provides:
  - the row click gesture
  - the `open` and `open-new` action registration
  - `selected`, `list_focused`, `show_rows` and `open`
  - `keep_selection`
  - the `Page` enum's shared part and its `name()`

  It may be a generic struct the two components hold, or a set of
  functions over a trait the row types implement. Either way, each view
  keeps its own Relm4 component and messages.
- The "Search Unavailable" page (R4) and "No Results" stay as they are.

- [ ] **Step 1: Write the copies-disagree table** between the two views.
- [ ] **Step 2: Extract the helper.** Each view's tests still pass, and
  shared behaviour gets tests in `list_page.rs`.
- [ ] **Step 3: Verify.** Run `make container-check`, the three
  comparisons, and screenshots of C2, C3, C4 and the Unavailable page.
- [ ] **Step 4: Commit.** `refactor(app): search and the tag filter share one list page (SA-F18, NAV-05, NAV-06)`

### Task 8: The sidebar as a component

**Findings:** F08, and F43's sidebar part.

**Files:**
- Modify: `crates/burrow/src/app/sidebar.rs`, split as it grows:
  - `sidebar/mod.rs`: the component
  - `sidebar/rows.rs`: the row factory, with setup, bind and unbind
  - `sidebar/dnd.rs`: the drag-and-drop controller
  - `sidebar/menus.rs`: the context-menu controller
  - `sidebar/tree.rs`: `TreeStore` and `SidebarItem`
  - `sidebar/tags.rs`: the Tags section
- Modify: `crates/burrow/src/app/window/mod.rs` (the sidebar's creation and
  its events)

**Interfaces:**
- `Sidebar` becomes a Relm4 component. Its input messages are the window's
  calls today (select, expand, rename row, show tags, and so on), and its
  output is today's `SidebarEvent`. Its static shell (the overlay, the
  scroller, the empty state and the root drop target) is declared with
  `view!`. The list's rows stay hand-built: they are dynamic.
- Bound rows are keyed by the row object (`SidebarItem`, or a weak ref to
  it), not by `li.as_ptr() as usize`.
- The row factory, the drag-and-drop controller and the context-menu
  controller are named types or functions, each with its own state struct,
  instead of closures capturing shared `Rc<RefCell<…>>` maps. Pure parts
  get unit tests: drop-target rules (`can_drop` is already pure), which row
  a key acts on, and what the menu offers.
- `TreeStore` keeps its API, since the vault's sidebars use it.

- [ ] **Step 1: Record the sidebar's behaviour,** if the fidelity harness
  doesn't already cover it. Check the R2 harness kit's sidebar checks
  first. Cover:
  - click, double-click and middle-click on a row
  - keys (Enter, F2, Delete, the arrows)
  - drag and drop between folders
  - the context menus
  - the empty state
  - rename in place

  Every check passes before the change.
- [ ] **Step 2: Restructure, a piece at a time,** with a commit each: tree
  and tags, the row factory, DnD, menus, then the component shell.
- [ ] **Step 3: Verify.** Run `make container-check`, the three
  comparisons, and screenshots of A1, A2, D1, D2, D5, E5 and G3 before and
  after.
- [ ] **Step 4: Commits,** for example `refactor(app): the sidebar's row factory is a named type keyed by row (SA-F08)`.

### Task 9: One pattern for modal pickers

**Findings:** F43's pickers part.

**Files:**
- Modify: `crates/burrow/src/app/quick_switcher.rs`, `crates/burrow/src/app/move_dialog.rs`
- Modify: `crates/burrow/src/app/window/mod.rs` (their call sites:
  `QuickSwitcher`, `QuickChoice`, `QuickClosed` and the move dialog's
  present)

**Interfaces:**
- Both pickers become Relm4 components with `view!` trees, input messages
  and an output message, for example `Chosen(..)` and `Closed`. They lose
  their `Rc` structs with `RefCell` fields. The window holds a
  `Controller` while one is up, and drops it on `Closed`.
- The pure parts stay pure and keep their tests: `results`, `named_note`,
  `create_target`, `targets` and `matches`.

- [ ] **Step 1: Check the harness coverage** of both pickers: open, type,
  arrows, Enter, Shift+Enter, Esc, and create a note from the switcher. Add
  checks for any that are missing. All pass first.
- [ ] **Step 2: Convert the quick switcher, then the move dialog,** with a
  commit each.
- [ ] **Step 3: Verify.** Run `make container-check`, the three
  comparisons, and screenshots of C1 and of the move dialog.
- [ ] **Step 4: Commits,** for example `refactor(app): the quick switcher is a Relm4 component (SA-F43, NAV-04)`.

### Task 10: NoteWindow as a shell

**Findings:** F07.

**Files:**
- Modify: `crates/burrow/src/app/window/mod.rs`
- Create:
  - `window/side.rs`: a Relm4 component that owns the side panel's state
    (the search and tag views, `side`, the generations, the query, the tag
    name and the reveal state)
  - `window/trash.rs`: the trash controller
  - `window/moves.rs`: moves, renames and new folders
  - `window/history.rs`: back, forward and the "nothing left to show"
    fallback
  - `window/layout.rs`: the breakpoints and focus repair, if they're still
    large after the moves

**Interfaces:**
- `WinMsg`'s 75 variants are grouped. Each feature has its own message
  enum (`SideMsg`, `TrashMsg`, `MoveMsg`, `HistoryMsg`), and `WinMsg`
  carries one variant per feature that wraps it, such as `WinMsg::Trash(TrashMsg)`.
  The vault and other windows still send `WinMsg`. Any variant the vault
  sends keeps its meaning, so `vault.rs` changes only by wrapping.
- Each controller is a struct with `fn update(&mut self, msg, ctx: &mut WinCtx) -> Vec<Effect>`,
  or an equivalent shape, that can be tested without GTK where its logic
  allows. `WinCtx` gives it what it needs from the window: the vault, the
  shown pane, toasts. Logic that moves out of `NoteWindow` methods gets
  unit tests at that seam.
- Target: `window/mod.rs` under about 1,200 non-test lines, with
  `NoteWindow`'s `update` under about 120 lines. Report the numbers.
- Behaviour is preserved word for word: toasts, focus, which window opens
  what, and undo.

- [ ] **Step 1: Write the map:** each `WinMsg` variant, the feature it
  belongs to, and the fields it reads and writes. It goes in the report.
- [ ] **Step 2: Move one feature at a time,** with a commit each: history,
  trash, moves, then the side panel. Run `make container-check` after
  each.
- [ ] **Step 3: Verify.** Run `make container-check`, the three
  comparisons, `make container-fidelity` in full, and screenshots of A1,
  C2, C3, E2, E3 and G4.
- [ ] **Step 4: Commits,** for example `refactor(app): trash and undo are the window's TrashFlow (SA-F07)`.

### Task 11: Close-out

- [ ] **Step 1: Run every check.**
  - `make container-check`
  - `make container-fidelity`, plus the comparison against the Task 1
    baseline: only the differences the tasks listed
  - `make container-layout` and `tools/xvfb/a11y-audit.sh`, against the
    baselines
  - `index_bench`

  Push, and confirm CI is green.
- [ ] **Step 2: Tick the R5 findings** in the rectification ledger, and this
  plan's steps.
- [ ] **Step 3: Write As built.** Cover the copies-disagree tables, the
  line counts before and after for `window/mod.rs`, `vault.rs`,
  `sidebar.rs` and `pane.rs`, and Ben's three decisions.
- [ ] **Step 4: Tell Ben what to look at.**
  - Decisions 2 and 3 are user-visible.
  - Everything else should look and feel the same, so give him a short
    checklist for what an agent can't judge: drag and drop feel, focus
    after closing a picker, and Orca in the sidebar.
