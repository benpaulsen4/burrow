# Burrow R1: Quick wins and isolated defects Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** close the 28 R1 findings of the 2026-12-13 slop audit:
- CI runs the tests as a non-root user, and a test that can't run says so
  loudly.
- The dev harness and the core fixture generator are built only when asked
  for.
- Process residue and dead scaffolding are deleted.
- Eight isolated defects are fixed.

**Architecture:**
- **Features:** two new Cargo features.
  - `burrow-core`'s `fixture` (on by default) gates `fixture.rs`. The app
    depends on core with default features off.
  - `burrow`'s `dev` (on by default) gates `mod dev`, the harness-only
    editor methods and every `BURROW_*` hook except `BURROW_LOCALEDIR`.
  - Release builds (`make build`, and through it `make install` and the
    Flatpak) pass `--no-default-features`.
  - Plain `cargo test`, `cargo clippy`, the Xvfb scripts and CI fidelity
    keep working unchanged.
- **Dev hooks:** product code reaches the dev hooks through one small,
  always-compiled module, `crates/burrow/src/hooks.rs`. Its functions are
  no-ops without `dev`, so `#[cfg]` doesn't spread through the app.
- **Defect fixes:** each starts with a failing test, then the smallest change
  that passes it.

**Tech Stack:** Rust 2024, Cargo features, GNU make, Podman/Docker, GitHub
Actions. Nothing new is added beyond the `libc` dependency in Task 13.

**Spec:** `docs/superpowers/specs/2026-12-13-burrow-rectification-design.md`
(§3 rules, §4 R1, §5 decisions). Behaviour is defined by
`docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Each finding's
evidence is in `docs/superpowers/audit/2026-12-13-slop-audit.html`; open it
and filter by ID before starting a task.

**Roadmap and ledger:** `docs/superpowers/plans/2026-12-13-burrow-rectification.md`.

## Global Constraints

- **Plans name interfaces, tests and files, not code bodies** (rectification
  spec §3). This plan gives complete code only for tests that should fail
  first. Read the code around each change and match its idiom.
- **Behaviour is preserved.** The only user-visible changes are this plan's
  defect fixes, the metainfo copy in Task 8, and `--help`/`--version`
  (Task 5). Anything else that would change what the user sees stops the task
  and goes to Ben.
- **Audit IDs go in commit messages only**, as `SA-<id>`, never in code.
  Requirement IDs stay where they explain why. Example:
  `fix(core): parser uses the vault's image list (SA-D4, ED-11)`.
- **Before adding a helper, search for one** (`grep -rn` across `crates/`).
  Call an existing rule rather than copying it.
- **Every commit passes:**
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `cargo test --workspace --locked`

  From Task 3 on, add
  `cargo clippy -p burrow --no-default-features --locked -- -D warnings`.
  Run the GTK tests where a display exists: `make container-check`, or the
  `tools/xvfb/` container.
- **Never launch a Burrow GUI build on Ben's desktop session.** Anything that
  opens a window runs in the Xvfb container (`tools/xvfb/`) or under
  `make container-check` / `make container-fidelity` (AGENTS.md).
- **Decisions go in the v1 spec's §20** under a new group
  `**Decided for the rectification sweep (R1, 2026-12-13):**`, placed after
  the milestone 9 group. Each entry is added in the same commit as its code.
- Rust edition 2024, `rust-version = "1.93"`; app ID `tech.benpaulsen.Burrow`.

---

## File Structure

| File | Change | Responsibility |
|---|---|---|
| `crates/burrow-core/Cargo.toml` | modify | `[features] default = ["fixture"]`, `fixture = []` |
| `crates/burrow-core/src/lib.rs` | modify | `#[cfg(any(test, feature = "fixture"))] pub mod fixture;` |
| `crates/burrow-core/src/fixture.rs` | modify | adds `skip_test(reason)`, the one place a test can bow out |
| `crates/burrow/Cargo.toml` | modify | `[features] default = ["dev"]`, `dev = []`; core with `default-features = false`; a dev-dependency on core with `fixture` |
| `crates/burrow/src/hooks.rs` | create | always-compiled facade over the dev hooks; no-ops without `dev` |
| `crates/burrow/src/main.rs` | modify | `#[cfg(feature = "dev")] mod dev;`, `mod hooks;`, `route()` decides app or dev run |
| `crates/burrow/src/app/probe.rs` | move → `crates/burrow/src/dev/leak_probe.rs` | the leak probe is a dev tool |
| `crates/burrow/src/editor/probe.rs` | create | `#[cfg(feature = "dev")] impl LiveEditor` holding the harness-only methods |
| `Makefile` | modify | release build without default features; `check` adds the no-dev clippy; container-check runs as the invoking user with strict skips |
| `packaging/test-install.sh` | modify | the installed binary has no dev harness and answers `--version` |
| `crates/burrow-core/src/fs.rs` | modify | temp names that can't collide with leftovers |
| `crates/burrow-core/src/markdown/parse.rs` | modify | uses `vault::is_image_path`, no private list |
| `crates/burrow/src/app/click.rs` | create | `open_kind(button, modifiers) -> Option<OpenKind>`, shared by tree, search and tag rows |
| others | modify | named in each task |

---

### Task 1: `fixture` feature and one skip helper in burrow-core

**Findings:** F75, plus the helper Task 2 relies on (F12).

**Files:**
- Modify: `crates/burrow-core/Cargo.toml`, `crates/burrow-core/src/lib.rs:8`,
  `crates/burrow-core/src/fixture.rs`
- Modify: `crates/burrow/Cargo.toml`
- Test: `crates/burrow-core/tests/fixture.rs`

**Interfaces:**
- Produces:
  - `burrow_core::fixture::skip_test(reason: &str)`. If the environment
    variable `BURROW_STRICT_TESTS` is set, it panics with
    `"test cannot run here: {reason}"`. Otherwise it prints
    `"skipped: {reason}"` to stderr and returns, and the caller returns
    straight after.
  - The `fixture` feature, on by default.

- [x] **Step 1: Write the failing test** (append to
  `crates/burrow-core/tests/fixture.rs`)

```rust
#[test]
fn a_skip_is_fatal_in_strict_mode() {
    // SAFETY: this test binary's other tests don't read the variable.
    unsafe { std::env::set_var("BURROW_STRICT_TESTS", "1") };
    let r = std::panic::catch_unwind(|| burrow_core::fixture::skip_test("no reason"));
    unsafe { std::env::remove_var("BURROW_STRICT_TESTS") };
    let msg = *r.expect_err("strict mode must fail").downcast::<String>().unwrap();
    assert_eq!(msg, "test cannot run here: no reason");
}
```

- [x] **Step 2: Run it.** Run
  `cargo test -p burrow-core --test fixture a_skip_is_fatal`. Expected: FAIL,
  because `skip_test` is not found.
- [x] **Step 3: Implement** `skip_test` in `fixture.rs`, matching that file's
  doc-comment style.
- [x] **Step 4: Gate the module.**
  - Add `[features] default = ["fixture"]` and `fixture = []` to core's
    manifest.
  - Change `lib.rs:8` to `#[cfg(any(test, feature = "fixture"))] pub mod fixture;`.
  - In `crates/burrow/Cargo.toml`, give the core dependency
    `default-features = false`, and add
    `burrow-core = { path = "../burrow-core", features = ["fixture"] }` under
    `[dev-dependencies]`.
- [x] **Step 5: Verify.**
  - `cargo test --workspace` passes.
  - `cargo build -p burrow --release` builds core without `fixture`:
    `cargo tree -p burrow -e features | grep -c 'burrow-core feature "fixture"'`
    prints `0` for the non-dev build.
- [x] **Step 6: Commit.**
  `build(core): fixture generator behind a default feature the app leaves off (SA-F75)`

### Task 2: CI runs the tests as non-root, and skips fail there

**Findings:** F12 (with F80 and F93 merged into it).

**Files:**
- Modify: `crates/burrow-core/tests/fs.rs:101-111`,
  `crates/burrow-core/tests/batch.rs:31-40,135-137,204-207`,
  `crates/burrow-core/tests/vault_scan.rs:242-250`,
  `crates/burrow/src/app/vault/moving.rs:1691-1697,1723-1727`,
  `crates/burrow/src/app/sidebar.rs:2297-2300`
- Modify: `Makefile` (the `CONTAINER_RUN` and `container-check` rules)

**Interfaces:**
- Consumes: `burrow_core::fixture::skip_test` (Task 1).
- Produces:
  - Make variable `CONTAINER_USER`. Its default is
    `--userns=keep-id` for podman and `--user $(id -u):$(id -g)` for docker.
  - `container-check` exports `BURROW_STRICT_TESTS=1` and
    `HOME=/src/build/home`.

- [x] **Step 1: List every skip site.** Run
  `grep -rn 'not enforced\|skipped\|privileged\|no display' crates/` and
  read each hit. The audit counts six hand-rolled root probes. Each becomes:
  - the existing probe (keep the "can I write to a 0555 folder" check, which
    is the honest test of whether permissions are enforced), then
  - `fixture::skip_test("<what can't be forced>"); return;`

  The GTK `no display` skip in `sidebar.rs` uses the same helper.
- [x] **Step 2: Delete the false comment.** The comment at
  `moving.rs:1693-1694` says the container covers this through
  `BURROW_APP_UID`. Delete that sentence: after this task, the test itself
  runs in CI.
- [x] **Step 3: Change the Makefile.**
  - `CONTAINER_RUN` gains `$(CONTAINER_USER)`, and
    `-e HOME=/src/build/home`.
  - Pick `CONTAINER_USER` from `$(CONTAINER)`: `--userns=keep-id` when it is
    `podman`, otherwise `--user $(shell id -u):$(shell id -g)`.
  - `container-check` runs `mkdir -p build/home` first, and runs `make check`
    with `BURROW_STRICT_TESTS=1`.
  - `container-fidelity` keeps its current user. Its runs write only under
    `build/fidelity-home`.
- [x] **Step 4: Verify locally.**
  - Run `make container-check`. Expected: PASS, with no line starting
    `skipped:`.
  - In its output, confirm the permission tests ran, for example
    `fs::atomic_write_failure…`, `batch::…rollback…` and
    `moving::…revert…`.
  - Then prove strictness works by running one permission test as root in
    the container:
    `podman run --rm -v $PWD:/src -w /src -e BURROW_STRICT_TESTS=1 -e CARGO_HOME=/src/build/cargo-home -e CARGO_TARGET_DIR=/src/build/container-target burrow-build cargo test -p burrow-core --test fs`.
    Expected: FAIL with `test cannot run here`.
- [x] **Step 5: Verify in CI.** Push the branch and check that the CI `Check`
  job passes. Docker on the GitHub runner runs as uid 1001, which owns the
  checkout.
- [x] **Step 6: Commit.**
  `ci: tests run as the invoking user, and a test that can't run fails (SA-F12)`

### Task 3: `dev` feature gates the harness and every dev hook

**Findings:** F26.

**Files:**
- Create: `crates/burrow/src/hooks.rs`
- Move: `crates/burrow/src/app/probe.rs` → `crates/burrow/src/dev/leak_probe.rs`
- Modify:
  - `crates/burrow/Cargo.toml`
  - `crates/burrow/src/main.rs:7-8`
  - `crates/burrow/src/app/app.rs:76-78,137-145`
  - `crates/burrow/src/app/window/mod.rs:1109-1110`
  - `crates/burrow/src/app/window/pane.rs:622`
  - `crates/burrow/src/app/vault.rs:76,1054`
  - `crates/burrow/src/app/vault/moving.rs:382,876`
  - `crates/burrow/src/app/vault/trashing.rs:161`
  - `crates/burrow/src/app/search_service.rs:165`
- Modify: `Makefile` (`build` and `check`), `packaging/test-install.sh`

**Interfaces:**
- Produces `crate::hooks`, always compiled:
  - `pub fn after_welcome()`
  - `pub fn after_vault_open(vault: &Vault)`
  - `pub fn install_window_hooks(root: &adw::ApplicationWindow)`
  - `pub fn trace(what: Trace) -> bool`, where
    `enum Trace { Open, Index, Move, NoTrash }`
  - `pub fn delay(what: Delay)`, where `enum Delay { Index, Move }`. It
    sleeps for `BURROW_TRACE_<WHAT>_DELAY_MS` milliseconds.
  - With `dev`, each function forwards to today's code in `dev::` (or reads
    the variable). Without `dev`, each is an empty body or returns `false`.
- Each env-var read listed above is replaced by the matching hook. The
  variable names and their behaviour under `dev` stay exactly the same, so
  `tools/xvfb/` scripts work unchanged.

- [x] **Step 1: Gate the modules.**
  - Add `[features] default = ["dev"]` and `dev = []`.
  - Use `#[cfg(feature = "dev")] mod dev;`.
  - Move `app/probe.rs` into `dev/` as `leak_probe.rs` with `git mv`, and fix
    its paths.
- [x] **Step 2: Write `hooks.rs`** and replace each direct call or
  `std::env::var*("BURROW_…")` read from the Files list with the hook.
  `i18n.rs`'s `BURROW_LOCALEDIR` stays: it isn't a dev hook.
- [x] **Step 3: Make release builds drop `dev`.**
  - The `build:` rule adds `--no-default-features`.
  - `check:` adds
    `$(CARGO) clippy -p burrow --no-default-features --locked -- -D warnings`
    after the existing clippy line. Expect it to report dead code: Task 4
    deals with it. Until then, this step's commit may add `#[cfg(feature = "dev")]`
    to the reported items in place, and Task 4 moves them.
- [x] **Step 4: Assert the release binary has no harness.** Add to
  `packaging/test-install.sh`, after the locale check:
  - fail if `strings "$tmp/usr/bin/burrow" | grep -qF -- '--fidelity'`
    finds a match, with the message
    `"The installed binary contains the dev harness"`.
- [x] **Step 5: Verify.**
  - `cargo test --workspace` passes.
  - `make container-check` passes. It runs `test-install.sh`, which runs
    `make install` and therefore the release build.
  - `make container-fidelity` still passes, because default features
    include `dev`.
  - `tools/xvfb/run.sh --fidelity build/fixtures/r1.md` works.
- [x] **Step 6: Add the §20 entry** (create the R1 group per Global
  Constraints):
  - "**The dev harness is a default Cargo feature, `dev`.** Release and
    Flatpak builds (`make build`) leave it out; tests, the Xvfb scripts and
    CI fidelity build with it. Every `BURROW_*` variable except
    `BURROW_LOCALEDIR` exists only in dev builds."
- [x] **Step 7: Commit.**
  `build(app): the dev harness and its hooks are a default feature that release builds leave out (SA-F26, §17)`

### Task 4: Harness-only editor and app methods live behind `dev`

**Findings:** F45.

**Files:**
- Create: `crates/burrow/src/editor/probe.rs`
- Modify:
  - `crates/burrow/src/editor/mod.rs:1055-1471`
  - `crates/burrow/src/editor/overlays.rs:1036-1180`
  - `crates/burrow/src/editor/links.rs:480-494`
  - `crates/burrow/src/editor/complete.rs:1442-1501`
  - any app method the no-dev clippy reports as unused

**Interfaces:**
- Produces `editor/probe.rs`: `#[cfg(feature = "dev")] impl LiveEditor { … }`
  containing every `pub` method called only from `crates/burrow/src/dev/`.
  Names and signatures stay the same, so `dev/` code doesn't change.
- The inner helpers these methods call on `Inner`, overlays, links and
  completion move into `#[cfg(feature = "dev")]` impl blocks at the end of
  their own files. They stay `pub(super)`.

- [x] **Step 1: List the methods.** Run
  `cargo clippy -p burrow --no-default-features -- -D warnings 2>&1 | grep 'never used'`.
  Then cross-check with
  `grep -rn 'For tests\|for tests' crates/burrow/src/editor crates/burrow/src/app`.
- [x] **Step 2: Move them.** Move each listed method into `editor/probe.rs`,
  or into a `#[cfg(feature = "dev")]` block in its own file. Delete the
  `For tests:` prefix from their docs: the block says it now.
- [x] **Step 3: Remove Task 3's in-place cfgs.** Any `#[cfg(feature = "dev")]`
  that Task 3 left in place now goes.
- [x] **Step 4: Verify.**
  - Both clippy runs (default features, and `--no-default-features`) are
    clean.
  - `make container-fidelity` passes.
  - `grep -c 'pub fn' crates/burrow/src/editor/mod.rs` dropped by about 24.
- [x] **Step 5: Commit.**
  `refactor(editor): harness-only probes in one dev-gated block (SA-F45)`

### Task 5: Command-line arguments reach GApplication

**Findings:** D8.

**Files:**
- Modify: `crates/burrow/src/main.rs:31-48`, `crates/burrow/src/app/app.rs:321-360`
- Modify: `packaging/test-install.sh`
- Test: inline `#[cfg(test)] mod tests` in `crates/burrow/src/main.rs`

**Interfaces:**
- Produces `enum Route { App, #[cfg(feature = "dev")] Dev }` and
  `fn route(args: &[String]) -> Route`, where `args` excludes argv[0]:
  - It returns `Dev` only when `dev` is enabled and the first argument is one
    of the dev mode flags: `--dev-open`, `--bench`, `--nav`, `--fidelity`,
    `--bindings`.
  - Everything else is `App`.
- `app::run()` passes the full argv to `run_with_args`, and sets
  `app.set_version(Some(env!("CARGO_PKG_VERSION")))`. So `--help` and
  `--version` are handled by GApplication.

- [x] **Step 1: Write the failing test**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn r(args: &[&str]) -> Route {
        route(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn only_dev_flags_route_to_the_harness() {
        assert!(matches!(r(&[]), Route::App));
        assert!(matches!(r(&["--help"]), Route::App));
        assert!(matches!(r(&["--version"]), Route::App));
        #[cfg(feature = "dev")]
        assert!(matches!(r(&["--fidelity", "x.md"]), Route::Dev));
    }
}
```

- [x] **Step 2: Run it.** Run `cargo test -p burrow only_dev_flags`.
  Expected: FAIL, because `route` is not found.
- [x] **Step 3: Implement** `route`, use it in `main`, and change `app::run`
  as described in Interfaces. Replace the comment "Only argv[0]: GApplication
  must not parse Burrow's own options" with the new reason: the app has no
  options of its own.
- [x] **Step 4: Cover `--version` in the install test.** In
  `packaging/test-install.sh`, run `"$tmp/usr/bin/burrow" --version` and
  require the output to contain the workspace version. Read it the way
  `packaging/check-version.sh` does. `--version` exits before any window is
  made, so this needs no display.
- [x] **Step 5: Verify.**
  - `cargo test -p burrow` passes.
  - `make container-check` passes.
  - In the container, `build/container-target/release/burrow --help` prints
    GApplication's help and exits 0.
- [x] **Step 6: Commit.**
  `fix(app): only dev flags start the harness; --help and --version reach GApplication (SA-D8)`

### Task 6: Delete dead dev scaffolding

**Findings:** F64, F70, F71.

**Files:**
- Modify: `crates/burrow/src/dev/bench.rs:46-47,505-514`
- Modify:
  - `crates/burrow/src/dev/args.rs` (`header_spike` and `probe` fields, the
    flags, and USAGE)
  - `crates/burrow/src/dev/window.rs:71-73,105-109,180-286`
  - module docs in `dev/args.rs:1-2` and `dev/mod.rs:1-2`
- Delete: `tools/xvfb/a11y-probe.sh`, `tools/xvfb/a11y-walk.py`
- Modify: `tools/xvfb/drive.sh:20` (drop `BURROW_TRACE=1`),
  `tools/xvfb/shot.sh:4` (point the example at `build/fixtures/r1.md`)

- [x] **Step 1: Delete the bench branch.** Delete `REQUIRE_IDLE_CHUNKS` and
  its unreachable `N/A` branch.
- [x] **Step 2: Delete the spike.** Delete `--header-spike`, `--probe`, the
  fake properties row and its probe. Update `args.rs` tests that parse those
  flags; there are 6 tests in that file, so keep the rest. Rewrite both
  module docs to say what the modules are now: the developer modes behind
  the `dev` feature (§17).
- [x] **Step 3: Delete the scripts.** Delete the two superseded scripts,
  after first running `grep -rn 'a11y-probe\|a11y-walk' .` and fixing any
  references.
- [x] **Step 4: Verify.** `cargo test --workspace` and the default-features
  clippy pass, and `make container-fidelity` passes.
- [x] **Step 5: Commit.**
  `chore(dev): delete the header spike, a dead bench branch and superseded scripts (SA-F64, SA-F70, SA-F71)`

### Task 7: Delete stale `#[allow]`s and the dead code they hid

**Findings:** F15, F62, F69.

**Files:**
- Modify:
  - `crates/burrow/src/app/mod.rs:4,26`
  - `crates/burrow/src/app/window/mod.rs:181`
  - `crates/burrow/src/app/vault.rs:861,901`
  - `crates/burrow/src/app/search_service.rs:33`
  - `crates/burrow/src/properties/link_entry.rs:549-567`
  - `crates/burrow/src/app/shortcuts.rs:19-20`
  - the other `#[allow(dead_code)]` sites that
    `grep -rn 'allow(dead_code)' crates/` finds
- Modify: `crates/burrow/src/app/sidebar.rs:38-41,96-100,2155` (the `path`
  property)
- Modify: `crates/burrow/src/properties/mod.rs:96-123` (`splice_for`)

- [x] **Step 1: Remove the allows.** Remove every `#[allow(dead_code)]`
  whose justification names a task, a "later" step or "for tests". Build
  with both feature sets, and delete whatever the compiler then reports as
  unused. That includes the unused `App` re-export, and the `EntryLinks`
  accessors that have no callers.
  - A survivor that is genuinely used only by tests becomes
    `#[cfg(test)]` instead.
  - Any allow that remains gets an `#[expect(dead_code, reason = "…")]` with
    a behavioural reason.
- [x] **Step 2: Drop the `path` property.** Drop `SidebarItem`'s `path`
  GObject property, and change the one test assert at `sidebar.rs:2155` to
  use `rel()`.
- [x] **Step 3: Rework `splice_for`.** Make the add path its own function, so
  the remaining match covers only edits that have a target, and the
  unreachable `Add` arms are gone. Behaviour is unchanged; the existing
  `properties::tests` must pass untouched.
- [x] **Step 4: Verify.** Both clippy runs are clean, and `make
  container-check` passes.
- [x] **Step 5: Commit.**
  `chore(app): delete plan-scaffolding allows and the dead code behind them (SA-F15, SA-F62, SA-F69)`

### Task 8: Comment, doc and copy residue

**Findings:** F29, F52, F55, F60, F65, F73, F74, F81.

**Files:**
- Modify (comments only): every site in the findings' evidence. To find
  them:
  - `grep -rn 'review\b\|Review \|round [0-9]\|Fix round\|Finding [0-9]\|(Task [0-9]\|the brief' crates/`
  - `grep -rnE '\(Ben, 20[0-9-]+' crates/`
  - `grep -rnE '\bB[1-4]\b' crates/burrow-core/src`
- Modify: `crates/burrow-core/src/vault/mod.rs:44-58` (move the `is_note_path`
  doc back onto its function)
- Modify: `crates/burrow-core/src/markdown/model.rs:118-121` (`is_code_block`
  says "fenced")
- Modify: `crates/burrow-core/src/insert.rs:15-18,221-227` (link to
  [`crate::edit::place_block`] instead of restating its rule)
- Modify: `crates/burrow/src/editor/mod.rs:1764-1771,1783,2697-2699`
- Modify: `crates/burrow-core/src/frontmatter/edit_tests.rs`,
  `crates/burrow-core/tests/title.rs:105`,
  `crates/burrow-core/tests/markdown.rs:477`,
  `crates/burrow-core/src/search/tests.rs:933`
- Modify:
  - `docs/superpowers/specs/2026-11-08-burrow-v1-design.md:3-4`. Status
    becomes: "v1 shipped (0.1.0, 2026-12-13); revision history in §21."
  - §21 gains a "Rev 5 (2026-12-13)" line: "§20 decisions from milestones 2–9
    and the rectification sweep."
- Modify: `AGENTS.md:3-6`. The opening says v1 is built, and that the
  rectification sweep is in progress, with a pointer to its roadmap.
- Modify: `data/tech.benpaulsen.Burrow.metainfo.xml:13`

**Rules for each comment:**
- A review-round, finding, task or checklist reference is replaced by the
  behavioural reason it stood for, or by the §20 entry's title when the
  reason is a decision. If neither adds anything, the comment is deleted.
- Dates and names in code comments go. §20 keeps them.
- A test file's "Fix round 1 (I1)"-style section headers become topic
  headers, and their tests move under the matching existing topic section
  if there is one.
- Spacing comments state the current rule, for example "block padding beats
  heading space; padding below a widget line is dropped", not the old
  tag-based design.

- [x] **Step 1: Change the comments in `crates/`** by the rules above. Change
  comments only; `git diff --stat` must show no code lines changed except
  test moves within a file.
- [x] **Step 2: Fix the metainfo copy.** Change line 13 to
  "Properties in front matter, plus tags and task lists". This is
  user-visible store copy: keep it within the §15 copy rules, and run
  `appstreamcli validate --no-net` on the file.
- [x] **Step 3: Update the spec header, §21 and AGENTS.md** as described in
  the Files list.
- [x] **Step 4: Verify.**
  - `cargo test --workspace` passes, and the default clippy run is clean.
  - The grep commands in the Files list find no residue left in `crates/`.
    A hit that legitimately uses the word "review" (for example a code
    review feature, if any) is fine.
- [x] **Step 5: Commit.**
  `docs: replace review and plan residue with the reasons, refresh headers (SA-F29, SA-F52, SA-F55, SA-F60, SA-F65, SA-F73, SA-F74, SA-F81)`

### Task 9: Core defects: `.bmp` embeds, temp-name collisions

**Findings:** D4, D10.

**Files:**
- Modify: `crates/burrow-core/src/markdown/parse.rs:22,163-166`
- Modify: `crates/burrow-core/src/fs.rs:97-104` (`temp_path_for`,
  `write_temp`) and `:383-389` (`backup_of`)
- Test: `crates/burrow-core/tests/markdown.rs`,
  `crates/burrow-core/tests/fs.rs`

**Interfaces:**
- Consumes: `burrow_core::vault::is_image_path(&Path) -> bool`
  (`vault/mod.rs:63`).
- Produces:
  - `fs::write_temp` retries on `ErrorKind::AlreadyExists` with the next
    counter value, up to 64 attempts, then returns the error. `backup_of`
    does the same.
  - The `.burrow-{pid}-{n}.tmp` name format stays the same. Leftovers are not
    swept (rectification spec §4, D10).

- [x] **Step 1: Write the failing tests**

```rust
// crates/burrow-core/tests/markdown.rs
#[test]
fn bmp_embed_is_an_image_like_the_vault_says() {
    let m = parse("![[scan.bmp]]");
    assert!(
        matches!(&m.widgets[..], [Widget::Image { source: ImageSource::Embed(s), .. }] if s == "scan.bmp"),
        "{:?}",
        m.widgets
    );
}
```

```rust
// crates/burrow-core/tests/fs.rs
#[test]
fn a_leftover_temp_file_doesnt_block_the_next_save() {
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join("Note.md");
    std::fs::write(&note, "old").unwrap();
    // Leftovers a crash in an earlier run with this PID could have left.
    // The counter is process-wide and other tests advance it, so cover
    // every value this test binary can reach.
    for n in 0..256 {
        let name = format!(".burrow-{}-{n}.tmp", std::process::id());
        std::fs::write(dir.path().join(name), "stale").unwrap();
    }
    for i in 0..8 {
        write_atomic(&note, &format!("new {i}")).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "new 7");
}
```

- [x] **Step 2: Run them.** Run
  `cargo test -p burrow-core --test markdown bmp_embed` and
  `cargo test -p burrow-core --test fs a_leftover`. Expected: both FAIL. The
  first finds no widget, and the second fails with `AlreadyExists`.
- [x] **Step 3: Fix the parser.** Delete `parse.rs`'s `IMAGE_EXTENSIONS`
  and call `crate::vault::is_image_path` (or its extension check) at
  `:163-166`.
- [x] **Step 4: Retry on collision.** Add the `AlreadyExists` retry to
  `write_temp` and `backup_of`. Share one private helper between them rather
  than writing the loop twice.
- [x] **Step 5: Verify.** Run `cargo test -p burrow-core`. Expected: PASS.
- [x] **Step 6: Commit.** Make two commits:
  - `fix(core): embeds use the vault's image extensions (SA-D4, ED-11)`
  - `fix(core): a leftover temp name no longer fails the save (SA-D10, FILE-02)`

### Task 10: App defects: switcher suffix, tree middle-click, dotted links pinned

**Findings:** D11, D9, D5.

**Files:**
- Modify: `crates/burrow/src/app/quick_switcher.rs:130-136`
- Create: `crates/burrow/src/app/click.rs`
- Modify: `crates/burrow/src/app/sidebar.rs:1210-1232`,
  `crates/burrow/src/app/search_view.rs:478-509`,
  `crates/burrow/src/app/tag_view.rs:233-258`, `crates/burrow/src/app/mod.rs`
- Test: inline tests in `quick_switcher.rs`, `click.rs` and `follow.rs`

**Interfaces:**
- Produces (`click.rs` imports `relm4::gtk` like its neighbours):
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub(crate) enum OpenKind { Here, NewWindow }`
  - `pub(crate) fn open_kind(button: u32, mods: gdk::ModifierType) -> Option<OpenKind>`.
    Button 1 with no modifiers gives `Here`. Button 1 with Ctrl, or
    button 2, gives `NewWindow`. Anything else gives `None`.
- The tree, search and tag row gestures use `set_button(0)` and `open_kind`.
  Search and tag keep their action prefixes. This removes the copied gesture
  bodies that F18 (R5) would otherwise merge.

- [x] **Step 1: Write the failing tests**

```rust
// quick_switcher.rs, in mod tests
#[test]
fn named_note_strips_md_in_any_case() {
    let notes: Vec<PathBuf> = ["Plan.md"].map(PathBuf::from).into();
    assert_eq!(named_note(&notes, "Plan.Md"), Some(Path::new("Plan.md")));
    assert_eq!(named_note(&notes, "plan.mD"), Some(Path::new("Plan.md")));
}
```

```rust
// click.rs
#[cfg(test)]
mod tests {
    use super::*;
    use gtk::gdk::ModifierType as M;

    #[test]
    fn middle_click_and_ctrl_click_open_a_new_window() {
        assert_eq!(open_kind(1, M::empty()), Some(OpenKind::Here));
        assert_eq!(open_kind(1, M::CONTROL_MASK), Some(OpenKind::NewWindow));
        assert_eq!(open_kind(2, M::empty()), Some(OpenKind::NewWindow));
        assert_eq!(open_kind(3, M::empty()), None);
    }
}
```

```rust
// follow.rs, in mod tests: the §20 rule, pinned
#[test]
fn a_dotted_target_that_looks_like_an_extension_creates_nothing() {
    let at = |t: &str| plan_of("x.md", link(LinkKind::Wiki, t, None));
    assert_eq!(at("2026.Q1"), Plan::Missing("2026.Q1".into()));
    assert_eq!(at("Mr.Smith"), Plan::Missing("Mr.Smith".into()));
}
```

- [x] **Step 2: Run them.** Expected:
  - the switcher test FAILS
  - the click test FAILS to compile, because `open_kind` doesn't exist yet
  - the follow test PASSES. It pins today's behaviour, which is the point.
- [x] **Step 3: Implement.**
  - Strip the `.md` suffix case-insensitively. Check for an existing helper
    first: `follow::title_of_target` already does this with
    `eq_ignore_ascii_case`, so reuse it, or lift it into one function both
    call.
  - Add `click.rs`, and switch the three row gestures to it. Fix the
    search-row comment so it is true.
- [x] **Step 4: Add the §20 entry:**
  - "**Dotted wikilinks.** An unresolved target whose last dot is followed
    by 1–5 letters or digits, at least one a letter, is a file name with an
    extension, so `[[2026.Q1]]` and `[[Mr.Smith]]` get "Couldn't find" and
    create nothing. Kept on purpose (Ben, 2026-12-13)."
- [x] **Step 5: Verify.** `make container-check` passes. In the Xvfb
  container, use `tools/xvfb/app.sh` and an `xdotool click 2` on a tree row,
  then confirm with `import` that a second window opened.
- [x] **Step 6: Commit.** Make two commits:
  - `fix(app): quick switcher strips .md in any case; middle-click opens tree rows in a new window (SA-D11, SA-D9, WIN-01, VLT-07)`
  - `test(app): pin the dotted-wikilink rule (SA-D5, LINK-05)`, together
    with the §20 entry

### Task 11: Add property stores the type only when the add goes in

**Findings:** D2.

**Files:**
- Modify: `crates/burrow/src/properties/mod.rs:800-860` (`add_property`,
  `connect_edit`'s handler type)
- Modify: `crates/burrow/src/app/window/pane.rs:744-760` (the edit handler
  returns whether it applied)
- Test: the GTK test group in `crates/burrow/src/properties/mod.rs`'s tests.
  Follow the one-`#[test]`-calls-many pattern at `app/sidebar.rs:2294-2305`,
  since GTK initialises on one thread only.

**Interfaces:**
- Changes: the handler registered with `PropertiesBlock::connect_edit`
  becomes `Fn(PropEdit) -> bool`, where `true` means applied. The one
  production caller (`pane.rs`) returns `apply_property_edit(..).is_ok()`
  after its existing refusal handling.
- Required behaviour:
  - When core refuses the add (KeyTaken, BadInput, Stale), the vault's
    stored types are unchanged.
  - When the types file can't be written, the add doesn't happen either,
    and the popover shows the same message as today.
  - A successful add stores the type, as today.
- Mechanism: remember the stored type before the add. If the handler
  returns `false`, put the previous type back through the same `Lookup`
  (`set_type`), or clear it if there was none. If `Lookup` has no way to
  clear a type, add `clear_type: Box<dyn Fn(&str) -> Result<(), String>>`
  beside `set_type`. Its app implementation sits in
  `crates/burrow/src/app/vault/properties.rs` next to `store_type`.

- [x] **Step 1: Write the failing test.** It builds a `PropertiesBlock` on a
  note `---\na: 1\n---\n`, with:
  - a `Lookup` whose `set_type` and `clear_type` record their calls into a
    `RefCell<Vec<…>>` (shape it the way the existing test helpers build
    blocks)
  - an edit handler that returns `false`

  It calls `add_property("b", PropType::Date)` and asserts that the recorded
  calls leave `b` with no stored type: no calls, or a set followed by a
  clear.
- [x] **Step 2: Run it** in the container. Expected: FAIL, because
  `set_type("b", Date)` is recorded and never undone.
- [x] **Step 3: Implement** as described in Interfaces.
- [x] **Step 4: Verify.** `make container-check` passes.
- [x] **Step 5: Commit.**
  `fix(properties): a refused add leaves the vault's property types alone (SA-D2, PROP-03, PROP-04)`

### Task 12: Image textures follow the files on disk

**Findings:** D3.

**Files:**
- Modify: `crates/burrow/src/editor/overlays.rs:589-631` (`texture`)
- Modify: `crates/burrow/src/editor/links.rs:145-150` (`links_changed`)
- Modify: `crates/burrow/src/editor/mod.rs:131` (cache field)
- Test: a fidelity check in `crates/burrow/src/dev/fidelity.rs`, beside the
  existing image check that calls `image_fits` (around `:2912`)

**Interfaces:**
- Required behaviour:
  - When the vault reports a catalog change, cached textures are dropped and
    re-decoded on next use.
  - A decode that finishes after its entry was dropped doesn't put a stale
    texture back: the job checks a generation number taken when it started.
- Step 1 decides whether "an image edited in place" is in scope. Only
  catalog changes are promised here.

- [x] **Step 1: Find out what the watcher reports.** Read
  `burrow-core/src/vault/watch.rs` and the app's catalog plumbing to see
  whether a modified (not added or removed) non-note file reaches the
  editor.
  - If it does, the same invalidation covers it.
  - If it doesn't, don't add watcher plumbing in R1. Record "an image
    replaced in place under the same name still needs a reopen" in the
    plan's As built section and tell Ben at the checklist.
- [x] **Step 2: Write the failing fidelity check.**
  1. Write `a.png` as a 10×10 image.
  2. Load a note with `![[a.png]]`.
  3. Replace `a.png` with a 200×200 image under a new name and rename it
     over the old one, so the catalog changes.
  4. Trigger the editor's links-changed path the way the existing checks
     trigger catalog changes.
  5. Wait for the decode, using the condition-wait helper the file already
     has.
  6. Assert that the reported image size changed.

  Run `make container-fidelity` (or `tools/xvfb/run.sh --fidelity
  build/fixtures/r1.md`). Expected: FAIL.
- [x] **Step 3: Implement.** Add a `texture_generation: Cell<u64>` beside
  `textures`. `links_changed` clears `textures` and bumps the generation.
  The decode future drops its result when the generation moved.
- [x] **Step 4: Verify.** The fidelity set passes, and the bench shows no
  regression (`make container-fidelity`, then the PERF-01 bench via
  `tools/xvfb/run.sh --release --bench`).
- [x] **Step 5: Commit.**
  `fix(editor): image textures are dropped when the vault's files change (SA-D3, ED-11)`

### Task 13: Date picker without invented dates or hand-declared FFI; folder count off the main thread

**Findings:** F84, F87.

**Files:**
- Modify: `crates/burrow/src/properties/date.rs:155-215`,
  `crates/burrow/Cargo.toml` (`libc = "0.2"`, already in the lockfile via
  core)
- Modify: `crates/burrow/src/app/window/mod.rs:2945-2960`,
  `crates/burrow-core/src/trash.rs:107-118` (read only, unless the count
  needs a `Send` signature)

**Interfaces:**
- `today()` uses `glib::DateTime::now_local()`. If that fails, it falls back
  to `now_utc()` instead of an invented 2026-01-01.
- The week start uses `libc::setlocale` and `libc::nl_langinfo`. The
  `_NL_TIME_*` item values stay as named constants only if the `libc` crate
  doesn't export them, each with a comment citing glibc's `langinfo.h`.
- Trashing a folder:
  - counts on `gio::spawn_blocking`, and presents the confirmation from the
    result on the main thread
  - an unreadable subfolder keeps today's refusal text
  - the window stays responsive while counting, and a second trash request
    during a count is ignored

- [x] **Step 1: Date picker.** Replace the fallback and the extern block. The
  existing date tests cover parsing; add one inline test that
  `locale_week_start()` returns a weekday under the `C` locale.
- [x] **Step 2: Folder count.** Move it to a worker as described in
  Interfaces. Check: in the Xvfb container, trash a folder from the
  fixture vault (`tools/xvfb/vaults/Notes`) through the sidebar menu, and
  confirm the dialog shows the right count. Use the
  `tools/xvfb/drive.sh` pattern.
- [x] **Step 3: Verify.** Run `make container-check` and
  `make container-fidelity`.
- [x] **Step 4: Commit.** Make two commits:
  - `fix(properties): date picker uses GLib's date and libc's declarations (SA-F84, PROP-02)`
  - `fix(app): count a folder's files off the main thread before trashing it (SA-F87, NOTE-07)`

### Task 14: Close-out

- [x] **Step 1: Run every check.**
  - `make container-check`
  - `make container-fidelity`
  - the release bench
  - `cargo clippy -p burrow --no-default-features -- -D warnings`

  Push the branch and confirm CI is green.
- [x] **Step 2: Tick the ledger.** Tick each R1 finding in
  `docs/superpowers/plans/2026-12-13-burrow-rectification.md` whose fix
  landed, and tick this plan's steps.
- [x] **Step 3: Write the As built section** below. Cover deviations, Task
  12's in-place-image finding, and anything waived with its reason.
- [x] **Step 4: Hand Ben the checklist below.** Fix what he reports.

## Ben's checklist (R1)

Most of R1 can't be seen, so this list is short. Use a release build
(`make build`) or the Flatpak.
1. **Help and version.** `burrow --help` prints GApplication help, and
   `burrow --version` prints 0.1.0. Neither opens a window.
2. **Middle-click.** Middle-clicking a note in the sidebar tree opens it in a
   new window, as it already does for search and tag rows.
3. **Quick switcher.** Typing `Plan.Md` and pressing Ctrl+Enter opens
   `Plan.md`, and doesn't offer to create `Plan.Md.md`.
4. **`.bmp` embeds.** A note with `![[something.bmp]]` shows the image.
5. **Images after a vault change.** Put a broken or half-copied image in the
   vault, embed it in a note (it shows the broken placeholder), then replace
   it with a good copy and create any other file in the vault: the note
   shows the picture without a reopen. Known limit (As built): editing an
   image in place under the same name, with no other vault change, still
   needs a reopen.
6. **Add property.** Add a property with a type to a note, then try adding a
   name the note already has in its front matter. The refusal toast shows,
   and other notes' properties of that name keep their type.
7. **Trash a folder.** Trashing a large folder doesn't freeze the window, and
   the count is right.
8. **Store copy.** The metainfo description reads correctly in GNOME
   Software or `appstreamcli`.

## As built

R1 landed on `r1-quick-wins` (draft PR #3), 2026-12-13. All 28 R1 findings
are fixed; CI (`check`, both Flatpak builds) is green. Every task passed a
task review, the branch passed a whole-branch review, and its fix wave
passed a re-review.

**Deviations from the plan**
- **Task 2:** Docker's `--user uid:gid` gives a uid with no passwd entry,
  and `dbus-run-session` refuses to start without one (CI failed). With
  Docker the container now starts as root, and `packaging/as-user.sh` adds
  passwd/group entries, then drops to the invoking user with `setpriv`.
  Podman keeps `--userns=keep-id`.
- **Task 4:** probes that touch fields private to their own module (callout,
  complete, links, attach, tables, writing, insert menu, overlays, tags)
  sit in a `#[cfg(feature = "dev")]` block at the end of that file, not in
  `editor/probe.rs`. `editor/mod.rs` went from 70 `pub fn`s to 25.
- **Task 8:** AGENTS.md was left alone. `main`'s rewrite (PR #2) had
  already removed the stale text. Dev-harness *output strings* that still
  mention tasks or milestones (`bench.rs`, `code.rs`, `layout.rs`,
  `spell.rs`) stay until R2 rewrites the harness.
- **Task 9:** the plan's leftover range `0..256` couldn't work with a
  64-attempt retry cap; the test plants `0..60` and asserts the leftovers
  are untouched. New-note creation (`fs::create_new`) goes through the same
  collision retry.
- **Task 11:** a refused Add property restores the exact raw `types.json`
  entry it replaced (unknown type names included), and nothing when the
  store wrote nothing. The first version restored from in-memory state and
  could delete an entry Obsidian had just written; the final review caught
  that. GTK initialises on one thread per test binary, so the crate's one
  GTK `#[test]` is now `widgets_with_a_display` in `main.rs`, which calls the
  sidebar and properties groups. The M3 plan's
  `cargo test -p burrow expansion_survives` command no longer matches a test.
- **Task 12:** a catalog change marks cached textures stale (a generation
  number) rather than emptying the cache. Each picture is decoded again when
  next shown and keeps the old picture until the new one lands, so the page
  doesn't jump. A decode that started before the change is discarded.
  - Editing an image **in place** under the same name doesn't reach the
    editor (no catalog change): it needs a reopen or another vault change.
    No watcher plumbing was added.
  - Catalog changes also fire on heading and alias edits, so saving after
    one re-decodes the images near the screen (off the main thread). A cheap
    later fix: skip the re-decode when the file's mtime and size match.
- **Task 13:** `libc` doesn't export the two `_NL_TIME_*` items, so they
  stay named constants citing glibc's `langinfo.h`. The folder count runs on
  `gio::spawn_blocking`; an empty folder is trashed only if it is still the
  one counted, otherwise it is counted again.
- **Task 5:** `--help` and `--version` are GApplication's. A stray argument
  (e.g. a file path) now fails with GApplication's option error.

**Known and accepted**
- `cargo test -p burrow --no-default-features` doesn't compile: the tests
  use dev-gated probes. Tests run with default features; clippy checks the
  release configuration.
- While one folder is being counted, a Move to Trash of another folder in
  the same window is ignored.
- One process slip: during Task 4 an implementer ran `make check` (with the
  GTK tests) on the host desktop session once. It exited 0 and no window was
  reported; every other run used the container.

**Deferred to later milestones:** stricter collision tests for
`create_new`/`backup_of` (R2); `required-features` on core's fixture test
targets (R2); the minor review notes kept in the SDD ledger.

