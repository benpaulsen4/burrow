# Burrow CI Efficiency Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** CI and Release use fewer Actions minutes and finish sooner, with no check removed, before the repository goes public.

**Architecture:**
- **Fewer runs.** A new push to a pull request cancels the run it replaces, docs-only changes skip CI, and Release runs on fewer pull requests.
- **Shorter runs.** CI keeps one job. It restores compiled dependencies from a cache, compiles the core tests once, and runs the eight app checks (six fidelity files, layout, accessibility) side by side after one shared build.
- **The Makefile stays the place where checks are defined.** The workflows only call it, so a developer runs the same thing as CI.
- **Release builds in Flathub's prebuilt GNOME 51 image,** if measurement shows that it's faster.

**Tech Stack:** GitHub Actions, GNU Make 4.4, Docker (CI) and Podman (local), cargo, Xvfb, flatpak-builder.

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`, §17 (testing) and VLT-09 (packaging). Nothing here changes what the user sees or touches data, so §20 needs no entry.

## Global Constraints

- Third-party actions are pinned to a full commit hash with the version in a comment. Images are pinned by digest.
- Workflows keep `permissions: contents: read` by default. No job that runs on a pull request uses a secret.
- `make container-check`, `container-fidelity`, `container-layout` and `container-a11y` keep working under the same names.
- `build/fidelity-<name>.log` keeps its name and format: `tools/xvfb/fidelity-names.sh` reads it.
- The app runs only in the container, never on a desktop session.
- Don't push, open the pull request or merge until the maintainer asks.
- Commit messages name requirement IDs and end with `Co-Authored-By: Claude Code <noreply@anthropic.com>`.

---

## Where the time goes now

Measured on CI run 51069471719 (2 CPUs, about 22 minutes) and the Release run on the same pull request.

| Part | Now | What changes it |
|---|---|---|
| Build image, from cache | 82 s | nothing here |
| Check | 574 s | cache (Task 4); 62 s of repeated core tests (Task 2) |
| Fidelity, layout, accessibility | 656 s, about 588 s of it running the app | side by side (Task 3); one build instead of three |
| Release: Flatpak tools and SDK | 118 s (x86_64), 133 s (arm64) | prebuilt image (Task 5) |
| Release: package build | 244 s, 108 s | nothing here |

**Expected result, not measured:** a warm CI run of about 12 minutes on today's 2-core runners, and 7–9 minutes on the 4-core runners a public repository gets.

## Rulings in this plan (for Ben's approval with the plan)

- **Only pull request runs are ever cancelled.** Runs on `main`, on tags and started by hand always finish. A cancelled run on `main` could hide which merge broke it, and a cancelled tag run could leave a half-made release.
- **Two documents still trigger CI.** `docs/spike/home-server.md` is a test fixture, and a test reads the v1 spec's shortcut table. Everything else under `docs/` and `design/`, and the Markdown files at the root, skips CI. The sample vault's Markdown under `tools/` doesn't skip.
- **A docs commit on a pull request that also changes code still runs CI.** GitHub compares the whole pull request, not the last push.
- **If CI becomes a required check later, the docs skip must change.** GitHub leaves a skipped required workflow pending, which blocks the merge.
- **Release no longer runs for `Makefile` or `Cargo.lock` changes.** A broken `make install` is still caught by CI's install test, but a broken `make flatpak`, or a new crate that won't build in the sandbox, would first show at the tag. Before merging one of those, start a dry run: `gh workflow run release.yml --ref <branch>`.
- **The second core test run becomes a clippy run.** `burrow-core` without its `fixture` feature must still compile, tests included, and clippy checks that. The tests themselves already ran in the workspace run.
- **The parallel checks are kept only if they are stable:** five clean runs in a row limited to 2 CPUs. Otherwise CI uses `UI_JOBS=1`, which still saves two of the three builds.
- **The prebuilt Flatpak image is kept only if it saves at least 30 seconds on both architectures.** It is a 2.1 GB download, against roughly 85 seconds of tools and GNOME SDK installs that it replaces, and the Rust extension still has to be installed. The gain may be small or nothing.
- **The prebuilt image also changes what releases depend on.** Its SDK is frozen at the pinned digest until someone bumps it, and Flathub may delete old digests, which would fail a release build until the pin is bumped. Today every build gets the current GNOME 51 SDK.
- **One branch and one pull request.** Each push costs a full CI run, so the work is proven locally first.

## Cost of proving it on GitHub

| Run | Rough minutes |
|---|---|
| First pull request run, cold cache | 20 |
| Second pull request run, warm cache | 12 |
| Release dry run, both architectures, each time | 14 |
| `main` after the merge, cold because it can't see a pull request's cache | 20 |

That is about 65 minutes with one Release run and 80 with two. By the 2026-12-22 estimate, 120–145 minutes were left until January 1, with one `main` run of about 22 still to come out of that. It fits if nothing else uses CI much. Pushing on or after January 1, or once the repository is public, removes the limit.

## File map

| File | Task | Purpose |
|---|---|---|
| `.github/workflows/ci.yml` | 1, 3, 4 | triggers, one app-check step, dependency cache |
| `.github/workflows/release.yml` | 1, 5 | triggers, prebuilt image |
| `Makefile` | 2, 3, 4, 5 | core clippy, parallel app checks, pruning, split Flatpak target |
| `README.md` | 3 | names `make container-ui` |

## Tasks

### Task 1: Run less often (§17, VLT-09)

**Files:**
- Modify: `.github/workflows/ci.yml:3-10`
- Modify: `.github/workflows/release.yml:8-21`

**Interfaces:**
- Consumes: nothing.
- Produces: nothing later tasks rely on.

- [ ] **Step 1: Create the branch and commit this plan**

```bash
git switch -c ci-efficiency
git add docs/superpowers/plans/2026-12-23-burrow-ci-efficiency.md
git commit -m "docs: the plan for faster CI and Release runs (§17, VLT-09)

Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

- [ ] **Step 2: Replace CI's triggers**

In `.github/workflows/ci.yml`, replace everything from `on:` up to, but not including, `jobs:` with:

```yaml
# Documentation alone doesn't run the checks, except the two documents that
# tests read. The last pattern that matches a file wins, so order matters.
# Never skip every *.md: tools/xvfb/vaults holds the checks' sample notes.
on:
  push:
    branches: [main]
    paths: &code
      - '**'
      - '!docs/**'
      - '!design/**'
      - '!*.md'
      - docs/spike/home-server.md
      - docs/superpowers/specs/2026-11-08-burrow-v1-design.md
  pull_request:
    paths: *code

# A new push to a pull request cancels the run it replaces. Every other run
# has a group of its own, so it always finishes.
concurrency:
  group: ${{ github.workflow }}-${{ github.event.pull_request.number || github.run_id }}
  cancel-in-progress: true

# Read-only by default; nothing here needs to write to the repository.
permissions:
  contents: read
```

- [ ] **Step 3: Narrow Release's pull request trigger**

In `.github/workflows/release.yml`, replace lines 8–21 (from `# A change to the packaging` through `contents: read`) with:

```yaml
  # A change to the packaging builds both arches too, so a broken release is
  # found on the pull request. It never signs or publishes, and the build job
  # uses no secrets. Makefile and Cargo.lock changes don't run it: when one
  # could break the Flatpak, start a manual run on the branch.
  pull_request:
    paths:
      - packaging/flatpak/**
      - .github/workflows/release.yml
      - data/*.xml
      - data/*.desktop

# A new push to a pull request cancels the run it replaces. Tags and manual
# runs have a group of their own, so a release is never cancelled.
concurrency:
  group: ${{ github.workflow }}-${{ github.event.pull_request.number || github.run_id }}
  cancel-in-progress: true

permissions:
  contents: read
```

- [ ] **Step 4: Check the workflows**

```bash
podman run --rm -v "$PWD:/repo:ro" -w /repo docker.io/rhysd/actionlint:latest -color
```

Expected: no output, exit 0. If this actionlint rejects the `&code` anchor, which GitHub supports, write the list out under both events instead.

- [ ] **Step 5: Check that no other test reads a document**

```bash
grep -rnE 'include_str!|include_bytes!|read_to_string|fs::read\(' crates --include='*.rs' | grep -E 'docs/|design/|README|AGENTS'
grep -nE 'docs/|design/' Makefile packaging/*.sh packaging/flatpak/*.sh
```

Expected: only `docs/spike/home-server.md` and the v1 spec. Add any other file found to the end of the `paths` list.

- [ ] **Step 6: Commit**

```bash
git add .github/workflows/ci.yml .github/workflows/release.yml
git commit -m "ci: new pushes cancel old runs, docs-only changes skip CI, Release runs on fewer changes (§17, VLT-09)

Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

### Task 2: Run the core tests once (§17)

**Files:**
- Modify: `Makefile:79-89`

**Interfaces:**
- Consumes: nothing.
- Produces: `make check`, with the same name and a shorter recipe.

- [ ] **Step 1: Replace the second test run**

In the `check` recipe, delete this line:

```make
	$(CARGO) test -p burrow-core --no-default-features --locked
```

and add this one directly after the `clippy -p burrow --no-default-features` line:

```make
	$(CARGO) clippy -p burrow-core --no-default-features --all-targets --locked -- -D warnings
```

- [ ] **Step 2: Prove that it still catches what the old line caught**

The old line failed if core code or tests used the `fixture` module without its feature. Add this to the end of `crates/burrow-core/src/lib.rs`, using the module named beside the `cfg` at line 9 (`fixture` below):

```rust
pub use fixture as _probe;
```

Run: `cargo clippy -p burrow-core --no-default-features --all-targets --locked -- -D warnings`
Expected: FAIL with an unresolved import. Then restore the file with `git restore crates/burrow-core/src/lib.rs` and run it again.
Expected: PASS.

- [ ] **Step 3: Run the checks and commit**

Run: `make container-check`
Expected: exit 0, with the core tests listed once.

```bash
git add Makefile
git commit -m "build: make check compiles the core without its fixture feature instead of testing it twice (§17)

Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

### Task 3: Run the app checks side by side (§17, WIN-04, ED-23)

**Files:**
- Modify: `Makefile:27-31` (`CONTAINER_RUN`), `Makefile:39` (`.PHONY`), `Makefile:125-213` (the app checks)
- Modify: `.github/workflows/ci.yml` (the last three steps)
- Modify: `README.md:110`

**Interfaces:**
- Consumes: nothing.
- Produces: `make container-ui` (all eight checks); `UI_JOBS` (how many run at once); `CONTAINER_FLAGS` (extra options for the container's `run`).

- [ ] **Step 1: Record today's check names**

```bash
make container-fidelity && tools/xvfb/fidelity-names.sh build > build/names-before.txt
wc -l build/names-before.txt
```

Expected: exit 0 and over 2,000 lines.

- [ ] **Step 2: Add the container options hook**

Replace the `CONTAINER_RUN` definition with:

```make
# Extra options for the container, such as --cpus=2 to match a CI runner.
CONTAINER_FLAGS ?=
CONTAINER_RUN = $(CONTAINER) run --rm $(CONTAINER_USER) $(CONTAINER_FLAGS) -v $(CURDIR):/src -w /src \
	-e HOME=/src/build/home \
	-e CARGO_HOME=/src/build/cargo-home \
	-e CARGO_TARGET_DIR=/src/build/container-target \
	-e CARGO_INCREMENTAL \
	$(IMAGE)
```

`-e CARGO_INCREMENTAL` without a value passes the variable only if it's set. Task 4 sets it in CI.

- [ ] **Step 3: Replace the app checks**

Replace everything from the comment `# The fidelity checks (§17) on a virtual display` through the `container-a11y` recipe with:

```make
# The app checks: fidelity (§17), the layout probe (WIN-04) and the
# accessibility audit (ED-23), each on a virtual display of its own. Run them
# where Xvfb and dbus exist: `make container-ui` runs them all, and
# container-fidelity, container-layout and container-a11y run one kind.
#
# Each run-* target is one launch of the app, with its own HOME, log and
# display, so any of them can run at the same time. They expect the binary to
# be built already; the ci-* targets build it once and then start them.
# How many run at once:
UI_JOBS ?= $(shell nproc)
# -k runs every check even if one fails; -Otarget keeps their output apart.
UI_MAKE = $(MAKE) -k -j$(UI_JOBS) -Otarget --no-print-directory
# -d lets Xvfb pick a free display itself: -a can hand two simultaneous
# starts the same number.
XVFB := xvfb-run -d -s '-screen 0 1100x1100x24'

FIDELITY_DIR := build/fixtures
# Slowest first, so a long file isn't left running alone at the end.
FIDELITY_FILES := $(FIDELITY_DIR)/long-5000.md $(FIDELITY_DIR)/r1.md docs/spike/home-server.md \
	$(FIDELITY_DIR)/spacing.md $(FIDELITY_DIR)/eof-callout.md $(FIDELITY_DIR)/eof-quote.md
FIDELITY_RUNS := $(patsubst %,run-fidelity-%,$(basename $(notdir $(FIDELITY_FILES))))

# Everything the app writes goes under build/fidelity-home, never $(HOME).
FIDELITY_HOME := $(CURDIR)/build/fidelity-home
# A hang guard per file, in seconds, not a check: three times the slowest
# fixture (long-5000, 273 s on the GitHub runner), rounded up to a minute.
FIDELITY_TIMEOUT ?= 840

.PHONY: ci-binary ci-fixtures run-layout run-a11y $(FIDELITY_RUNS)

ci-binary:
	mkdir -p build
	$(CARGO) build --release --locked -p burrow

ci-fixtures:
	$(CARGO) run -q --locked -p burrow-core --example fixtures -- $(FIDELITY_DIR)

$(FIDELITY_RUNS): run-fidelity-%:
	@home=$(FIDELITY_HOME)/$*; log=build/fidelity-$*.log; \
	mkdir -p $$home/config/gtk-4.0 $$home/data $$home/state $$home/cache; \
	printf '[Settings]\ngtk-decoration-layout=:close\n' > $$home/config/gtk-4.0/settings.ini; \
	rc=0; t0=$$(date +%s); \
	$(XVFB) env GDK_BACKEND=x11 NO_AT_BRIDGE=1 GSK_RENDERER=cairo \
		XDG_CONFIG_HOME=$$home/config XDG_DATA_HOME=$$home/data \
		XDG_STATE_HOME=$$home/state XDG_CACHE_HOME=$$home/cache \
		TZ=$${TZ:-UTC} timeout $(FIDELITY_TIMEOUT) dbus-run-session -- \
		$(TARGET_DIR)/release/burrow --fidelity $(filter %/$*.md,$(FIDELITY_FILES)) > $$log 2>&1 || rc=$$?; \
	t1=$$(date +%s); \
	pass=$$(grep -c '^PASS' $$log); nfail=$$(grep -c '^FAIL' $$log); skip=$$(grep -c '^SKIP' $$log); \
	echo "$*: $$pass pass, $$nfail fail, $$skip skip, $$((t1 - t0)) s"; \
	if [ $$rc -ne 0 ] || [ $$nfail -ne 0 ] || [ $$pass -eq 0 ]; then \
		echo "$*: FAILED (exit $$rc)"; grep '^FAIL' $$log; tail -n 40 $$log; exit 1; \
	fi

# The layout probe and the audit run on a copy of the sample vault, in a
# throwaway HOME under build/, and fail on the app's exit status.
SAMPLE_VAULT := tools/xvfb/vaults/Notes
# A hang guard, in seconds, not a check.
PROBE_TIMEOUT ?= 600

# Sets up $(1) as a throwaway HOME holding a copy of the sample vault as the
# last vault, with the window's close button as its only decoration.
define probe_home
rm -rf $(1); mkdir -p $(1)/config/glib-2.0/settings $(1)/config/gtk-4.0 $(1)/data $(1)/state $(1)/cache
cp -r $(SAMPLE_VAULT) $(1)/Notes
printf '[Settings]\ngtk-decoration-layout=:close\n' > $(1)/config/gtk-4.0/settings.ini
printf "[tech/benpaulsen/Burrow]\nlast-vault='%s'\nrecent-vaults=['%s']\n" $(1)/Notes $(1)/Notes > $(1)/config/glib-2.0/settings/keyfile
endef

LAYOUT_HOME := $(CURDIR)/build/layout-home
A11Y_HOME := $(CURDIR)/build/a11y-home

run-layout:
	$(call probe_home,$(LAYOUT_HOME))
	$(XVFB) env GDK_BACKEND=x11 NO_AT_BRIDGE=1 GSK_RENDERER=cairo \
		HOME=$(LAYOUT_HOME) XDG_CONFIG_HOME=$(LAYOUT_HOME)/config XDG_DATA_HOME=$(LAYOUT_HOME)/data \
		XDG_STATE_HOME=$(LAYOUT_HOME)/state XDG_CACHE_HOME=$(LAYOUT_HOME)/cache GSETTINGS_BACKEND=keyfile \
		TZ=$${TZ:-UTC} BURROW_LAYOUT_PROBE=1 timeout $(PROBE_TIMEOUT) dbus-run-session -- \
		$(TARGET_DIR)/release/burrow > build/layout.log 2>&1; rc=$$?; \
		grep -E '^LAYOUT(: FAIL| PROBE)' build/layout.log; \
		[ $$rc -eq 0 ] || { echo "layout probe FAILED (exit $$rc)"; tail -n 40 build/layout.log; exit 1; }

# The audit needs the accessibility bridge, so there is no NO_AT_BRIDGE here.
run-a11y:
	$(call probe_home,$(A11Y_HOME))
	$(XVFB) env GDK_BACKEND=x11 GSK_RENDERER=cairo \
		HOME=$(A11Y_HOME) XDG_CONFIG_HOME=$(A11Y_HOME)/config XDG_DATA_HOME=$(A11Y_HOME)/data \
		XDG_STATE_HOME=$(A11Y_HOME)/state XDG_CACHE_HOME=$(A11Y_HOME)/cache GSETTINGS_BACKEND=keyfile \
		TZ=$${TZ:-UTC} BURROW_A11Y_AUDIT=1 BURROW_A11Y_RUN=vault timeout $(PROBE_TIMEOUT) dbus-run-session -- \
		python3 -I tools/xvfb/a11y-audit.py -- $(TARGET_DIR)/release/burrow > build/a11y.log 2>&1; rc=$$?; \
		grep -E '^A11Y: (FAIL|LIMIT)|^A11Y AUDIT' build/a11y.log; \
		[ $$rc -eq 0 ] || { echo "accessibility audit FAILED (exit $$rc)"; tail -n 40 build/a11y.log; exit 1; }

ci-ui: ci-binary ci-fixtures
	$(UI_MAKE) $(firstword $(FIDELITY_RUNS)) run-a11y run-layout $(wordlist 2,99,$(FIDELITY_RUNS))

ci-fidelity: ci-binary ci-fixtures
	$(UI_MAKE) $(FIDELITY_RUNS)

ci-layout: ci-binary
	$(UI_MAKE) run-layout

ci-a11y: ci-binary
	$(UI_MAKE) run-a11y

# These keep the image's user: their runs write only under build/.
container-ui container-fidelity container-layout container-a11y: CONTAINER_USER =
container-ui container-fidelity container-layout container-a11y: container-%: image
	$(CONTAINER_RUN) make ci-$* UI_JOBS=$(UI_JOBS)
```

In the `.PHONY` line near the top, add `ci-ui container-ui`.

- [ ] **Step 4: Check that the same checks still run**

```bash
rm -f build/fidelity-*.log
make container-ui
tools/xvfb/fidelity-names.sh build | diff build/names-before.txt - && echo same
```

Expected: exit 0, eight result lines (six fidelity files, `LAYOUT PROBE`, `A11Y AUDIT`), then `same`.

- [ ] **Step 5: Check that a failure still fails, without stopping the others**

```bash
make container-fidelity FIDELITY_TIMEOUT=1; echo "exit $?"
make container-ui CONTAINER_FLAGS='-e PROBE_TIMEOUT=1'; echo "exit $?"
```

The first passes, because the Makefile doesn't hand `FIDELITY_TIMEOUT` to the container. That is today's behaviour, and the reason the second goes through the environment.
Expected from the second: `layout probe FAILED (exit 124)`, `accessibility audit FAILED`, all six fidelity results still printed, and a nonzero exit.

- [ ] **Step 6: Gate: measure on 2 CPUs, five times**

```bash
for i in 1 2 3 4 5; do
    start=$(date +%s)
    make container-ui CONTAINER_FLAGS=--cpus=2 UI_JOBS=2 > build/ui-$i.log 2>&1
    echo "run $i: exit $?, $(($(date +%s) - start)) s"
done
start=$(date +%s); make container-ui CONTAINER_FLAGS=--cpus=2 UI_JOBS=1 > build/ui-serial.log 2>&1
echo "serial: exit $?, $(($(date +%s) - start)) s"
```

Repeat the five runs with `--cpus=4 UI_JOBS=4`, for the public runners. Record all the times in "As built".

- **All ten parallel runs exit 0, and the 2-CPU runs take at most 80% of the serial time:** go on.
- **A check fails in a parallel run:** find out whether it shares something with another run (a file, a display, a bus name) and fix that. If it's only slower under load, don't loosen the check. Set CI to `UI_JOBS=1` in Step 7 and record it.
- **It passes but saves less than 20%:** also use `UI_JOBS=1` in Step 7.

- [ ] **Step 7: Use it in CI**

In `.github/workflows/ci.yml`, replace the Fidelity, Layout and Accessibility steps, comments included, with:

```yaml
      # The app checks, side by side on virtual displays: the editor's
      # fidelity checks, the adaptive-layout probe (WIN-04) and the
      # accessibility audit (ED-23).
      - name: App checks
        run: make container-ui CONTAINER=docker
```

If the gate said so, add `UI_JOBS=1` to the command.

- [ ] **Step 8: Name it in the README**

Under the `make container-fidelity` line, add:

```
make container-ui        # those, plus the layout and accessibility checks
```

- [ ] **Step 9: Commit**

```bash
git add Makefile README.md .github/workflows/ci.yml
git commit -m "ci: the fidelity, layout and accessibility checks share one build and run side by side (§17, WIN-04, ED-23)

Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

### Task 4: Cache the compiled dependencies (§17)

**Files:**
- Modify: `Makefile` (a `container-prune` target; `.PHONY`)
- Modify: `.github/workflows/ci.yml` (the job's environment and three steps)

**Interfaces:**
- Consumes: `-e CARGO_INCREMENTAL` in `CONTAINER_RUN` and the "App checks" step (Task 3).
- Produces: `make container-prune`.

- [ ] **Step 1: Add the prune target**

Add this after the app checks in the `Makefile`, and `ci-prune container-prune` to `.PHONY`:

```make
# Removes Burrow's own crates from the build cache and keeps the
# dependencies. CI does this before saving the cache, since every commit
# rebuilds Burrow anyway.
ci-prune:
	$(CARGO) clean --locked -p burrow -p burrow-core
	$(CARGO) clean --locked --release -p burrow -p burrow-core

container-prune: CONTAINER_USER =
container-prune: image
	$(CONTAINER_RUN) make ci-prune
```

- [ ] **Step 2: Rehearse the cache locally**

Two fresh worktrees stand in for two CI runs. Both appear as `/src` in the container, as they do in CI. This doesn't touch the main checkout's `build/`. They sit beside the checkout, not in `/tmp`, because each `build/` takes several gigabytes. The shell is POSIX (`bash`), not fish.

```bash
export CARGO_INCREMENTAL=0
repo=$PWD cold=$(realpath ..)/burrow-ci-cold warm=$(realpath ..)/burrow-ci-warm
git add -A && git commit -m "wip: prune target"
git worktree add --detach "$cold" && git worktree add --detach "$warm"
cd "$cold" && make container-check > cold.log 2>&1 && make container-ui >> cold.log 2>&1 && make container-prune
tar --zstd -cf "$cold.tar.zst" build/cargo-home/registry/index build/cargo-home/registry/cache build/container-target
du -h "$cold.tar.zst"
cd "$warm" && tar --zstd -xf "$cold.tar.zst"
time make container-check > warm.log 2>&1; echo "exit $?"
time make container-ui >> warm.log 2>&1; echo "exit $?"
grep -E '^ +(Compiling|Checking) ' warm.log | sort | uniq -c
```

Expected: both exit 0, and the last command lists only `burrow` and `burrow-core`. The archive should be under 1.5 GB. If dependencies are listed, run the build with `CARGO_LOG=cargo::core::compiler::fingerprint=info` to see why before going on. Record the size and the times.

- [ ] **Step 3: Clean up the rehearsal**

```bash
cd "$repo"
git worktree remove --force "$cold" && git worktree remove --force "$warm"
rm "$cold.tar.zst"
unset CARGO_INCREMENTAL
git reset --soft HEAD~1
```

If removing a worktree is refused because files belong to the container's user, use `podman unshare rm -r` on that worktree's `build` directory first.

- [ ] **Step 4: Add the cache to CI**

In `.github/workflows/ci.yml`, give the job an environment, directly under `runs-on: ubuntu-24.04`:

```yaml
    env:
      # Incremental files only help a second build in the same place.
      CARGO_INCREMENTAL: '0'
```

Add these steps between "Build the build environment" and "Check":

```yaml
      # The dependencies are compiled against the image's Rust and GTK, so a
      # change to any package in the image starts a new cache.
      - name: Identify the build environment
        id: image
        run: |
          docker run --rm burrow-build pacman -Q > "$RUNNER_TEMP/packages"
          echo "hash=$(sha256sum "$RUNNER_TEMP/packages" | cut -c1-16)" >> "$GITHUB_OUTPUT"

      # Pull requests can read main's cache but not each other's. After a
      # Cargo.lock change, the newest cache for the same image is the start.
      - name: Restore the compiled dependencies
        id: cargo
        uses: actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9 # v6.1.0
        with:
          path: |
            build/cargo-home/registry/index
            build/cargo-home/registry/cache
            build/container-target
          key: cargo-${{ runner.arch }}-${{ steps.image.outputs.hash }}-${{ hashFiles('Cargo.lock') }}
          restore-keys: cargo-${{ runner.arch }}-${{ steps.image.outputs.hash }}-
```

Add this as the job's last step:

```yaml
      # The cache is saved when the job ends, only if every check passed and
      # there was no exact match.
      - name: Keep only the dependencies in the cache
        if: steps.cargo.outputs.cache-hit != 'true'
        run: make container-prune CONTAINER=docker
```

- [ ] **Step 5: Lint and commit**

```bash
podman run --rm -v "$PWD:/repo:ro" -w /repo docker.io/rhysd/actionlint:latest -color
git add Makefile .github/workflows/ci.yml
git commit -m "ci: the compiled dependencies are cached between runs (§17)

Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

Expected: actionlint prints nothing.

### Task 5: Build the Flatpak in the prebuilt image (VLT-09)

This is its own commit, so it can be reverted alone if the gate in Task 6 fails.

**Files:**
- Modify: `Makefile:97-107`
- Modify: `.github/workflows/release.yml:52-69`

**Interfaces:**
- Consumes: nothing.
- Produces: `make flatpak-vendor` (needs cargo and the network) and `make flatpak-bundle` (needs flatpak-builder and the SDK). `make flatpak` still does both.

- [ ] **Step 1: Split the Makefile target**

Replace the `flatpak` target and its comment with the following, and add `flatpak-vendor flatpak-bundle` to `.PHONY`:

```make
# The Flatpak build has no network, so the crates are copied into vendor/
# first and travel into the sandbox with the rest of the source. The release
# workflow runs the two halves apart: its Flatpak image has no cargo.
flatpak: flatpak-vendor
	$(MAKE) flatpak-bundle

flatpak-vendor:
	$(CARGO) vendor --locked vendor > /dev/null

flatpak-bundle:
	mkdir -p dist
	flatpak-builder --force-clean --arch=$(ARCH) $(FLATPAK_BUILDER_FLAGS) \
		--state-dir=$(FLATPAK_DIR)/state --repo=$(FLATPAK_DIR)/repo \
		$(FLATPAK_DIR)/app packaging/flatpak/$(APP_ID).yml
	flatpak build-bundle --arch=$(ARCH) \
		--runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
		$(FLATPAK_DIR)/repo $(FLATPAK_BUNDLE) $(APP_ID) stable
```

- [ ] **Step 2: Check what the image has**

```bash
image=ghcr.io/flathub-infra/flatpak-github-actions@sha256:054452fe719c80961f921376e429917d9134e5068c3e011a0204a7a6f153cc3c
podman run --rm "$image" sh -c 'command -v make flatpak flatpak-builder; flatpak --version; flatpak remotes; flatpak list --columns=ref'
```

Expected: paths for all three tools, a `flathub` remote, and `org.gnome.Platform` and `org.gnome.Sdk` on branch 51. If `make` is missing, move `flatpak-bundle`'s commands into `packaging/flatpak/build-bundle.sh` and call that from both places.

- [ ] **Step 3: Use it in the release workflow**

In `release.yml`, replace the three steps "Install the Flatpak tools and SDK", "Build the package" and "Check the built tree" with:

```yaml
      # The image has no cargo, so the crates are fetched on the runner.
      - name: Fetch the crates
        run: |
          cargo --version
          make ${{ matrix.format }}-vendor

      # Flathub's image already has the Flatpak tools and the GNOME SDK. It is
      # pinned by digest, which also pins the SDK: when the pin is bumped, or
      # if Flathub deletes this digest, take the current one of the gnome-51
      # tag. --privileged is for the sandbox flatpak-builder makes inside it;
      # its FUSE mounts don't work in a container, so they are turned off.
      - name: Build and check the package
        env:
          FLATPAK_IMAGE: ghcr.io/flathub-infra/flatpak-github-actions@sha256:054452fe719c80961f921376e429917d9134e5068c3e011a0204a7a6f153cc3c # gnome-51
        run: |
          docker run --rm --privileged -v "$PWD:/src" -w /src "$FLATPAK_IMAGE" sh -euc '
            flatpak install --system --noninteractive flathub \
              org.freedesktop.Sdk.Extension.rust-stable//26.08
            make ${{ matrix.format }}-bundle FLATPAK_BUILDER_FLAGS=--disable-rofiles-fuse
            packaging/flatpak/test-build.sh build/flatpak/app'
```

- [ ] **Step 4: Run that build locally**

```bash
make flatpak-vendor
podman run --rm --privileged -v "$PWD:/src" -w /src "$image" sh -euc '
  flatpak install --system --noninteractive flathub org.freedesktop.Sdk.Extension.rust-stable//26.08
  make flatpak-bundle FLATPAK_BUILDER_FLAGS=--disable-rofiles-fuse
  packaging/flatpak/test-build.sh build/flatpak/app'
ls -l dist
```

Expected: `Flatpak build is as expected` and `dist/burrow-x86_64.flatpak`. This builds and inspects the Flatpak; it doesn't launch it.

- [ ] **Step 5: Lint and commit**

```bash
podman run --rm -v "$PWD:/repo:ro" -w /repo docker.io/rhysd/actionlint:latest -color
git add Makefile .github/workflows/release.yml
git commit -m "ci: Release builds the Flatpak in Flathub's prebuilt GNOME 51 image (VLT-09)

Co-Authored-By: Claude Code <noreply@anthropic.com>"
```

### Task 6: Prove it on GitHub

**Files:**
- Modify: this plan ("As built")

**Interfaces:**
- Consumes: everything above.
- Produces: the measured result.

- [ ] **Step 1: Run the full checks locally**

Run: `make container-check && make container-ui`
Expected: both exit 0.

- [ ] **Step 2: Ask the maintainer before pushing**

The push spends Actions minutes (see "Cost of proving it on GitHub"). Ask whether to push now or wait for January 1 or for the repository to be public.

- [ ] **Step 3: Push, open the pull request and read the cold run**

The pull request runs CI with an empty cache, and Release because `release.yml` changed. Record each step's time. Check that "Keep only the dependencies in the cache" ran and that the cache was saved:

```bash
gh cache list --key cargo-
```

- [ ] **Step 4: Gate: the Flatpak image**

Compare with a Release run from before this branch: tools and SDK install, package build and tree check together, for each architecture.

- **At least 30 seconds faster on both:** keep it.
- **Otherwise:** `git revert` Task 5's commit, and record the numbers.

- [ ] **Step 5: Write "As built" and push it as the warm run**

Fill in the section below and commit. The pull request also changes code, so this docs commit still runs CI, now with the cache. Check in the log that only `burrow` and `burrow-core` compile, and add the time to the pull request's description. The Release run repeats too.

- [ ] **Step 6: After the maintainer merges**

- `main`'s first run is cold and saves the cache that later pull requests use. Check that it did.
- On the next pull request with two quick pushes, check that the first run is cancelled.
- On the next docs-only pull request, check that no CI run starts.

## As built

Tasks 1–5 were built and checked locally on 2026-12-23. The branch was pushed on 2026-12-28 as pull request #14, once the repository was public. Task 5 was then reverted: the prebuilt image failed its gate.

### Local results

- **Whole branch:** `make container-check` and `make container-ui` pass at ef708b8, both from nothing and from the restored cache.
- **Same checks as before:** the 1,785 fidelity results (check names and PASS or SKIP) are identical to those from the old target.
- **A failure still fails:** with the layout probe and the audit forced to time out, the run exited 2 and the six fidelity files still finished.
- **Core clippy (Task 2):** it fails with E0432 when core code uses the fixture module without its feature, and passes on clean code.
- **actionlint:** one note, SC2035 on the `sha256sum *` step in `release.yml`, which was there before.

### Task 3's gate: passed, so CI uses `UI_JOBS`'s default

All ten parallel runs exited 0 with identical counts. Another session's fidelity checks were running at the same time, so the times are slightly pessimistic.

| Runs | Times |
|---|---|
| 2 CPUs, one at a time | 639 s |
| 2 CPUs, two at a time | 378, 350, 336, 342, 328 s |
| 4 CPUs, four at a time | 205, 193, 194, 195, 193 s |

On 4 CPUs the slowest file, long-5000 at about 195 s, sets the total. More CPUs won't help unless that file is split.

### Task 4's rehearsal, on 4 CPUs

| | No cache | Restored cache |
|---|---|---|
| `container-check` | 317 s | 91 s |
| `container-ui`, four at a time | 277 s | 243 s |

Only `burrow` and `burrow-core` were recompiled. Pruning takes the target directory from 4.2 GB to 2.0 GB, and the saved archive is 460 MB.

### Changes from the plan

- **FUSE was off in the Flatpak image.** `rofiles-fuse` failed in the container, so the workflow passed `FLATPAK_BUILDER_FLAGS=--disable-rofiles-fuse`. With that, the build passed `test-build.sh` on both architectures.

### Task 5's gate: failed, so the image is reverted

The older Release times came from the smaller runners a private repository gets. For a fair comparison, the Release run of pull request #13 was run again on the public ones. Each time covers fetching or installing the tools and SDK, the build and the tree check.

| | Installing the SDK, as before | Prebuilt image |
|---|---|---|
| x86_64 | 201 s | 242 s |
| arm64 | 196 s | 192 s |

Downloading the image takes 75–81 s and the Rust extension 16–18 s more, about what the normal installation takes. Each time is a single run, but nothing near the 30 s gate shows. The installation can be slow at times: it took 609 s on x86_64 for the v0.1.2 tag.

### CI on GitHub

| | Whole run | Check | App checks |
|---|---|---|---|
| `main` before this branch, 2 cores | 25 min | 659 s | 776 s |
| First run of the pull request, no cache, 4 cores | 13 min | 369 s | 319 s |

- Part of that gain is the larger runner, not this branch.
- The pruned cache was saved: 465 MB in 6 s.
- The run with the cache is the one that this commit starts. Its time is in the pull request's description.

### Still to check after the merge

- `main`'s first run saves the cache that later pull requests use.
- A second push cancels the run it replaces.
- A docs-only pull request starts no CI run.
