# Burrow Milestone 9: Packaging Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Burrow ships as a signed Flatpak for x86_64 and arm64. Each release builds from a version tag, lands as a draft GitHub release, and is published to Ben's Flatpak repository at flatpak.benpaulsen.tech beside Punchcard (VLT-09, §3).

**Architecture:**
- **Punchcard's conventions, copied rather than shared.** `~/source/punchcard` is the reference for everything in this milestone, and the files are copied into this repository with Burrow's names (the two repositories stay independent). That covers:
  - the Makefile
  - the Flatpak manifest with vendored crates
  - `check-version.sh`
  - the GitHub workflows, with their actions pinned to commits
  - the signing and repository scripts.
- **One Makefile drives everything.** It is the single place that lists the installed files: the binary, desktop file, metainfo, GSettings schema, icons and compiled translations. The Flatpak manifest calls `make install PREFIX=/app`.
- **libspelling is built in the manifest.** The GNOME 51 runtime has GtkSourceView 5.22, enchant (with its hunspell provider) and 320 hunspell dictionaries, but not libspelling. The manifest builds libspelling 0.4.11 from its release tarball first.
- **CI runs in a pinned container.** Checks run in an Arch build image pinned by digest, like Punchcard's. That image also has what Burrow's tests need: GtkSourceView, libspelling, dictionaries, Xvfb and D-Bus. Release builds use `flatpak-builder` on native x86_64 and arm64 runners.

**Tech Stack:** GNU make, flatpak-builder, `org.gnome.Platform`/`org.gnome.Sdk` 51, `org.freedesktop.Sdk.Extension.rust-stable` 26.08, meson (for libspelling), OSTree, GitHub Actions, Podman/Docker, `desktop-file-validate`, `appstreamcli`, `msgfmt`.

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Read these first:
- §3 (platform, app ID, licence)
- VLT-09
- §12 (where settings live)
- §15 (copy rules, which apply to the desktop file and metainfo)
- §17 (testing)
- §20, "Decided while planning milestone 9" (added by this plan's first commit).

**Roadmap:** `docs/superpowers/plans/2026-11-08-burrow-v1.md`, milestone 9. **Reference:** `~/source/punchcard`. Read its `Makefile`, `packaging/` and `.github/workflows/`, and `docs/superpowers/specs/2026-10-13-punchcard-packaging-design.md` and `2026-10-17-punchcard-flatpak-repo-design.md`.

## Decisions (Ben, 2026-12-08)

| Decision | Choice |
|---|---|
| Formats | Flatpak only, x86_64 and arm64. No AppImage. |
| Publishing | Draft GitHub release with signed bundles, then Ben's repository at flatpak.benpaulsen.tech, shared with Punchcard. |
| Icon | The interim icon (`data/icons/hicolor/scalable/apps/tech.benpaulsen.Burrow.svg`), plus a symbolic variant drawn from it. |
| First release | `v0.1.0` (Cargo.toml already says 0.1.0). |

## Rulings in this plan (for Ben's approval with the plan)

- **No `MimeType=` in the desktop file.** Burrow opens vaults, not single files, so "Open With Burrow" on a `.md` file would have nothing sensible to do (§4).
- **Burrow's repository workflow never writes `benpaulsen.flatpakrepo`.** That file belongs to Punchcard's workflow. Burrow uploads only `burrow.flatpakref`, so the two never overwrite each other's copy.
- **Publishes check that nobody published in between.** `upload-repo.sh` deletes keys that aren't in its local copy, so if Punchcard and Burrow published at the same time, each could delete the other's new objects. Burrow's upload therefore refuses to run if the bucket's `repo/summary` changed after it was downloaded. Punchcard gets the same guard in a separate change, which Ben merges there.
- **The Flatpak is never launched by Claude.** As in Punchcard, automated checks inspect the build: its files, its libraries, and `ldd` run inside the build sandbox. Ben launches the Flatpak himself, on his checklist.
- **No Flatpak launch in CI.** CI runs the full check suite and the fidelity checks on the source build, in the pinned container under Xvfb. The release builds the Flatpak and checks its contents.

## Global Constraints

- **App ID** `tech.benpaulsen.Burrow`; licence GPL-3.0-or-later; binary `burrow`; Flatpak branch `stable` (§3).
- **Runtime** `org.gnome.Platform//51`, SDK `org.gnome.Sdk//51`, `org.freedesktop.Sdk.Extension.rust-stable//26.08` (§3).
- **Sandbox (VLT-09):** `--filesystem=home`, justified in the metainfo's description, because the vault can be anywhere in home and the document portal breaks inotify watching. Besides that, only `--socket=wayland`, `--socket=fallback-x11`, `--share=ipc` and `--device=dri`. No network. Links and the vault folder open through portals (`gtk::UriLauncher`, `gtk::FileLauncher`), and the trash goes through GLib's trash portal.
- **Copy:** desktop-file and metainfo text follows §15 (sentence case, typographic apostrophes and quotes, no exclamation marks). Strings that are in the pot stay in it.
- **Versions agree:** the version in `Cargo.toml`, the newest `<release>` in the metainfo and the tag (`v` + version) must match. `packaging/check-version.sh` enforces it.
- **Offline, locked builds:** `cargo build --release --locked`. The Flatpak build has no network: crates come from `cargo vendor`, and libspelling from a tarball pinned by sha256.
- **Supply chain:** third-party GitHub actions are pinned to full commit hashes, using the same commits as Punchcard. The base image is pinned by digest. Workflows default to `contents: read`.
- **Ben's machine:** GUI runs only under Xvfb in the container, and the Flatpak is never launched by Claude (AGENTS.md). Ben pushes tags and publishes releases.
- **Nothing in the app changes behaviour.** The only Rust changes allowed are the install-path lookups in Task 1.

## File map

| File | Task | Purpose |
|---|---|---|
| `Makefile` | 1 | build, install, uninstall, check, flatpak, container targets |
| `data/tech.benpaulsen.Burrow.desktop` | 1 | launcher entry |
| `data/tech.benpaulsen.Burrow.metainfo.xml` | 1, 5 | AppStream metadata (screenshots in 5) |
| `data/icons/hicolor/symbolic/apps/tech.benpaulsen.Burrow-symbolic.svg` | 1 | symbolic app icon |
| `packaging/check-version.sh` | 1 | version agreement |
| `packaging/test-install.sh` | 1 | the installed tree has exactly the expected files |
| `crates/burrow/build.rs`, `crates/burrow/src/i18n.rs` | 1 | `BURROW_LOCALEDIR` baked from `PREFIX` |
| `packaging/flatpak/tech.benpaulsen.Burrow.yml` | 2 | manifest (libspelling + burrow modules) |
| `packaging/flatpak/cargo-config.toml` | 2 | vendored crates, offline |
| `packaging/flatpak/test-build.sh` | 2 | the built Flatpak's contents and libraries |
| `packaging/Containerfile` | 3 | the pinned build and check image |
| `.github/workflows/ci.yml` | 3 | checks on push to `main` and on PRs |
| `.github/workflows/release.yml` | 4 | guard, Flatpak ×2 arches, sign, draft release |
| `.github/workflows/flatpak-repo.yml` | 4 | publish a released version to the repository |
| `packaging/flatpak/{import-key,sign-bundle,publish-repo,upload-repo,make-install-files}.sh`, `benpaulsen.gpg`, `test-*.sh` | 4 | copied from Punchcard, Burrow's names |
| `data/screenshots/*.png`, `README.md` | 5 | metainfo screenshots, install instructions |

## Tasks

### Task 1: An installable app (VLT-09, §3, §12, §15)

**Files:** Create `Makefile`, `data/tech.benpaulsen.Burrow.desktop`, `data/tech.benpaulsen.Burrow.metainfo.xml`, `data/icons/hicolor/symbolic/apps/tech.benpaulsen.Burrow-symbolic.svg`, `packaging/check-version.sh`, `packaging/test-install.sh`. Modify `crates/burrow/build.rs`, `crates/burrow/src/i18n.rs` (the comment only, if the lookup already reads `option_env!`), `crates/burrow/src/main.rs` (the comment on `add_source_icons`), `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` §20, `po/POTFILES` (only if the desktop and metainfo strings go into the pot; see Step 4).

**Interfaces:**
- Produces:
  - `make install PREFIX=… DESTDIR=… CARGO_FLAGS=…`, used by Task 2's manifest
  - `make check`, used by Task 3's CI
  - `packaging/check-version.sh [TAG]`, used by Task 4's release guard.

- [ ] **Step 1: The install-tree test, failing.** Write `packaging/test-install.sh`. It runs `make install PREFIX=/usr DESTDIR="$tmp"` into a temporary directory, then compares the sorted list of files under `$tmp` with this exact list, and fails with a diff if they differ:
  ```
  usr/bin/burrow
  usr/share/applications/tech.benpaulsen.Burrow.desktop
  usr/share/metainfo/tech.benpaulsen.Burrow.metainfo.xml
  usr/share/glib-2.0/schemas/tech.benpaulsen.Burrow.gschema.xml
  usr/share/icons/hicolor/scalable/apps/tech.benpaulsen.Burrow.svg
  usr/share/icons/hicolor/symbolic/apps/tech.benpaulsen.Burrow-symbolic.svg
  usr/share/icons/hicolor/scalable/actions/<every file in data/icons/hicolor/scalable/actions/>
  usr/share/locale/<lang>/LC_MESSAGES/burrow.mo   (one per code in po/LINGUAS; none today)
  ```
  The `actions/` lines are computed from the source folder, so a new icon doesn't break the test. The test also checks:
  - `strings usr/bin/burrow | grep -qx /usr/share/locale`: the locale directory was baked in from `PREFIX`
  - `glib-compile-schemas --strict --dry-run usr/share/glib-2.0/schemas`.

  Run it: it fails because there is no Makefile.

- [ ] **Step 2: The Makefile.** Copy Punchcard's `Makefile` and adapt it:
  - `APP_ID := tech.benpaulsen.Burrow`; binary `burrow`; `IMAGE ?= burrow-build`.
  - `build:` runs `BURROW_LOCALEDIR=$(PREFIX)/share/locale $(CARGO) build --release --locked -p burrow $(CARGO_FLAGS)`. The variable is read by `option_env!` in `i18n.rs`, and `build.rs` gains `println!("cargo:rerun-if-env-changed=BURROW_LOCALEDIR")` so a new prefix rebuilds.
  - `install:` installs:
    - the binary, desktop file, metainfo, schema and both app icons
    - every `data/icons/hicolor/scalable/actions/*.svg`, in a shell loop
    - for each code in `po/LINGUAS` (ignoring `#` lines and blank lines): `msgfmt -o $(datadir)/locale/$$lang/LC_MESSAGES/burrow.mo po/$$lang.po`.

    When `DESTDIR` is empty, install then runs `glib-compile-schemas $(datadir)/glib-2.0/schemas` and `gtk-update-icon-cache -qtf $(icondir) || true`. (A staged install leaves that to the packager. flatpak-builder compiles schemas itself.)
  - `uninstall:` removes exactly what install wrote, including the `actions/` icons and `.mo` files.
  - `check:` runs, in order:
    ```
    $(CARGO) fmt --all --check
    $(CARGO) clippy --workspace --all-targets --locked -- -D warnings
    $(CARGO) test --workspace --locked
    desktop-file-validate data/$(APP_ID).desktop
    appstreamcli validate --no-net data/$(APP_ID).metainfo.xml
    packaging/check-version.sh
    packaging/test-install.sh
    ```
  - `flatpak`, `flatpak-install`, `image`, `image-rebuild`, `container-check` and `clean` are as Punchcard's, with Burrow's names. `container-check` runs `xvfb-run -a dbus-run-session -- make check`, because Burrow's GTK tests need a display. The Flatpak bundle is `dist/burrow-$(ARCH).flatpak`. Leave out `appimage`.
  - `.gitignore` gains `/build`, `/dist` and `/vendor`.

- [ ] **Step 3: The desktop file.**
  ```ini
  [Desktop Entry]
  Type=Application
  Name=Burrow
  Comment=Write and link notes in plain Markdown files
  Exec=burrow
  Icon=tech.benpaulsen.Burrow
  Terminal=false
  StartupNotify=true
  Categories=Office;TextTools;GTK;
  Keywords=notes;markdown;wiki;links;vault;obsidian;
  ```
  There is no `MimeType=` (see Rulings).

- [ ] **Step 4: The metainfo.** Follow Punchcard's structure with:
  - the same `developer id="tech.benpaulsen"`
  - URLs at `https://github.com/benpaulsen4/burrow`
  - `content_rating oars-1.1`
  - `<supports>` with keyboard, pointing and touch
  - `<requires><display_length compare="ge">360</display_length></requires>` (WIN-04's minimum)
  - `<branding>` with light `#e8cdb5` and dark `#6b4a32`, taken from the icon's colours
  - one `<release version="0.1.0" date="2026-12-xx">` whose description is `<p>First release.</p>`. The date is filled in at Task 5. `check-version.sh` reads the version only.
  - Screenshots arrive in Task 5. Until then the `<screenshots>` element is absent. `appstreamcli validate` reports that as a pedantic hint, not an error.

  Summary: `Write and link notes in plain Markdown files`. Description:
  ```xml
  <p>Burrow is a notes app for a folder of Markdown files. Your notes stay ordinary files you can open, sync and back up with anything else.</p>
  <ul>
    <li>Formatting shows as you type, and the Markdown comes back when you need it</li>
    <li>Link notes with [[double brackets]] and see what links back</li>
    <li>Properties, tags and tasks, kept in each note’s front matter</li>
    <li>Quick switcher, search across the vault and find in a note</li>
    <li>Tables, callouts, images, code highlighting and spell check</li>
    <li>Works in a narrow window beside your other apps</li>
  </ul>
  <p>Burrow needs access to your home folder: a vault can be any folder in it, and Burrow watches its files directly so changes made by other apps show at once.</p>
  ```
  The last paragraph is VLT-09's justification. Desktop and metainfo strings are not added to the pot in v1. Note it in §20; `LINGUAS` is empty.

- [ ] **Step 5: The symbolic icon.** Draw `tech.benpaulsen.Burrow-symbolic.svg`, a 16×16 single-colour silhouette of the interim icon's burrow and mole shape. Use `fill="#2e3436"` paths only, as the other `*-symbolic.svg` files in `data/icons` do: no gradients, no strokes wider than 2 px. Render it at 16 and 32 px with `rsvg-convert`, at 1:1 next to an Adwaita symbolic icon, and look at it.

- [ ] **Step 6: `check-version.sh`.** Copy Punchcard's, pointing at `data/tech.benpaulsen.Burrow.metainfo.xml` and the workspace `Cargo.toml`. Its `sed` reads the first `^version = ` line, which is `[workspace.package]`'s. Test it by hand:
  - it passes as it stands
  - it passes with `v0.1.0`
  - it fails with `v0.2.0`
  - it fails with the metainfo changed to `0.0.9` (revert afterwards).

- [ ] **Step 7: Run.** `packaging/test-install.sh` passes, `make check` passes, and `make install PREFIX=$HOME/.local` is NOT run (it would put a `burrow` on Ben's PATH). Instead, check that `make install DESTDIR=$scratch PREFIX=/usr` followed by `make uninstall DESTDIR=$scratch PREFIX=/usr` leaves no files, only empty directories.

- [ ] **Step 8: §20 and commit.** Add "Decided while planning milestone 9" to §20, covering the four decisions above, the rulings, and "desktop and metainfo strings aren't translated in v1". Commit with the message `build: Makefile, desktop file, metainfo and symbolic icon (VLT-09, §3)`.

### Task 2: The Flatpak (VLT-09)

**Files:** Create `packaging/flatpak/tech.benpaulsen.Burrow.yml`, `packaging/flatpak/cargo-config.toml`, `packaging/flatpak/test-build.sh`.

**Interfaces:**
- Consumes: `make install PREFIX=/app CARGO_FLAGS=--offline` (Task 1).
- Produces: `make flatpak` → `dist/burrow-$(ARCH).flatpak` (ref `app/tech.benpaulsen.Burrow/$(ARCH)/stable`) and `build/flatpak/app`. Task 4 uses them.

- [ ] **Step 1: The contents test, failing.** Write `packaging/flatpak/test-build.sh BUILD_DIR`, run against `build/flatpak/app` after `make flatpak`. It fails unless all of these hold:
  - `files/bin/burrow`, `files/lib/libspelling-1.so.*` and every Task 1 installed file exist under `files/` (with `files/` in place of `usr/`).
  - `files/share/glib-2.0/schemas/gschemas.compiled` exists.
  - `export/share/applications/tech.benpaulsen.Burrow.desktop`, `export/share/metainfo/tech.benpaulsen.Burrow.metainfo.xml` and both app icons are exported. The `actions/` icons are not exported (Flatpak exports only files named after the app ID) and must not be.
  - `metadata` has `filesystems=home;`, `sockets=wayland;fallback-x11;` (in any order), `shared=ipc;`, `devices=dri;`, and no `network`.
  - `flatpak build build/flatpak/app sh -c 'ldd /app/bin/burrow'` shows no `not found`, and resolves `libspelling-1` to `/app/lib` and `libgtksourceview-5` to `/usr/lib` (the runtime's copy).
  - `flatpak build build/flatpak/app sh -c 'ls /usr/share/hunspell/en_US.dic'` succeeds, so spell check has a dictionary.

  This builds nothing and launches nothing: `flatpak build` only runs `sh` in the build sandbox.

- [ ] **Step 2: The manifest.** Start from Punchcard's manifest. Change:
  - `id: tech.benpaulsen.Burrow`, `command: burrow`
  - the finish-args comment, which justifies `--filesystem=home` as VLT-09 does
  - `--filesystem=home` added to Punchcard's four finish-args.

  Add a libspelling module before `burrow`:
  ```yaml
  - name: libspelling
    buildsystem: meson
    config-opts:
      - -Ddocs=false
      - -Dintrospection=disabled
      - -Dvapi=false
      - -Dsysprof=false
    cleanup:
      - /include
      - /lib/pkgconfig
    sources:
      - type: archive
        url: https://download.gnome.org/sources/libspelling/0.4/libspelling-0.4.11.tar.xz
        sha256: 52e53ec3fba0f604cfd0931e26af7f7241a0d4f0208dd5574f43b3589f6d28b2
  ```
  The `burrow` module is Punchcard's `punchcard` module with these changes:
  - `CARGO_HOME: /run/build/burrow/cargo`
  - `skip:` extended with `target-container`, `shots` and `.superpowers`
  - the build command `make install PREFIX=/app CARGO_FLAGS=--offline`.

  `cargo-config.toml` is Punchcard's verbatim.

- [ ] **Step 3: Build.** Run `make flatpak`. Under Podman-in-FUSE restrictions, add `FLATPAK_BUILDER_FLAGS=--disable-rofiles-fuse`. Expected: `dist/burrow-x86_64.flatpak` exists. Run `packaging/flatpak/test-build.sh build/flatpak/app` and fix it until it passes. Run `appstreamcli validate --no-net` on `build/flatpak/app/export/share/metainfo/tech.benpaulsen.Burrow.metainfo.xml` too: flatpak-builder rewrites it.

- [ ] **Step 4: The bundle installs.** Run `flatpak install --user --nointeractive --bundle dist/burrow-x86_64.flatpak` and then `flatpak info --user tech.benpaulsen.Burrow`. Then uninstall it with `flatpak uninstall --user -y tech.benpaulsen.Burrow`, so Ben starts from a clean install on his checklist. Don't run it.

- [ ] **Step 5: Commit** with the message `build: Flatpak manifest with libspelling, contents test (VLT-09)`.

### Task 3: CI checks (§17)

**Files:** Create `packaging/Containerfile`, `.github/workflows/ci.yml`. Modify `Makefile` (a `ci-fidelity` target), `tools/xvfb/Containerfile` (its comment, see Step 1).

**Interfaces:**
- Consumes: `make check` (Task 1).
- Produces:
  - the `burrow-build` image (used by `make container-check` and CI)
  - `make ci-fidelity`.

- [ ] **Step 1: The build image.** `packaging/Containerfile` starts `FROM` Punchcard's pinned Arch digest (`ghcr.io/pkgforge-dev/archlinux@sha256:73a1590d50bdf514b3b3a865376ed1e6fa3216622b1f7fe963c0d1c95e489730`). It installs, in one `pacman -Syu --noconfirm --needed`:
  ```
  base-devel rust gtk4 libadwaita gtksourceview5 libspelling hunspell hunspell-en_us hunspell-de
  desktop-file-utils appstream gettext xorg-server-xvfb xorg-xauth dbus
  ```
  Leave out Punchcard's AppImage tools. Add `WORKDIR /src`. `tools/xvfb/Containerfile` keeps its own base: its comment gains a line pointing to `packaging/Containerfile` as the reproducible equivalent. The local Xvfb tooling doesn't move in this milestone.

- [ ] **Step 2: `make container-check` locally.** Run `make image-rebuild && make container-check`. Expected:
  - fmt and clippy are clean
  - the tests pass (1,198 or more)
  - desktop-file-validate, appstreamcli and check-version pass
  - test-install passes.

  If a test needs something the image lacks, add it to the Containerfile, not as a skip.

- [ ] **Step 3: `make ci-fidelity`.** Add a target that:
  - generates the fixtures (`cargo run -q -p burrow-core --example fixtures -- target/fixtures`)
  - builds `burrow` in release
  - runs `--fidelity` on each of `target/fixtures/{r1,spacing,home-server,eof-quote,eof-callout}.md` and `long-5000.md`, under `xvfb-run -a dbus-run-session --`
  - fails if any output line starts with `FAIL`.

  It mirrors what `tools/xvfb/run.sh --fidelity` does inside the container (read `tools/xvfb/common.sh` for the environment it sets, such as `GSETTINGS_BACKEND=memory` and the fonts). Run it in the image: `$(CONTAINER_RUN) xvfb-run ...` through a `container-fidelity` target. The pass counts must match the M8 final verification: r1 422/0, spacing 367/0, home-server 398/0, eof-quote 336/0, eof-callout 342/0, long-5000 407/0. Pixel checks depend on fonts. If a count differs, compare `pacman -Q` in `localhost/burrow-spike-run` with the new image, and add the missing font packages to the Containerfile; never loosen a check.

- [ ] **Step 4: `ci.yml`.** Copy Punchcard's, with Burrow's names:
  - the image tag `burrow-build`
  - cache scope `build-env-x86_64`
  - steps `make container-check CONTAINER=docker`, then `make container-fidelity CONTAINER=docker`.

  It triggers on push to `main` and on `pull_request`. Keep its pinned action commits exactly.

- [ ] **Step 5: Run on GitHub.** Push `m9-packaging` and open a draft PR to `main` (titled "Milestone 9: packaging"), so `pull_request` runs CI. Read the run with the PR tools or `gh run view --log-failed`, and fix until it's green. Don't merge.

- [ ] **Step 6: Commit** each fix as it lands. The first commit is `ci: checks and fidelity in a pinned build image (§17)`.

### Task 4: Release and repository workflows (VLT-09)

**Files:** Create `.github/workflows/release.yml` and `.github/workflows/flatpak-repo.yml`. Copy from Punchcard: `packaging/flatpak/import-key.sh`, `sign-bundle.sh`, `publish-repo.sh`, `upload-repo.sh`, `make-install-files.sh`, `benpaulsen.gpg`, and the tests `test-sign-bundle.sh`, `test-publish-repo.sh` and `test-upload-repo.sh`.

**Interfaces:**
- Consumes:
  - `make flatpak` (Task 2)
  - `packaging/check-version.sh` (Task 1)
  - the secrets `FLATPAK_GPG_PRIVATE_KEY`, `R2_ENDPOINT`, `R2_ACCESS_KEY_ID` and `R2_SECRET_ACCESS_KEY`. Ben adds these to the burrow repository; they are the same values as Punchcard's.
- Produces:
  - on a `v*` tag, a draft release with `burrow-x86_64.flatpak`, `burrow-aarch64.flatpak` and `SHA256SUMS`
  - on publishing that release, both arches in the repository, and `burrow.flatpakref` at `https://flatpak.benpaulsen.tech/burrow.flatpakref`.

- [ ] **Step 1: Copy the scripts and their tests.** Change:
  - `publish-repo.sh`: `APP_ID=tech.benpaulsen.Burrow` and `--subject="Burrow $version"`. The repository title stays "Ben Paulsen's apps".
  - `make-install-files.sh`: writes only `burrow.flatpakref` (`Title=Burrow`, `Name=tech.benpaulsen.Burrow`). It does not write `benpaulsen.flatpakrepo`, which is Punchcard's (Rulings). Its usage line changes to match.
  - `upload-repo.sh`:
    - no longer uploads `benpaulsen.flatpakrepo`
    - uploads `burrow.flatpakref` with the same headers Punchcard's ref gets
    - gains the publish guard: it takes a fourth argument, `SUMMARY_SHA`, the sha256 of `repo/summary` as downloaded. Before step 1 it fetches the bucket's current `repo/summary` and exits 1, with "The repository changed since it was downloaded; run the publish again", if the hash differs. An empty `SUMMARY_SHA` means "the repository was empty" and requires the key to be absent.
  - `benpaulsen.gpg` is copied byte for byte. `import-key.sh` and `sign-bundle.sh` are verbatim.

  Update each `test-*.sh` for these changes, and add a guard case to `test-upload-repo.sh`: a summary changed between download and upload makes the script exit 1 and upload nothing. Punchcard's tests use a fake `aws` on `PATH`; keep that pattern. All three tests pass locally.

- [ ] **Step 2: `release.yml`.** Copy Punchcard's and change:
  - the matrix is `format: [flatpak]` only, still `arch: [x86_64, aarch64]`, with the `appimage` branches removed
  - artifact names are `unsigned-flatpak-<arch>` and `burrow-flatpak-signed`; the publish pattern is `burrow-*`
  - the release title is `Burrow ${TAG#v}`
  - the signing URL is `https://flatpak.benpaulsen.tech/repo/`.

  Add a third trigger, `pull_request` with `paths: [packaging/flatpak/**, .github/workflows/release.yml, Makefile, Cargo.lock]`. It builds both arches but doesn't sign or publish: `sign-flatpaks` and `publish` get `if: github.event_name != 'pull_request'`. Each build job runs `packaging/flatpak/test-build.sh build/flatpak/app` after `make flatpak`.

- [ ] **Step 3: `flatpak-repo.yml`.** Copy Punchcard's and change:
  - the download step records the summary's hash, `sha256sum site/repo/summary 2>/dev/null | cut -d' ' -f1` (empty if absent), into `$GITHUB_ENV` as `SUMMARY_SHA`
  - the upload step passes it to `upload-repo.sh`
  - "Write the install files" calls Burrow's `make-install-files.sh`
  - the live check queries `tech.benpaulsen.Burrow//stable` and expects the subject `Burrow ${TAG#v}`
  - the concurrency group stays `flatpak-repo`.

  Add a final step to the live check: `flatpak --user remote-info ... tech.benpaulsen.Punchcard//stable` still answers, so publishing Burrow didn't break Punchcard.

- [ ] **Step 4: Dry run on the PR.** Push. The PR's release run builds both arches green, and `test-build.sh` passes on each. If arm64 runners aren't available to the private repository, record it, as Punchcard did; that job stays in the workflow. Download the x86_64 artifact with `gh run download` and check that its ref is `app/tech.benpaulsen.Burrow/x86_64/stable` (`flatpak build-import-bundle` into a scratch repo, then `ostree refs`).

- [ ] **Step 5: Commit** with the message `ci: release builds, signing and the shared Flatpak repository (VLT-09)`.

### Task 5: Screenshots, README, close-out

**Files:** Create `data/screenshots/{editor,narrow,search}.png`. Modify the metainfo, `README.md`, this plan's "As built", and the spec's §20.

- [ ] **Step 1: Screenshots.** Take three under Xvfb with `tools/xvfb/app.sh` on `tools/xvfb/vaults/Notes`, light theme, at 1000×700, plus the narrow one at 480×800:
  - `editor.png`: "Home server setup" open in a wide window, with the properties block, a callout and a table showing.
  - `narrow.png`: the same note on the narrow note page, as G1.
  - `search.png`: a search for "backup" in a wide window, with results in the sidebar.

  Frame them as Punchcard's `packaging/frame-screenshot.sh` does (copy it and adapt the names), and look at each one. Add `<screenshots>` to the metainfo, with captions in §15 style and `raw.githubusercontent.com/benpaulsen4/burrow/main/data/screenshots/...` URLs (as Punchcard: they resolve once the repository is public). Set the release date to the day Task 5 runs.

- [ ] **Step 2: README.** Add "Install" and "Build" sections:
  - **Install:** `flatpak install --user https://flatpak.benpaulsen.tech/burrow.flatpakref`, the Flathub runtime note, and the bundle from the releases page.
  - **Build:** `make`, `make check`, `make flatpak`, and `make container-check`.

  Use fish-safe commands with `$HOME`, not `~`.

- [ ] **Step 3: Final review.** Dispatch the final whole-branch review over `main..m9-packaging` on the most capable model. Focus it on:
  - finish-args against VLT-09
  - the guard in `upload-repo.sh`
  - secrets exposure in the workflows (no secret reaches a `pull_request` job)
  - pinning
  - the install list.

  Fix what it finds, then do one scoped re-review.

- [ ] **Step 4: As built and verification.** Write this plan's "As built" section: commits by task, differences from the plan, rulings, known limits, and final verification. The verification covers `make container-check`, `make container-fidelity`, `test-install.sh`, `test-build.sh`, the three `test-*.sh` repository tests, and the PR's CI and release dry-run links.

- [ ] **Step 5: Ben's checklist.** Hand it to Ben, in fish:
  1. **Prerequisite:** add the four secrets to `benpaulsen4/burrow` (Settings → Secrets → Actions), with the same values as Punchcard's.
  2. **Install the CI-built x86_64 bundle** from the PR's run, with `flatpak install --user --bundle`. Then:
     - Burrow appears in the app grid with its icon, and its window groups under that icon.
     - Open your real vault from home, and edit a note in another editor: Burrow picks up the change (inotify through `--filesystem=home`).
     - Spell check underlines a misspelt word, and right-click gives suggestions (libspelling from the manifest, the runtime's dictionaries).
     - Trash a note: it lands in your desktop's trash (the trash portal), and Undo works.
     - A web link opens in the browser. "Open vault folder" (or the equivalent menu item) opens Files.
     - Preferences are kept across a restart. They live under `$HOME/.var/app/tech.benpaulsen.Burrow`, apart from the dev build's dconf settings.
  3. **Optional:** the arm64 bundle under QEMU, after `flatpak install --user flathub org.gnome.Platform/aarch64/51`.
  4. **Release:** merge the PR, push tag `v0.1.0`, and check the draft release. Publishing it runs the repository workflow. Then `flatpak install --user https://flatpak.benpaulsen.tech/burrow.flatpakref` installs from the repository, and Punchcard still updates.

  Anything Ben reports is fixed or logged before the tag.
