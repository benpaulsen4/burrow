# Burrow R2: Safety net Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** close the 14 R2 findings of the 2026-12-13 slop audit, so the
fidelity harness and the unit tests can be trusted before R5 and R6
restructure the app:
- one harness kit
- checks that can fail
- `fidelity.rs` split by feature
- shared vault fixtures
- injected seams instead of `cfg(test)` forks
- typed message assertions

**Architecture:**
- **The fidelity harness gets one kit.** `crates/burrow/src/dev/harness.rs`
  holds what every feature module re-implements today:
  - loading a note at a cursor
  - selection and undo helpers
  - typing
  - the change-counting guard
  - main-loop pumping
  - condition waits
  - one `Report`
  - one widget walker and step runner
- **`fidelity.rs` becomes a module per feature** under `dev/fidelity/`.
  `run()` becomes a table that reloads the note in one place and runs the
  fixture-independent feature checks only on the reference note.
- **The vault service takes an injected `Effects`** (trash, delete, timers,
  spawning). Production passes the GIO implementation, and tests pass a fake
  driven on a real `glib::MainContext`. So the unit tests run the same
  commit paths users do.
- **Each change preserves coverage.** A baseline of every fidelity check
  name is recorded first, and every later task proves the same names still
  pass. The one intended difference: fixture-independent checks now run
  only on `r1.md`.

**Tech Stack:** Rust 2024, Relm4/GTK 4, GtkSourceView 5, glib main loop,
Python (AT-SPI audit), GNU make, Podman/Docker, GitHub Actions.

**Spec:** `docs/superpowers/specs/2026-12-13-burrow-rectification-design.md`
(§3 rules, §4 R2). Behaviour is defined by
`docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§17 testing, §6.1
GTK constraints). Each finding's evidence is in
`docs/superpowers/audit/2026-12-13-slop-audit.json`: pull the IDs you need
with `python3 -c` rather than reading the whole file.

**Roadmap and ledger:** `docs/superpowers/plans/2026-12-13-burrow-rectification.md`.
**R1 as built** (what this builds on): `docs/superpowers/plans/2026-12-13-burrow-r1-quick-wins.md`, "As built".

## Global Constraints

- **Plans name interfaces, tests and files, not code bodies** (rectification
  spec §3). Read the code around each change and match its idiom.
- **Behaviour is preserved.** R2 changes tests and the dev harness only,
  plus the vault service's injected seam (Task 9), which must not change
  anything a user sees. Anything that would stops the task and goes to Ben.
- **No coverage is lost.** Fidelity check names are compared against the
  Task 1 baseline after every harness task (see Task 1). A unit test may be
  merged, split or moved, but the behaviour it pinned stays pinned. Deleting
  a test is allowed only where this plan names it (Task 12).
- **Audit IDs go in commit messages only**, as `SA-<id>`, never in code.
  Requirement IDs stay where they explain why.
- **Before adding a helper, search for one** (`grep -rn` across `crates/`).
- **Every commit passes:**
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `cargo clippy -p burrow --no-default-features --locked -- -D warnings`
  - `cargo test -p burrow-core --locked`

  GTK tests (`-p burrow`) run only through `make container-check`. Harness
  tasks also run `make container-fidelity`.
- **Never run the app, `-p burrow` tests or `make check` on a desktop
  session.** Use the containers (`make container-check`,
  `make container-fidelity`, `tools/xvfb/`). Look at screenshots you take.
- **The `dev` feature stays the gate.** Harness code lives under
  `crates/burrow/src/dev/` (compiled only with `dev`). Product code may not
  depend on it.
- Rust edition 2024, `rust-version = "1.93"`.

---

## File Structure

| File | Change | Responsibility |
|---|---|---|
| `crates/burrow/src/dev/harness.rs` | create | the shared kit: `Report`, `pump`, `wait_for`, `settle`/`settle_quietly`, `fresh`/`fresh_selected`, `selection`, `undo`, `type_text`, `Changes`, widget walker (`all`, `find`), `StepQueue` |
| `crates/burrow/src/dev/fidelity/mod.rs` | create (from `fidelity.rs`) | the `run()` table, and the reload between checks |
| `crates/burrow/src/dev/fidelity/<feature>.rs` | create | one file per feature group moved out of `fidelity.rs` (Task 5 lists them) |
| `crates/burrow/src/dev/{callout,tables,insert_menu,writing,code,popovers,attach,spell,prefs}.rs` | modify | use the kit and delete their copies |
| `crates/burrow/src/dev/{layout,a11y,bench,nav}.rs` | modify | use the kit's `Report`, walker and step runner; layout exits non-zero on a FAIL |
| `tools/xvfb/a11y-audit.py` | modify | the editor-text screen fails on leaked markers |
| `Makefile`, `.github/workflows/ci.yml` | modify | `container-layout` and `container-a11y` targets, run in CI |
| `crates/burrow/src/app/vault/effects.rs` | create | `Effects` trait, `GioEffects`, `#[cfg(test)] FakeEffects` |
| `crates/burrow/src/app/vault.rs`, `vault/{trashing,moving}.rs` | modify | use `Effects`; the `cfg(test)` forks go |
| `crates/burrow/src/app/vault/test_support.rs` | create (`#[cfg(test)]`) | `vault_of`, `write`, recorded `WinMsg`s |
| `crates/burrow-core/tests/watch.rs` | modify | one test per scenario |
| `crates/burrow-core/examples/watch_bench.rs` | create | the latency and start-cost measurements |
| `crates/burrow/src/popover_anchor.rs`, `clippy.toml` | modify, create | the popover rule as a clippy `disallowed-methods` entry |

---

### Task 1: Fidelity baseline and a comparison script

**Findings:** none. This is the coverage guard every later harness task
uses.

**Files:**
- Create: `tools/xvfb/fidelity-names.sh`
- Create: `docs/superpowers/plans/r2-fidelity-baseline.txt` (committed; Task 13 deletes it)

**Interfaces:**
- Produces `tools/xvfb/fidelity-names.sh LOGDIR`. It reads the
  `build/fidelity-*.log` files that `make ci-fidelity` writes, and prints
  one sorted line per check, `<fixture> <PASS|FAIL|SKIP> <check name>`. The
  check name is the text after the status word, up to the first `:`.

- [x] **Step 1:** Write the script (POSIX sh, `grep`/`sed`/`sort`, no bash-isms).
- [x] **Step 2:** Run `make container-fidelity`, then
  `tools/xvfb/fidelity-names.sh build > docs/superpowers/plans/r2-fidelity-baseline.txt`.
  Expected: every line is PASS, or SKIP on the non-reference fixtures, and
  there is no FAIL.
- [x] **Step 3: Commit.**
  `test(dev): record the fidelity check baseline for R2 (§17)`

**The comparison every later harness task runs** (Tasks 2–7):
```sh
make container-fidelity && tools/xvfb/fidelity-names.sh build > /tmp/after.txt
diff docs/superpowers/plans/r2-fidelity-baseline.txt /tmp/after.txt
```
- Before Task 6, the diff must be empty, except check names a task renames
  on purpose. Those are listed in its commit message as `old → new`.
- From Task 6 on, fixture-independent checks appear only for `r1`. That is
  the one intended change, and Task 6 rewrites the baseline file to match.

### Task 2: The harness kit

**Findings:** F01, and F72's walker and step runner. (F72's leak probe
already moved into `dev/leak_probe.rs` in R1.)

**Files:**
- Create: `crates/burrow/src/dev/harness.rs` (and add `mod harness;` in
  `dev/mod.rs`)
- Modify:
  - `dev/callout.rs:37-101`
  - `dev/tables.rs:43-109`
  - `dev/insert_menu.rs:47-145`
  - `dev/writing.rs:33-52`
  - `dev/code.rs:24-55`
  - `dev/popovers.rs:75-80`
  - `dev/attach.rs:70-130`
  - `dev/a11y.rs:89-101,1289-1335`
  - `dev/layout.rs:232,295-308,1213-1231`
  - `dev/fidelity.rs:1790-1815,2115`

**Interfaces** (all `pub(crate)` in `dev::harness`):
- `pump(ms: u64)` and `wait_for(ms: u64, done: impl Fn() -> bool) -> bool`.
  These move from `fidelity.rs`, which already holds the merged
  `wait_for`.
- `fresh(ed: &LiveEditor, note: &str, at: Pos)`: load, place the cursor,
  reparse and pump. Today's six copies differ only in whether they take one
  position or a selection, so the kit also offers
  `fresh_selected(ed, note, a: Pos, b: Pos)`.
- `selection(ed) -> (Pos, Pos)`, `undo(ed) -> String` (undo once and return
  the text), and `type_text(ed, text)`.
- `struct Changes`: the buffer-change counter guard from `callout.rs:64`
  and `tables.rs:72`, with `Changes::watch(ed)` and `count()`.
- `all(w: &gtk::Widget) -> Vec<gtk::Widget>` and
  `find<T: IsA<gtk::Widget>>(w) -> Option<T>`: the walker.
- `struct StepQueue`: the timeout-driven step runner that a11y and layout
  each built. It takes `push(delay_ms, step: Box<dyn FnOnce()>)` and
  `run(on_done)`.
- Each moved helper keeps its exact behaviour. Where two copies differed,
  keep the stricter one and say which in the commit message.

- [x] **Step 1: List the copies.** For each helper above, list every copy
  (`grep -n 'fn fresh\|fn selection\|fn undo\|fn typ\b\|fn type_text\|struct Changes\|fn all\b\|fn find<' crates/burrow/src/dev/`),
  and diff each copy against the others. Record the differences in your
  report.
- [x] **Step 2: Create `harness.rs`**, and switch one module (`callout.rs`)
  to it. Run the Task 1 comparison: the diff must be empty.
- [x] **Step 3: Switch the rest of the modules** and delete their copies.
  Run the comparison again: the diff must be empty.
- [x] **Step 4: Commit.**
  `refactor(dev): one harness kit for the fidelity modules (SA-F01, SA-F72, §17)`

### Task 3: One reporter

**Findings:** F27, and F47's exit status.

**Files:**
- Modify:
  - `dev/harness.rs`
  - `dev/fidelity.rs:20-56`
  - `dev/layout.rs:57-73,1199-1231`
  - `dev/bench.rs:58-66,320-324,508-519`
  - `dev/nav.rs:28-33`
  - the dev window or entry point that turns a `Report` into the process
    exit code

**Interfaces:**
- `harness::Report` takes the fidelity `Report`'s API (`new(strict)`,
  `skip`, `check`, `ok`), plus:
  - `Report::with_prefix(prefix: &'static str, to: Stream)`, where
    `enum Stream { Stdout, Stderr }`. The default is no prefix, to stdout,
    which is today's fidelity output.
  - `fn failed(&self) -> usize`
- Output lines keep their exact format: `PASS name`, `FAIL name: why`,
  `SKIP name: why`. The Makefile greps `^PASS`, `^FAIL` and `^SKIP`. Layout
  keeps its `LAYOUT: ` prefix and stderr.
- Bench and nav results go through `Report.check`. Timings still print as
  they do today: only the pass/fail verdicts change path.
- The layout probe ends the process with exit status 1 when any check
  failed, or when no window appeared. That case now prints a `FAIL` line.

- [x] **Step 1: Write the failing test.** Add a unit test in `harness.rs`
  (`#[cfg(test)]`; it needs no GTK):

```rust
#[test]
fn a_report_counts_failures_and_strict_skips() {
    let mut r = Report::new(true);
    r.check("a", true, String::new);
    r.check("b", false, || "why".into());
    r.skip("c", "nothing here");
    assert_eq!(r.failed(), 2);
    assert!(!r.ok());
    let mut lax = Report::new(false);
    lax.skip("c", "nothing here");
    assert!(lax.ok());
}
```

- [x] **Step 2: Run it.** Run
  `make container-check` (or the crate's tests in the container). Expected:
  FAIL, because `harness::Report` and `failed` don't exist.
- [x] **Step 3: Implement.** Move `Report` into the kit and add the prefix
  and stream. Switch layout, bench and nav to it, and make the layout
  probe's exit status follow the report.
- [x] **Step 4: Verify.**
  - The Task 1 comparison diff is empty.
  - The release bench output keeps the same lines as before, apart from the
    PASS/FAIL formatting.
  - Run the layout probe once, with a deliberately failing check (a
    temporary local edit you don't commit), to show it exits 1.
- [x] **Step 5: Commit.**
  `refactor(dev): one reporter; the layout probe fails its run (SA-F27, SA-F47, §17)`

### Task 4: Condition waits instead of fixed sleeps

**Findings:** F38.

**Files:**
- Modify: `dev/fidelity.rs:1966-1972` (`settle`) and its 71 call sites
- Modify: `dev/bench.rs:74-85` (its `settle(ed)` becomes the kit's
  `settle_quietly`)
- Modify: `Makefile` (`FIDELITY_TIMEOUT`)

**Interfaces:**
- `harness::settle(ed: &LiveEditor, r: &mut Report)` pumps until
  `!ed.work_pending()` and the default main context has nothing pending. A
  hard cap of 10 s ends it with a `FAIL settle: still busy after 10 s` line
  through `r`, never a silent pass. The bench uses
  `harness::settle_quietly(ed: &LiveEditor) -> bool`: the same wait, with no
  report, returning whether it settled.
- Layout-dependent checks need GTK to measure first (§6.1 G9). So before it
  checks `work_pending`, `settle` always runs at least two frame-clock
  cycles, by waiting for `ed.view().frame_clock()` `after-paint` twice.
  Where no frame clock exists, it pumps for 30 ms instead.

- [x] **Step 1: Time the baseline.** Record each fixture's run time from
  `make container-fidelity` (the summary line prints seconds).
- [x] **Step 2: Add `harness::settle`** and replace `fidelity.rs`'s fixed
  `settle()` at every call site. Delete `bench.rs`'s copy.
- [x] **Step 3: Verify.**
  - The Task 1 comparison diff is empty.
  - Run `make container-fidelity` three times. All three runs pass, so no
    check has become flaky.
  - Each fixture's time drops. Record before and after in the report.
- [x] **Step 4: Lower the hang guard.** Set `FIDELITY_TIMEOUT` to three
  times the slowest fixture's new time in CI, rounded up to a minute. Read
  the times from the CI log of this branch's push.
- [x] **Step 5: Commit.**
  `test(dev): fidelity waits on the editor, not the clock (SA-F38, §17)`

### Task 5: Split `fidelity.rs` by feature

**Findings:** F11.

**Files:**
- Move: `crates/burrow/src/dev/fidelity.rs` →
  `crates/burrow/src/dev/fidelity/mod.rs`, with `git mv` so history
  follows.
- Create: one file per feature group. Their contents are decided in Step 1
  by grouping the existing check functions under the requirement they
  cite. The expected groups are:
  - `markers.rs` (reveal and hide, ED-02/03)
  - `blocks.rs` (lists, quotes, code, headings)
  - `links.rs` (LINK-*)
  - `completion.rs` (ED-16)
  - `find.rs` (ED-21, G2 audit)
  - `properties.rs` (PROP-*)
  - `front_matter.rs` (ED-05)
  - `images.rs` (ED-11)
  - `overlays.rs` (G5, scrolling)
  - `header.rs` (ED-24)
- Modify: `dev/mod.rs`.

**Interfaces:**
- `fidelity::run(ed, header, original, strict) -> Report` keeps its
  signature. Its body becomes a table:
  `const CHECKS: &[(&str, Kind, fn(&Ctx, &mut Report))]`, where
  `enum Kind { Fixture, Feature }`, and `struct Ctx<'a>` carries
  `ed`, `header` and `original`. `run()` reloads `original` once before
  each entry. That replaces today's 60 hand-written `ed.load(original)`
  lines.
- No check's body changes in this task, so the moves are byte-identical.
  Only the call shape changes.

- [x] **Step 1: Group the functions.** List every `fn` in `fidelity.rs`
  with the group it moves to, and put the table in your report. A function
  that two groups use moves into the kit, or stays in `mod.rs`.
- [x] **Step 2: Move the files.** Do the `git mv`, then move one group per
  step, building after each.
- [x] **Step 3: Turn `run()` into the table.** At this step, every entry is
  `Kind::Fixture`, so the behaviour is unchanged.
- [x] **Step 4: Verify.**
  - The Task 1 comparison diff is empty.
  - Check the moves are byte-identical: for each moved function,
    `git diff -M --stat` shows pure moves.
  - No file under `dev/fidelity/` is over 900 lines.
- [x] **Step 5: Commit.**
  `refactor(dev): fidelity split by feature, run() as a table (SA-F11, §17)`

### Task 6: Fixture-independent checks run once

**Findings:** F46.

**Files:**
- Modify: `dev/fidelity/mod.rs` (the `CHECKS` table)
- Modify: `docs/superpowers/plans/r2-fidelity-baseline.txt`

**Interfaces:**
- `writing`, `code`, `tables`, `callout`, `insert_menu`, `popovers` and
  `prefs` load their own literal notes. They become `Kind::Feature`.
- `run()` runs `Feature` entries only when `strict` is true. `strict` means
  the reference note, `r1.md` (`Report::new(strict)`; see the
  `Makefile` `FIDELITY_FILES`).
- A one-line `NOTE features run on the reference note only` is printed on
  the other fixtures, so the log says why the checks are missing there.

- [x] **Step 1: Confirm which modules ignore the fixture.** Read each
  candidate module's `run`. It belongs in `Feature` only if it never reads
  `original` or the fixture's text. List the evidence in your report.
- [x] **Step 2: Implement it**, then rewrite the baseline. Every removed line
  must be a `Feature` check on a non-`r1` fixture, and the `r1` lines are
  unchanged. Show that diff in your report.
- [x] **Step 3: Verify.** Run `make container-fidelity`, and record the
  total time before and after.
- [x] **Step 4: Commit.**
  `test(dev): fixture-independent checks run on the reference note only (SA-F46, §17)`

### Task 7: Checks that can fail run in CI

**Findings:** F37, and the CI half of F47.

**Files:**
- Modify: `tools/xvfb/a11y-audit.py:178-222,283-288`
- Modify: `Makefile`: new targets `ci-layout` and `ci-a11y`, plus
  `container-layout` and `container-a11y`, all shaped like `ci-fidelity`
  and `container-fidelity`
- Modify: `.github/workflows/ci.yml`: steps "Layout" and "Accessibility"
  after "Fidelity"

**Interfaces:**
- **The a11y editor-text screen** fails when any hidden-marker count in
  `get_text(0, -1)` is above zero. The markers are the ones the screen
  already counts: `**`, `[[`, `]]`, `` ` ``, and the list and quote
  markers it prints. The caret-offset mismatch stays a printed `LIMIT`
  line, not a failure (ED-23, §20). The script's exit status is non-zero on
  any failure.
- **`ci-layout`** runs the layout probe on `tools/xvfb/vaults/Notes` as
  `tools/xvfb/app.sh` does, with no podman inside. It uses the same
  `xvfb-run` and `dbus-run-session` environment as `ci-fidelity`, and
  writes everything under `build/`. It fails on the probe's exit status.
- **`ci-a11y`** does the same for `a11y-audit.py` (`BURROW_A11Y_AUDIT=1`).
- Both new CI steps run the dev build, which uses default features.

- [x] **Step 1: Make the audit fail.** Make a temporary local change to
  `editor/` that leaks a marker into `get_text`. Show that `ci-a11y`
  exits non-zero, then revert the change.
- [x] **Step 2: Add the targets**, and run `make container-layout` and
  `make container-a11y` locally. Both pass.
- [x] **Step 3: Add the CI steps.** Push, and confirm the three steps pass
  on the PR. Record their times.
- [x] **Step 4: Commit.**
  `ci: the layout probe and the accessibility audit run and can fail (SA-F37, SA-F47, ED-23, WIN-04)`

### Task 8: Shared vault test fixtures

**Findings:** F28.

**Files:**
- Create: `crates/burrow/src/app/vault/test_support.rs`
  (`#[cfg(test)] pub(crate) mod test_support;` in `vault.rs`). It replaces
  the `tests_support` module at `vault.rs:~2444`.
- Modify:
  - the tests in `app/vault.rs` (about 60 sites)
  - `app/vault/moving.rs:1103`
  - `app/vault/trashing.rs:725`
  - `app/vault/properties.rs:215`
- Modify: `crates/burrow-core/tests/vault_scan.rs:13` (`touch`), to use a
  core helper if Step 1 finds one is warranted.

**Interfaces:**
- `test_support::write(root: &Path, rel: &str, text: &str) -> PathBuf`
  creates parent folders and writes the file.
- `test_support::vault_of(files: &[(&str, &str)]) -> (TempDir, Vault)`
  writes the files and opens the vault, unbuilt.
- `test_support::built_vault_of(files) -> (TempDir, Vault)` is the same,
  with the index build finished (today's `finish_build` pattern).
- `moving.rs` and `trashing.rs` differ only in a `reset()` of the fake
  trash. That becomes an explicit call in the trashing tests that need it.

- [x] **Step 1: List the patterns.** List every `tempdir()` +
  `write` + `vault_in` sequence and every local `write`/`put`/`touch`
  helper (grep), and decide which helper each becomes.
- [x] **Step 2: Add `test_support`**, then convert the files one at a time,
  building after each.
- [x] **Step 3: Verify.** `make container-check` passes. Every test name
  that existed before still exists: compare
  `cargo test -p burrow -- --list` before and after, in the container.
- [x] **Step 4: Commit.**
  `test(app): one set of vault fixtures (SA-F28)`

### Task 9: Inject the vault's effects instead of forking it for tests

**Findings:** F33. This is the riskiest task in R2: it touches product
code. Use the most capable model, and review it with the most capable
model.

**Files:**
- Create: `crates/burrow/src/app/vault/effects.rs`
- Modify:
  - `crates/burrow/src/app/vault.rs`: the forks near `:1309-1330` and
    `:1406-1425`, and the restyle and debounce
  - `app/vault/trashing.rs`: every `cfg(test)`/`cfg(not(test))` pair, 25
    sites
  - `app/vault/moving.rs`: 7 sites
  - `app/vault/properties.rs`: 1 site
  - the tests that use `FAKE_TRASH`, `commit_due_at` or `test_bases`

**Interfaces:**
- `pub(crate) trait Effects` covers what the forks swap today. Step 1
  confirms the list:
  - `fn can_trash(&self, abs: &Path) -> bool`
  - `fn trash(&self, abs: PathBuf) -> LocalBoxFuture<'static, TrashEnd>`
  - `fn delete(&self, abs: PathBuf) -> LocalBoxFuture<'static, TrashEnd>`
  - `fn ask_delete_permanently(&self, …) -> LocalBoxFuture<'static, bool>`
  - `fn after(&self, delay: Duration, f: Box<dyn FnOnce()>)`, the timer
  - `fn now(&self) -> Instant`
  - the move worker's spawn
- `GioEffects` is today's production bodies, moved byte-for-byte.
- `#[cfg(test)] FakeEffects` holds a controllable clock, recorded calls,
  and switchable outcomes: no trash, a failing delete, an answer to "ask".
  Its futures complete on the default `glib::MainContext`, so tests drive
  the real async paths (`spawn_commit`, ask-then-delete) by iterating the
  context. A `test_support::run_until(vault, cond)` helper does that.
- `Vault` gets its `Effects` from its constructor. The app passes
  `GioEffects`, and `test_support::vault_of` passes `FakeEffects`.
- After this task, `grep -n 'cfg(test)\]\|cfg(not(test))\]' crates/burrow/src/app/vault*`
  finds only test modules and `test_support`. The ~48 forks are gone.

- [x] **Step 1: Write the failing test.** It pins the path no unit test
  reaches today:

```rust
// app/vault/trashing.rs tests
#[test]
fn a_trash_the_platform_refuses_asks_then_deletes() {
    let (dir, vault) = test_support::vault_of(&[("a.md", "x")]);
    let fx = vault.fake_effects(); // FakeEffects handle
    fx.set_trash_supported(false);
    fx.answer_delete_permanently(true);
    vault.trash_note(Path::new("a.md")); // the production entry point
    fx.advance(TrashQueue::DELAY + Duration::from_millis(60));
    test_support::run_until(&vault, || !dir.path().join("a.md").exists());
    assert_eq!(fx.asked_delete_permanently(), 1);
}
```

  Adjust the names (`trash_note`, the window id it needs) to the vault's
  real entry point. Keep what the test proves: the async ask-then-delete
  path runs.
- [x] **Step 2: Run it.** Expected: FAIL to compile (no `fake_effects`), or
  FAIL because today's test build never calls `ask_delete_permanently`.
- [x] **Step 3: Implement** `effects.rs`, and remove the forks one family at
  a time (trash, delete, timers, move worker, index debounce). Build and run
  `make container-check` after each family.
- [x] **Step 4: Verify.**
  - `make container-check` passes, and the grep in Interfaces finds no
    forks.
  - `make container-fidelity` passes.
  - Smoke-test the release configuration in the Xvfb container: trash a
    note and a folder in `tools/xvfb/vaults/Notes`, and undo once. Look at
    the screenshots. The commit message lists what was exercised.
- [x] **Step 5: Commit.** Make one commit per family, or one commit. The
  final message is:
  `refactor(app): the vault takes its effects instead of forking for tests (SA-F33, NOTE-07, VLT-08)`

### Task 10: Typed window-message assertions

**Findings:** F48.

**Files:**
- Modify: `app/vault.rs:688-695` (the recorder) and the assertions at
  `:3262-3270`, `moving.rs:1630-1636,1671-1676` and `trashing.rs:1008`.
  Find the rest with `grep -rn 'contains("' crates/burrow/src/app/vault*`.

**Interfaces:**
- The test recorder stores the `WinMsg` values, or a `#[cfg(test)]` mirror
  enum of the variants the tests inspect, if `WinMsg` isn't `Clone`.
- `test_support::sent(&vault, win) -> Vec<…>` returns them.
- Assertions use `matches!(m, WinMsg::ChangedOnDisk { .. })`.
- A negative assertion such as "no reload was sent" also asserts that some
  other message *was* sent in the same window of time, so it can't pass
  because nothing was recorded at all.

- [x] **Step 1: Make an old assertion fail.** Temporarily rename a variant
  in a local edit (not committed). Show that one old `contains` assertion
  still passes even though it can't be true any more. Then switch to typed
  assertions, and show the same rename now breaks compilation. Put both
  outputs in your report.
- [x] **Step 2: Convert every string assertion.**
- [x] **Step 3: Verify.** `make container-check` passes.
- [x] **Step 4: Commit.**
  `test(app): window-message assertions match variants, not Debug text (SA-F48)`

### Task 11: The popover rule as a clippy lint; the watcher tests split

**Findings:** F85, F90.

**Files:**
- Create: `clippy.toml` (workspace root)
- Modify: `crates/burrow/src/popover_anchor.rs:150-316` (delete the
  source-grepping test and its lexer), and its one sanctioned call site
- Modify: `crates/burrow-core/tests/watch.rs:54-262`
- Create: `crates/burrow-core/examples/watch_bench.rs`
- Modify: `Makefile`. A `bench` or existing bench target runs
  `watch_bench`, if such a target exists. Otherwise document the command in
  the example's doc comment.

**Interfaces:**
- **The popover rule.** First read what today's test enforces (§6.1: a
  popover must be anchored through `popover_anchor`). `clippy.toml` then
  sets `disallowed-methods` for the GTK calls that rule forbids outside
  `popover_anchor.rs`, each with a `reason`. `popover_anchor.rs` carries
  `#[expect(clippy::disallowed_methods, reason = "…")]` at its call sites.
  If the rule can't be expressed with `disallowed-methods`, keep a test,
  but reduce it to "no call of X outside `popover_anchor.rs`" with no
  per-file counts, and say why in the report.
- **The watcher tests.** Each of the 15 scenarios in `shapes_and_latency`
  becomes its own `#[test]`, sharing `probe()`. The latency assertion and
  `start_cost_large_vault` move to `examples/watch_bench.rs`, which prints
  the numbers. `raw_events`, which is already `#[ignore]`d, stays as it is.

- [x] **Step 1: Prove the lint works.** Add a forbidden call outside
  `popover_anchor.rs` in a local edit, and show that clippy rejects it.
  Then revert.
- [x] **Step 2: Split the watcher tests.** Run
  `cargo test -p burrow-core --test watch` three times on the host
  (burrow-core is safe on the host). All three pass, and the test count
  goes from 3 to about 17.
- [x] **Step 3: Commit.** Make two commits:
  - `test: the popover rule is a clippy lint (SA-F85, §6.1)`
  - `test(core): one watcher test per scenario; timings move to a bench (SA-F90, VLT-08)`

### Task 12: Prune trivial tests; R1's test carry-overs

**Findings:** F91, plus the test follow-ups from R1's As built.

**Files:**
- Modify: `app/sidebar.rs:2023-2029` (the second `menu_anchor` check)
- Modify: `popover_anchor.rs:130-135`
- Modify: `settings.rs:91-105`
- Modify: `burrow-core/tests/vault_state.rs:9-15,68-72`
- Modify: `burrow-core/tests/doc.rs:215-222`
- Modify: `burrow-core/tests/trash.rs:141-148`
- Modify: `crates/burrow-core/Cargo.toml` (`required-features`)
- Modify: `crates/burrow-core/tests/fs.rs`
- Modify: the dev-harness output strings that R1's Ruling 11 kept:
  - `dev/bench.rs` ("Ben, Task 18", "info B1")
  - `dev/code.rs` ("info B5")
  - `dev/layout.rs` ("M6's width")
  - `dev/spell.rs` ("M8")

**What to do:**
- **Delete exactly these (F91):**
  - the duplicate `menu_anchor` check in `sidebar.rs`, keeping the one in
    `popover_anchor.rs`
  - the defaults tests that restate gschema or serde defaults, except where
    §20 records the default as a decision; keep those and say which
  - the `mark_clean` assertion that checks the flags it just cleared
  - the duplicate `as_os_str`/`to_str` assertion in the trash remap test
- **`required-features = ["fixture"]`** on each burrow-core test and example
  target that uses `fixture`. Then
  `cargo test -p burrow-core --no-default-features` compiles and skips them.
- **Collision tests** for `fs::create_new` and `backup_of`'s `hard_link`
  path. Each plants a leftover at the next counter value, and asserts that
  the operation succeeds and the leftover still reads `"stale"`.
- **Harness output strings** say what they measure, with no names, tasks or
  milestones.

- [x] **Step 1: Delete the trivial tests and assertions.** For each one,
  name the test that still pins the behaviour.
- [x] **Step 2: Add `required-features`.** Run
  `cargo test -p burrow-core --no-default-features` (host): it compiles.
- [x] **Step 3: Write the two collision tests.** Each must fail first when
  its retry is temporarily disabled (a local edit), and pass with it.
- [x] **Step 4: Fix the output strings.** Then do the Task 1 comparison:
  only the names you changed differ, listed in the commit message.
- [x] **Step 5: Commit.** Make two commits:
  - `test: prune restated tests (SA-F91)`
  - `test(core): collision tests for new notes and backups; fixture targets need their feature (FILE-02)`

### Task 13: Close-out

- [x] **Step 1: Run every check.**
  - `make container-check`
  - `make container-fidelity`
  - `make container-layout`
  - `make container-a11y`
  - the release bench
  - both clippy configurations

  Push and confirm CI is green, including the two new steps.
- [x] **Step 2: Delete the baseline.** Delete
  `docs/superpowers/plans/r2-fidelity-baseline.txt`. Keep
  `tools/xvfb/fidelity-names.sh`: R5 and R6 use it too.
- [x] **Step 3: Tick the ledger.** Tick the R2 findings in the rectification
  ledger, and this plan's steps.
- [x] **Step 4: Write As built** below. Cover:
  - the fidelity time before and after
  - the new CI steps and their times
  - the `Effects` interface as it ended up
  - any check renamed, and why
- [x] **Step 5: Tell Ben.** R2 has no user-visible change. Tell him
  whether any test is left that an agent couldn't run.

## As built

R2 landed on `r2-safety-net` (draft PR #4), 2026-12-14. All 14 R2 findings
are fixed. Every task passed a task review, some after a fix round. The
branch passed a whole-branch review, and its fix wave passed a re-review.
R2 changes nothing a user sees.

**Fidelity, before and after**
- **Local container run, per fixture, in seconds:**
  - r1: 119 → 76
  - spacing: 99 → 62
  - home-server: 115 → 72
  - eof-quote: 83 → 52
  - eof-callout: 84 → 52
  - long-5000: 244 → 166

  This comes from Task 4's condition waits. Task 6 then runs the
  fixture-independent checks on `r1.md` only, which removes 620 duplicate
  check runs (124 on each other fixture). A full local run went from about
  12 minutes to about 6.
- **CI's slowest fixture** (long-5000) takes 273 s. `FIDELITY_TIMEOUT` is
  840 s, three times that rounded up to a minute. It was 1200 s.
- **Coverage gate:** every harness task matched the Task 1 baseline of check
  names (`tools/xvfb/fidelity-names.sh`, which stays for R5 and R6). The only
  intended changes were the Task 6 de-duplication and one rename in Task 12,
  "(its switch is M8)" → "(its switch is in Preferences)". The baseline file
  itself is deleted at close-out.

**New CI steps.** Layout (about 53 s) and Accessibility (about 1 m 39 s)
run after Fidelity and can fail the build. The build image gained
`python`, `python-gobject` and `at-spi2-core` for the audit.

**The vault's `Effects`** (`crates/burrow/src/app/vault/effects.rs`) ended
up with:
- clock and timers
- `can_trash`, `trash_blocking`, `trash`, `delete`, `ask_delete_permanently`
- `spawn`, `spawn_move_worker`, `hold_app`
- two test seams, `sending` and `pane_base`, which are no-ops in
  `GioEffects`

`GioEffects` holds the old production bodies byte for byte. `FakeEffects`
runs its futures on a `MainContext` of its own per vault, not the default
context, because tests run on parallel threads. `test_support::vault_in`
is the one place a test vault is opened. No `cfg(test)` forks remain in the
vault service.

**Deviations and decisions**
- **Task 4:** the bench's settle before a timed region drains idle work
  without the fidelity settle's paint waits (`harness::idle_quietly`), so
  PERF timings measure what they did before. One untimed warm-up keeps the
  painted settle. The header's 250 ms linger needed one explicit
  `wait_for`.
- **Task 6:** `prefs` stays per-fixture, because it reads `r1.md`'s sample
  lines.
- **Task 7:** the AT-SPI editor-text check leaves out the caret's line,
  because ED-03 reveals the active element's markers. A leak confined to
  that line would pass. Slicing by AT-SPI offsets, or moving the caret
  first, would be stricter.
- **Task 11:** the popover rule has three guards:
  - clippy `disallowed-methods` in `clippy.toml`
  - the allowlist test `no_new_file_declares_a_popover_unread`, which
    catches the `view!` popovers clippy can't see
  - the run-time `audit`

  The old per-file construction counts are gone. The app's own popovers
  (switcher, folder, backlinks, context menu) still have no run-time audit;
  that gap predates R2.
- **Task 11:** watcher tests are one per scenario (16 run, plus `raw_events`
  ignored). The wall-clock latency and start-cost bounds are no longer
  asserted. `examples/watch_bench.rs` prints them (4 of the 15 scenarios,
  plus the start cost).
- **Task 12:** `doc.rs`'s `mark_clean` test stays whole, because it is the
  only test of `mark_clean`. `window_defaults` was deleted, and a narrow
  test that a window entry missing a field still loads replaced it (the
  only guard on `#[serde(default)]`). The collision tests live in
  `src/fs.rs` and plant relative to the temp counter.
- **Process:** a pushed commit was once amended locally. Force-push is
  blocked, so the same tree was recommitted on top instead (`04a56d8`).

**Known and accepted**
- The release bench's `PERF-01 structural edit, idle chunk: no chunks ran`
  fails on `home-server.md`, both before R2 and after. The 36-line note fits
  the visible region, so no idle chunk is queued. That bench check misfires
  on short notes. long-5000 is all PASS (open 26.6 ms, keystroke 7.2 ms).
- `cargo test -p burrow --no-default-features` still doesn't compile,
  because the tests use dev-gated probes.
  `cargo test -p burrow-core --no-default-features` is now part of
  `make check`.

