# Burrow Milestone 3: Vault, Files and Windows Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A usable single-vault app. You can open or create a vault, browse
its tree, open notes in windows (one note per window), autosave safely,
react to outside changes, and rename notes by title.

**Architecture:**
- **burrow-core** gains the pure, test-driven parts:
  - vault scanning and natural sort
  - `.burrow/` settings and state
  - the note document's save and reload decisions
  - content hashes and symlink-safe writes
  - the recursive file watcher (notify) and its event classification
  - auto-title naming and rename checks
  - a generated test vault.
- **burrow** stops using `RelmApp::run`. It drives the `adw::Application`
  directly:
  - A main-thread `Vault` service (`Rc<RefCell<…>>`) owns every note
    window's controller and messages windows by id.
  - Each `NoteWindow` has a sidebar tree, which shares one sorted tree model
    with the other windows.
  - Each window also has a `Pane`: a fresh `LiveEditor`, `NoteHeader` and
    `NoteDoc` per note, loaded after the first frame.
  - The developer modes (`--dev-open`, `--fidelity`, `--bench`, …) keep
    `DevWindow` unchanged.
- The architecture was proven by a spike. Its findings are in "Spike
  findings" below, and its code is on the local branch `m3-spike`.

**Tech Stack:** Rust 2024, Relm4 0.11 (`libadwaita`, `gnome_49`), gtk4-rs
0.11, libadwaita-rs 0.9, sourceview5 0.11 (`v5_22`), comrak 0.59, notify
8.2.2, notify-debouncer-full 0.7.0, serde and serde_json, gettext-rs 0.8
(`gettext-system`). GNOME 51 runtime (GTK 4.24, libadwaita 1.10,
GtkSourceView 5.22).

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Read §4,
§5 (NOTE-01 to NOTE-04, FILE-01 to FILE-04), §9 (NAV-01, NAV-03, NAV-07),
§10 (WIN-01 to WIN-03, WIN-05), §11, §12, §14, §15, §16, §17 and §20 first.

**Roadmap:** `docs/superpowers/plans/2026-11-08-burrow-v1.md`, milestone 3.
This plan expands that outline. It also takes on milestone 2's items marked
"M3" and "For milestone 3" (Task 13).

## Global Constraints

- **Project:** app ID `tech.benpaulsen.Burrow`, licence `GPL-3.0-or-later`,
  Rust edition 2024, `rust-version = "1.93"`.
- **Platform:** GNOME 51 runtime (GTK 4.24, libadwaita 1.10, GtkSourceView
  5.22).
- **Crate versions:**
  - `relm4 = { version = "0.11.0", features = ["libadwaita", "gnome_49"] }`
  - `sourceview5 = { version = "0.11.2", features = ["v5_22"] }`
  - `comrak = { version = "0.59.0", default-features = false }`
  - `notify = "8.2.2"`
  - `notify-debouncer-full = "0.7.0"`
  - `gettext-rs = { version = "0.8.0", features = ["gettext-system"] }`
- **Files on disk are the truth:**
  - Never write a file the user didn't change (FILE-03).
  - Writes are atomic (FILE-02) and go to a symlink's target.
  - Bytes are preserved exactly (FILE-01).
  - Deleting `.burrow/` never loses user content (VLT-02).
- **Buffer integrity:**
  - The buffer holds exactly the file's text (ED-01).
  - Autosave reads `LiveEditor::text()`, which includes the hidden text.
- **GTK safety:**
  - Never call `gtk_text_view_get_iter_at_location` or `get_iter_location`
    in product code (§6.1 G1, G2).
  - Clamp every `Pos` to `TextIter` conversion through `LiveView::iter_at`
    (G3).
  - Never put `pixels-below-lines` on a line holding hidden text (G11).
- **Colour:** no colour literals in widget code (THEME-01). Widget CSS uses
  libadwaita named colours only. AdwBanner has no error style in 1.10, so
  use a CSS rule on `@error_bg_color` and `@error_fg_color`.
- **Workarounds:** every GTK workaround cites spec §6.1 in a comment.
- **Copy:**
  - Every user-visible string goes through `i18n::gettext` (or
    `gettext_f` / `ngettext_f` for placeholders) from Task 6 on.
  - Copy follows spec §15: header capitalisation for buttons and menu items,
    real ellipses (…) and typographic quotes (“ ”).
- **Unbuilt controls (Ben, 2026-11-11):** controls for later milestones are
  left out until they're built. That covers the backlinks button, Insert…,
  Preferences, Keyboard Shortcuts, Move to Trash, the context menus D1, D2
  and D5, New Folder, and the sidebar's Tags section. M3's main menu has New
  Window, Show Markdown Syntax, Rename Note… and About Burrow.
- **Ctrl+M (Ben, 2026-11-11):** Ctrl+M is per window and isn't remembered.
  The GSettings key `show-markdown-syntax` only sets what a new window
  starts with.
- **Never launch the GUI on Ben's desktop session.**
  - Every run that opens a window goes through `tools/xvfb/`.
  - Host `cargo build`, `cargo test` and `cargo clippy` are fine.
  - Look at every screenshot you take, with the Read tool, next to its
    mockup in `design/mockups/`.
- **Every commit:**
  - `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D
    warnings` and `cargo fmt --check` pass.
  - The message names the requirement IDs and ends with the
    `Co-Authored-By` line your harness specifies.
- **TDD** for everything in `burrow-core`.

## Execution order and parallelism

| Stage | Tasks | How |
|---|---|---|
| A: core | 1, 2, 3, 4, 5 | Independent: separate files, pure Rust. These may run **in parallel**, each in its own worktree off `m3-vault`; the controller merges them. Conflicts are limited to `pub mod` lines and `Cargo.toml` dependency lines. |
| B: app | 6 → 7 → 8 → 9 → 10 → 11 → 12 | Sequential: each builds on the last. |
| C: carried | 13 | After Task 9, which changes the editor's lifecycle. It can run alongside Tasks 10 to 12 in its own worktree if the controller chooses, because it touches only `editor/` and `dev/`. |
| D: close | 14 | Last. |

## How the GUI checks run

`tools/xvfb/` as in milestone 2 (`run.sh`, `shot.sh`, `drive.sh`,
`down.sh`):
- The container is `burrow-xvfb` by default. Set `BURROW_XVFB_CONTAINER` to
  give a parallel worktree its own container.
- Task 7 adds `tools/xvfb/app.sh NAME VAULT [ACTIONS]`. It runs the real app
  (no developer arguments) on a vault inside the container, with a
  throwaway `XDG_CONFIG_HOME`, so GSettings and state never touch Ben's.
- Keyboard input works under Xvfb once the window has X focus (`drive.sh`
  does this).

## Verification status of this plan's code

Each task says how its code was checked while the plan was written:
- **container-verified:** run under Xvfb.
- **unit-tested:** its tests pass on the host.
- **compiled:** builds and passes clippy.
- **unverified: <why>.**

## File structure

| File | Responsibility | Task |
|---|---|---|
| `crates/burrow-core/src/vault/mod.rs` | Vault scan: VLT-01 ignore rules, symlinks, large flag; `natural_cmp` (NAV-01) | 1 |
| `crates/burrow-core/src/fixture.rs`, `crates/burrow-core/examples/test_vault.rs` | Generated test vault for Ben's checklist and app checks | 1 |
| `crates/burrow-core/src/vault/state.rs` | `.burrow/settings.json` and `state.json` (VLT-02), recent notes, path remapping | 2 |
| `crates/burrow-core/src/doc.rs` | `NoteDoc`: open checks, save and disk-change decisions (FILE-01 to FILE-04, VLT-01, VLT-08) | 3 |
| `crates/burrow-core/src/fs.rs` | `content_hash`, `write_note` (symlink target), CRLF newline | 3 |
| `crates/burrow-core/src/vault/watch.rs` | `VaultWatcher`, `Change`, `classify`, `remap` (simultaneous renames) (VLT-08) | 4 |
| `crates/burrow-core/src/title.rs` | Auto-title naming, rename checks, empty notes, milestone 1's carried fixes (NOTE-03, NOTE-04) | 5 |
| `crates/burrow/build.rs`, `data/tech.benpaulsen.Burrow.gschema.xml` | GSettings schema compiled for dev builds (§12 storage) | 6 |
| `crates/burrow/src/i18n.rs`, `po/{POTFILES,LINGUAS}`, `tools/i18n/update-pot.sh` | gettext scaffolding | 6 |
| `crates/burrow/src/settings.rs` | GSettings access | 6 |
| `crates/burrow/src/main.rs` | Plain `burrow` runs the app; any argument runs the developer modes | 6 |
| `crates/burrow/src/app/mod.rs`, `app/app.rs` | `run()`, `App` (settings, welcome, vault), actions and accelerators, quit | 6, 7 |
| `crates/burrow/src/app/welcome.rs` | Welcome window F3, missing-vault banner (VLT-03, VLT-04) | 6 |
| `crates/burrow/src/app/vault.rs` | `Vault` service: window registry, claim, tree store, own-write hashes, recent notes, watcher bridge, state persistence | 7, 11 |
| `crates/burrow/src/app/window/mod.rs` | `NoteWindow`: header bar, breadcrumb, main menu, split view, empty state, actions | 7, 8, 12 |
| `crates/burrow/src/app/sidebar.rs` | `TreeStore` (shared), `SidebarItem`, `Sidebar` (per window), keys (NAV-01, NAV-03) | 8 |
| `crates/burrow/src/app/switcher.rs` | Vault switcher popover D3 (VLT-05) | 8 |
| `crates/burrow/src/app/window/pane.rs` | `Pane`: a note's editor, header and document; autosave, banners, title field | 9, 10, 11 |
| `crates/burrow/src/app/dialogs.rs` | Unsaved Changes alert (FILE-04) | 9 |
| `crates/burrow/src/editor/*`, `crates/burrow/src/note_header.rs` | Leak fixes, keep-position reload, CRLF newlines, milestone 2's carried items | 9, 11, 13 |
| `tools/xvfb/app.sh` | Run the real app on a vault in the container | 7 |
| `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` | §20 decisions, new §6.1 rows | 0, and any task that adds a GTK workaround |

---

### Task 0: Plan, decisions and branch (controller)

- [x] **Step 1:** Branch `m3-vault` off `main` (done).
- [x] **Step 2:** Add a "Decided while planning milestone 3 (2026-11-11)"
  group to spec §20. It holds Ben's three answers (unbuilt controls,
  per-window Ctrl+M, generated test vault) and these rulings:
  - NOTE-03's "fixed when another note links to it" moves to M4, because
    it needs the index.
  - NAV-01's Tags section moves to M4.
  - F2 focuses the title field with its text selected. In the tree, F2
    opens the row's note first.
  - Content hashes are in-process only (`DefaultHasher`).
  - `state.json` keeps the 50 most recently viewed notes, the windows
    (note, size, sidebar shown) and one vault-wide set of expanded folders,
    which new windows start from.
  - A fresh editor per note, loaded after the first frame (spike G-C).
- [x] **Step 3:** Add the spike's candidate §6.1 rows as G15 to G17:
  - tree rows lose expansion when moved
  - application accelerators pre-empt widget key controllers
  - a fresh text view's first layout is slow with long text.
- [x] **Step 4:** Commit the plan, the spike findings
  (`docs/superpowers/plans/2026-11-11-burrow-m3-spike-findings.md`) and the
  spec changes: `docs: milestone 3 plan and decisions (§20)`.

DRAFT-PENDING: Tasks 1–14 below are a skeleton; drafting replaces each "Draft brief" with full steps and code, keeping the Files and Interfaces blocks exact. Spike findings: `docs/superpowers/plans/2026-11-11-burrow-m3-spike-findings.md`.
follows. Each draft replaces its "Draft brief" with full steps and code,
and keeps the Files and Interfaces blocks exact.

### Task 1: Vault scan, natural sort and the test vault (VLT-01, NAV-01)

**Files:** Create `crates/burrow-core/src/vault/mod.rs`, `crates/burrow-core/examples/test_vault.rs`, `crates/burrow-core/tests/vault_scan.rs`. Modify `crates/burrow-core/src/lib.rs` (`pub mod vault;`), `crates/burrow-core/src/fixture.rs`.

**Interfaces (produces):**
```rust
// burrow_core::vault
pub const LARGE_NOTE_BYTES: u64 = 10 * 1024 * 1024;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryKind { Folder, Note { large: bool }, Image, Other }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry { pub path: PathBuf /* vault-relative */, pub kind: EntryKind, pub symlink: bool }
pub fn is_hidden_name(name: &OsStr) -> bool;            // starts with '.'
pub fn is_note_path(p: &Path) -> bool;                  // extension exactly "md", any case
pub fn is_image_path(p: &Path) -> bool;                 // png jpg jpeg gif webp svg avif bmp, any case
pub fn scan(root: &Path) -> io::Result<Vec<Entry>>;     // whole vault, sorted (folders first, natural_cmp)
pub fn scan_folder(root: &Path, rel: &Path) -> io::Result<Vec<Entry>>; // one folder, recursive (watcher rescan)
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering; // case-insensitive, digit runs numeric
pub fn sort_entries(entries: &mut [Entry]);             // per parent: folders first, then natural_cmp on names
// burrow_core::fixture
pub fn write_test_vault(dir: &Path) -> io::Result<()>;  // Ben's checklist vault
```

**Draft brief:**
- **VLT-01 rules:**
  - Only `.md` files, matching the extension exactly in any case (`.MD`
    counts, `.markdown` doesn't).
  - Dot-files and dot-folders are skipped, including `.burrow`, `.obsidian`
    and `.trash`.
  - A symlinked folder is listed as an `Other` entry but not entered. Use
    `symlink_metadata`.
  - A symlinked `.md` file is a `Note` with `symlink: true`, and its size
    comes from its target.
  - `large` means the file is bigger than `LARGE_NOTE_BYTES`.
  - Images are listed for the index (M4). The sidebar ignores `Image` and
    `Other`.
  - An unreadable subfolder is skipped, not an error. An unreadable root is
    an error.
- **Natural sort:**
  - `note 2` before `note 10`, `a` before `B`, and `Ä` sorts by its
    lowercase form.
  - Equal names that differ only in case keep a stable order, by a byte
    comparison as the tiebreak.
- **Test vault:**
  - Everything in it is deterministic.
  - Folders: `Projects/`, `Projects/Homelab/`, `Recipes/`, and an empty
    `Empty folder/`.
  - Natural-sort names: `Note 1`, `Note 2`, `Note 10`, `apple`, `Banana`.
  - A note made from `fixture::R1_NOTE`, and `Long note.md` (5,000 lines,
    the long fixture).
  - A CRLF note, a BOM note, a note with no trailing newline, and
    `Not UTF-8.md` (holding bytes 0xFF 0xFE).
  - `Huge.md` (10 MB + 1 byte, generated text).
  - A symlinked note pointing at `Projects/Plan.md`, and a symlinked folder
    pointing at `Recipes`.
  - `.obsidian/app.json`, `attachments/pic.png` (a valid 1×1 PNG), and
    `Unicode — ✓ café.md`.
- **Example and tests:**
  - `cargo run -q -p burrow-core --example test_vault -- DIR` writes it
    and refuses a non-empty DIR.
  - Test each rule on a tempdir, plus a test that the generated vault
    scans to the expected entry list.

### Task 2: `.burrow/` settings and state (VLT-02)

**Files:** Create `crates/burrow-core/src/vault/state.rs`, `crates/burrow-core/tests/vault_state.rs`. Modify `crates/burrow-core/Cargo.toml` (`serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`). If Task 1 isn't merged yet, add `pub mod state;` to `vault/mod.rs` or create a stub; the controller merges.

**Interfaces (produces):**
```rust
// burrow_core::vault::state
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum NewNotesIn { #[default] CurrentFolder, VaultRoot }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct VaultSettings { pub new_notes_in: NewNotesIn, pub attachment_folder: String /* "attachments" */, pub use_obsidian_property_types: bool /* true */ }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct WindowState { pub note: Option<PathBuf>, pub width: i32 /* 1000 */, pub height: i32 /* 760 */, pub sidebar_shown: bool /* true */ }
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct VaultState { pub auto_titled: BTreeSet<PathBuf>, pub windows: Vec<WindowState>, pub expanded: BTreeSet<PathBuf>, pub recent: Vec<PathBuf> }
pub const RECENT_CAP: usize = 50;
impl VaultState {
    pub fn touch_recent(&mut self, note: &Path);               // move to front, dedupe, cap
    pub fn most_recent_except(&self, open: &dyn Fn(&Path) -> bool) -> Option<&Path>; // WIN-01 New Window
    pub fn rename_path(&mut self, from: &Path, to: &Path);     // re-prefix every stored path at or under `from`
    pub fn remove_path(&mut self, path: &Path);                // drop every stored path at or under `path`
}
pub fn burrow_dir(root: &Path) -> PathBuf;                     // root/.burrow
pub fn load_settings(root: &Path) -> VaultSettings;            // missing or invalid → default (log invalid)
pub fn save_settings(root: &Path, s: &VaultSettings) -> io::Result<()>; // creates .burrow, write_atomic, pretty JSON
pub fn load_state(root: &Path) -> VaultState;
pub fn save_state(root: &Path, s: &VaultState) -> io::Result<()>;
```

**Draft brief:**
- Use `write_atomic`.
- Unknown JSON fields are ignored, and missing fields take their defaults.
- An invalid file loads the defaults and is never overwritten until the
  next save. Test that a bad `state.json` is left alone by load.
- Paths are stored vault-relative with `/` separators.
- `rename_path` handles folder prefixes component-wise, so `Projects`
  doesn't match `Projects2`.
- Tests: round trips, defaults, recent cap and order, prefix rename and
  removal, and the absolute-path refusal (stored paths must be relative:
  skip absolute ones on load).

### Task 3: Note documents: open checks, hashes, save and disk decisions (FILE-01 to FILE-04, VLT-01, VLT-08)

**Files:** Create `crates/burrow-core/src/doc.rs`, `crates/burrow-core/tests/doc.rs`. Modify `crates/burrow-core/src/fs.rs`, `crates/burrow-core/src/lib.rs` (`pub mod doc;`), `crates/burrow-core/tests/fs.rs`.

**Interfaces (produces):**
```rust
// burrow_core::fs (additions)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ContentHash(pub u64);
pub fn content_hash(bytes: &[u8]) -> ContentHash;        // std DefaultHasher; in-process only
pub fn write_note(path: &Path, contents: &str) -> io::Result<()>; // resolves symlinks (canonicalize the link's target), then write_atomic there
impl LineEnding { pub fn newline(self) -> &'static str; } // "\n" | "\r\n"
// burrow_core::doc
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOnly { NotUtf8, TooLarge }
pub struct Opened { pub text: String, pub read_only: Option<ReadOnly>, pub hash: ContentHash, pub ending: LineEnding }
pub fn open_note(path: &Path) -> io::Result<Opened>;
//   > LARGE_NOTE_BYTES and valid UTF-8 → TooLarge with text; invalid UTF-8 or NUL → NotUtf8, text = String::from_utf8_lossy
#[derive(Debug, PartialEq, Eq)]
pub enum SaveStep { Clean, ReadOnly, Write { text: String, hash: ContentHash }, Conflict, Deleted }
#[derive(Debug, PartialEq, Eq)]
pub enum DiskStep { Ignore, Reload, Conflict, Deleted }
pub struct NoteDoc { /* path, ending, saved: ContentHash, dirty, failed, read_only */ }
impl NoteDoc {
    pub fn new(path: PathBuf, opened: &Opened) -> Self;
    pub fn path(&self) -> &Path; pub fn set_path(&mut self, p: PathBuf);   // rename / follow
    pub fn ending(&self) -> LineEnding; pub fn read_only(&self) -> Option<ReadOnly>;
    pub fn is_dirty(&self) -> bool; pub fn save_failed(&self) -> bool;
    pub fn edited(&mut self);
    pub fn prepare_save(&self, buffer_text: &str, disk: Option<ContentHash>) -> SaveStep; // normalises line endings; Conflict if disk != saved; Deleted if disk None
    pub fn wrote(&mut self, hash: ContentHash);          // clears dirty and failed
    pub fn write_failed(&mut self);                      // stays dirty, failed = true (FILE-04)
    pub fn on_disk(&self, disk: Option<ContentHash>) -> DiskStep; // equal → Ignore; differs: dirty → Conflict, clean → Reload; None → Deleted
    pub fn reloaded(&mut self, opened: &Opened);         // take the new hash and ending, clean
    pub fn keep_mine(&mut self);                         // next save writes whatever is on disk (E1 Keep Mine): saved := disk's hash at that moment, via prepare_save with force
}
```

**Draft brief:**
- `prepare_save` normalises with `normalize_line_endings(text, ending)`. A
  BOM is kept. If the normalised text hashes equal to `saved`, the result is
  `Clean`; never write an unchanged file (FILE-03).
- Keep Mine needs a forced write that skips the conflict check. Design it
  without bool parameters, for example
  `prepare_forced_save(&self, text) -> SaveStep::Write`.
- `write_note`:
  - Resolves a symlink chain to its final target, so the link survives.
    Test that the symlink is still a symlink after the write and the target
    holds the new text.
  - A read-only (0444) file is still replaced.
- **Tests:** every branch of `open_note`, `prepare_save` and `on_disk`; CRLF
  normalisation on save; BOM round trip; and a clean document producing
  `Clean`.

### Task 4: The vault watcher (VLT-08)

**Files:** Create `crates/burrow-core/src/vault/watch.rs`, `crates/burrow-core/tests/watch.rs`. Modify `crates/burrow-core/Cargo.toml` (notify, notify-debouncer-full). Stub `vault/mod.rs` as in Task 2 if needed.

**Interfaces (produces):**
```rust
// burrow_core::vault::watch
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Present { path: PathBuf, is_dir: bool },   // exists now; unknown = added; known note = compare hash; folder = rescan it
    Removed(PathBuf),                          // children implied
    Renamed { from: PathBuf, to: PathBuf },    // children implied
    Rescan,
}
pub const DEBOUNCE: Duration = Duration::from_millis(200);
pub struct VaultWatcher { /* debouncer */ }
impl VaultWatcher {
    pub fn start(root: &Path, on_changes: impl FnMut(Vec<Change>) + Send + 'static) -> notify::Result<Self>;
}
pub fn classify(root: &Path, events: &[notify_debouncer_full::DebouncedEvent]) -> Vec<Change>;
/// Where `path` is after a batch's renames, applied simultaneously (the swap a→b, b→a), prefix-aware for folders.
pub fn remap(path: &Path, renames: &[(PathBuf, PathBuf)]) -> PathBuf;
```

**Draft brief:**
- Take the spike's `classify` and event-shape table (section 4 of the spike
  findings, appended below) and its `tests/watch.rs`. That code is on the
  `m3-spike` branch at `crates/burrow-core/src/watch.rs` and
  `crates/burrow-core/tests/watch.rs`.
- Add `remap` with unit tests: the swap, a folder prefix, and a chain within
  one batch.
- Keep the real-inotify tests in `tests/watch.rs` with timeouts. They take
  about 15 s.
- Keep the raw-event printer, `#[ignore]`d.

### Task 5: Auto-title naming and rename checks (NOTE-03, NOTE-04)

**Files:** Modify `crates/burrow-core/src/title.rs`, `crates/burrow-core/tests/title.rs`.

**Interfaces (produces):**
```rust
// burrow_core::title (additions)
pub fn file_name(title: &str) -> String;                          // title + ".md"
/// The title an auto-titled note should have now: derive_title(text), made unique among `siblings`
/// (stems of the other notes in its folder, compared case-insensitively). `current` is its own stem
/// and never counts as taken (a note doesn't collide with itself).
pub fn auto_title(text: &str, current: &str, siblings: &[String]) -> String;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameError { Invalid(TitleError), Taken }
/// NOTE-04: validate, then refuse a name taken by another note in the folder (case-insensitive; the note's own name, in any case, is allowed — a case-only rename is legal).
pub fn check_rename(new_title: &str, current: &str, siblings: &[String]) -> Result<(), RenameError>;
pub fn is_forbidden_char(c: char) -> bool;                         // refuse-as-you-type (NOTE-04)
/// NOTE-03 empty notes: whitespace only, and no front matter.
pub fn is_empty_note(text: &str) -> bool;
```

**Draft brief:**
- Milestone 1 carried two items here:
  - A lone `===` line must not title a note. Treat it like a thematic
    break (a setext underline with nothing above it).
  - Truncate at a grapheme boundary, using the `unicode-segmentation` crate
    that is already a dependency.
- Add tests for both, before the fix.
- `auto_title` must be idempotent: calling it on a note already named
  correctly returns its current name.
- `check_rename` allows a case-only rename of the note itself.

### Task 6: App foundation: entry point, i18n, settings, welcome window (VLT-03, VLT-04, §12 storage, §15)

**Files:** Create `crates/burrow/build.rs`, `data/tech.benpaulsen.Burrow.gschema.xml`, `crates/burrow/src/i18n.rs`, `crates/burrow/src/settings.rs`, `crates/burrow/src/app/mod.rs`, `crates/burrow/src/app/app.rs`, `crates/burrow/src/app/welcome.rs`, `po/POTFILES`, `po/LINGUAS`, `tools/i18n/update-pot.sh`. Modify `crates/burrow/src/main.rs`, `crates/burrow/Cargo.toml`, `crates/burrow/src/style.css`.

**Interfaces (produces):**
```rust
// crate::i18n
pub fn init();                                           // textdomain "burrow", bindtextdomain to the build's locale dir or /app/share/locale
pub fn gettext(s: &str) -> String;
pub fn gettext_f(s: &str, args: &[(&str, &str)]) -> String;    // "{name}" placeholders
pub fn ngettext_f(one: &str, many: &str, n: u32, args: &[(&str, &str)]) -> String;
// crate::settings
pub fn settings() -> gio::Settings;                      // compiled schema source (dev) or installed
pub fn in_memory() -> gio::Settings;                     // tests: memory backend
pub fn last_vault(s: &gio::Settings) -> Option<PathBuf>;
pub fn remember_vault(s: &gio::Settings, root: &Path);   // last-vault + recent-vaults (front, dedupe, cap 10)
pub fn recent_vaults(s: &gio::Settings) -> Vec<PathBuf>;
// crate::app
pub fn run() -> glib::ExitCode;                          // plain `burrow`
pub struct App { /* settings, welcome: Option<Controller<Welcome>>, vault: Option<Vault> */ }
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> R;  // thread_local
impl App { pub fn start(&mut self); pub fn open_vault(&mut self, root: PathBuf); pub fn quit(&mut self); }
// crate::app::welcome
pub struct Welcome; pub enum WelcomeMsg { Create, OpenExisting, Chosen(PathBuf), Missing(PathBuf) }
```

**Draft brief:**
- **Schema keys:** `last-vault` (s), `recent-vaults` (as),
  `use-system-font` (b, true), `editor-font` (s, ""), `line-width` (enum
  narrow, medium, wide, full; default medium), `spell-check` (b, true),
  `show-markdown-syntax` (b, false).
- **Building and loading the schema:**
  - `build.rs` compiles the schema with `glib-compile-schemas` into
    `OUT_DIR`.
  - Find the schema with `SettingsSchemaSource::from_directory(OUT_DIR,
    default)`, falling back to the installed one.
  - Every test that touches settings uses `in_memory()`.
- **i18n:**
  - Use gettext-rs with `gettext-system`.
  - Add the pot script using xgettext's Rust parser.
  - Translations only show outside the `C` and `C.UTF-8` locales.
- **Entry point:** `main` runs `app::run()` when there are no arguments.
  Otherwise it runs the developer parser and `DevWindow` as now, with
  `allow_multiple_instances(true)`.
- **App lifecycle:**
  - Drive `relm4::main_adw_application()` with `startup` and `activate`.
  - A second launch presents the running instance.
  - Ctrl+Q runs `app.quit`.
- **Welcome window (F3, VLT-03):**
  - Copy exactly as the spec gives it.
  - **Create a Vault** opens a `gtk::FileDialog` folder chooser at
    `~/Documents`, suggesting a new `Notes` folder, and creates the folder.
  - **Open Existing Folder…** opens a folder chooser.
- **Missing vault (VLT-04):** if `last-vault` is set but missing, show the
  welcome window with the error banner "The vault at <path> couldn't be
  found.", styled with the error CSS rule.
- **This task's stub:** `App::open_vault` remembers the vault and, until
  Task 7, shows a placeholder window. Task 7 replaces it.
- **About dialog:** `adw::AboutDialog`, with the app name, version, GPL-3.0+
  licence and developer "Ben Paulsen".
- **Verification:** container screenshots of F3 and the missing-vault
  banner next to `design/mockups/F3-First-run.png`.

### Task 7: The vault service and note windows (WIN-01, WIN-02, WIN-03, WIN-05, VLT-02, VLT-04)

**Files:** Create `crates/burrow/src/app/vault.rs`, `crates/burrow/src/app/window/mod.rs`, `tools/xvfb/app.sh`. Modify `crates/burrow/src/app/app.rs`, `crates/burrow/src/app/mod.rs`, `crates/burrow/src/style.css`.

**Interfaces (produces):**
```rust
// crate::app::vault
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)] pub struct WinId(pub u32);
#[derive(Clone)] pub struct Vault(Rc<RefCell<Inner>>);
impl Vault {
    pub fn open(root: PathBuf, settings: gio::Settings) -> io::Result<Vault>; // scan, load .burrow, start nothing yet
    pub fn root(&self) -> PathBuf; pub fn name(&self) -> String;
    pub fn restore_windows(&self);                          // VLT-04: from state.json, or one window on the most recent note / empty state
    pub fn new_window(&self, note: Option<PathBuf>) -> WinId; // WIN-01; a note already open is presented instead
    pub fn claim(&self, win: WinId, note: &Path) -> Result<(), WinId>; // WIN-01: Err(owner) if open elsewhere
    pub fn release(&self, win: WinId);                      // the window's note is no longer open there
    pub fn present(&self, win: WinId);
    pub fn send(&self, win: WinId, msg: WinMsg);            // ctl.sender().send(msg).ok()
    pub fn window_closed(&self, win: WinId);                // drop the controller from an idle
    pub fn close_all(&self);                                // quit / switch vault: Close to every window
    pub fn note_viewed(&self, note: &Path);                 // recent list
    pub fn save_state(&self);                               // state.json now
    pub fn settings(&self) -> VaultSettings;
}
// crate::app::window
pub struct NoteWindow;
pub struct WinInit { pub vault: Vault, pub id: WinId, pub note: Option<PathBuf>, pub state: WindowState }
pub enum WinMsg {
    Open(PathBuf), OpenInNewWindow(PathBuf), NewNote,
    Renamed(PathBuf), ChangedOnDisk, DeletedOnDisk,
    Sidebar(SidebarEvent), Back, Forward, ToggleSidebar, SetRaw(bool), RenameNote,
    Autosave, Close, TreeChanged,
}
```

**Draft brief:**
- **Spike pattern (findings §1):** launch each window with
  `NoteWindow::builder().launch(init).detach()`, then
  `main_application().add_window`. The registry stores the controller under
  its `WinId`.
- **Borrowing rules:** never hold a `Vault` borrow across `launch`,
  `present`, `destroy` or any other GTK call that can run window code.
  `ctl.sender().send(..).ok()`, never `emit`.
- **Closing:** `close-request` → `WinMsg::Close` → `update` saves (Task 9
  adds that) → `root.destroy()` → `vault.window_closed(id)`.
- **Window layout (A1):**
  - an `adw::NavigationSplitView`, sidebar 272 px; F9 toggles it with the
    collapsed trick from the spike findings
  - a header bar whose title is the folder breadcrumb (WIN-02: the note's
    folder name, dim; the vault name for root notes)
  - the main menu with M3 items only (Global Constraints)
  - a toast overlay
  - the content: the note pane (Task 9) or the empty state E5 (WIN-05),
    which has the "New Note" button and the "or press Ctrl + N" hint.
- **This task's stub:** until Task 8, the sidebar is a placeholder; until
  Task 9, the note content is the dev editor (load-only, no saving).
- **Window state:** saved to `state.json` on close and quit (size, sidebar
  shown, note).
- **Shortcuts:**
  - Ctrl+Shift+N runs New Window (WIN-01), which opens on the most recently
    viewed note that isn't already open.
  - Ctrl+W closes the window.
- **`tools/xvfb/app.sh`:** runs the real app with a throwaway
  `XDG_CONFIG_HOME` and `--vault`-free launch. It writes `last-vault` into
  that config first, so no developer flag is needed.
- **Verification:** container screenshots of A1's layout (with a stub
  sidebar), E5, two windows, and New Window behaviour.

### Task 8: The sidebar tree and the vault switcher (NAV-01, NAV-03, VLT-05)

**Files:** Create `crates/burrow/src/app/sidebar.rs`, `crates/burrow/src/app/switcher.rs`. Modify `crates/burrow/src/app/vault.rs`, `crates/burrow/src/app/window/mod.rs`.

**Interfaces (produces):**
```rust
// crate::app::sidebar
pub struct TreeStore { /* root gio::ListStore of SidebarItem, children stores per folder */ }
impl TreeStore {
    pub fn new(entries: &[Entry]) -> TreeStore;            // folders and notes only
    pub fn insert(&self, root: &Path, rel: &Path, is_dir: bool); // sorted insert; a folder is scanned (watcher gotcha 1)
    pub fn remove(&self, rel: &Path);
    pub fn rename(&self, from: &Path, to: &Path);
    pub fn contains(&self, rel: &Path) -> bool;
}
glib::wrapper! { pub struct SidebarItem(ObjectSubclass<imp::SidebarItem>); } // properties: name, path, is-folder
pub enum SidebarEvent { Open(PathBuf), OpenInNewWindow(PathBuf), Rename(PathBuf), ExpandedChanged }
pub struct Sidebar { /* ListView over TreeListModel, expanded: HashSet<PathBuf> */ }
impl Sidebar {
    pub fn new(store: &TreeStore, expanded: &BTreeSet<PathBuf>, on_event: impl Fn(SidebarEvent) + 'static) -> Sidebar;
    pub fn widget(&self) -> &gtk::Widget;
    pub fn select(&self, note: Option<&Path>);             // expands ancestors, scrolls into view
    pub fn expanded(&self) -> BTreeSet<PathBuf>;
    pub fn reapply_expanded(&self);                        // after structural changes (G15)
    pub fn selected_folder(&self) -> Option<PathBuf>;      // NOTE-02 "where"
}
// crate::app::switcher
pub fn switcher_button(vault_name: &str, current: &Path, recent: &[PathBuf]) -> gtk::MenuButton; // D3; actions app.switch-vault(s), app.open-folder, app.new-vault, app.show-in-files
```

**Draft brief:**
- **Tree contents and order (NAV-01):** folders first, then notes, natural
  sort. The open note is selected. Loose notes sit at the root.
- **Expansion:** each window keeps its own expansion set, seeded from
  `state.expanded`. Changes write through to the vault-wide set.
- **Item display:** show notes by stem, without `.md`. A large or
  unreadable note still appears.
- **Keys (NAV-03):** a key controller on the list, active only while the
  tree has focus.
  - Arrows move. Enter opens. Shift+Enter opens in a new window.
  - F2 opens the note (if it isn't already open) and focuses its title.
  - Delete is reserved for M4: no-op, not bound.
  - The window-wide F2 is a bubble-phase `ShortcutController` (G16).
- **Mouse:** Ctrl+click opens in a new window (WIN-01).
- **Vault switcher (D3):**
  - It's the vault name in the sidebar header.
  - The popover lists recent vaults with their name and path, and a check
    on the current one.
  - Then **Open Folder as Vault…**, **New Vault…** and **Show in Files**
    (`gtk::FileLauncher` on the folder).
  - Switching saves everything, closes the vault's other windows, and opens
    the chosen vault in the current window (VLT-05).
    - **Simplification allowed:** close all windows and open the new vault's
      restored windows, if keeping the current window proves hard. Record
      that as a ruling.
- **Sidebar header (A1):** the sidebar toggle, the vault switcher, and New
  Note. The search toggle is M6: omit it.
- **Verification:** container screenshots next to A1, D3 and E5's sidebar
  ("No notes yet"), plus real-key checks with `drive.sh`.

### Task 9: Notes in windows: open, autosave, read-only and failed saves (FILE-01 to FILE-04, VLT-01, WIN-01)

**Files:** Create `crates/burrow/src/app/window/pane.rs`, `crates/burrow/src/app/dialogs.rs`. Modify `crates/burrow/src/app/window/mod.rs`, `crates/burrow/src/app/vault.rs`, `crates/burrow/src/editor/mod.rs`, `crates/burrow/src/note_header.rs`.

**Interfaces (produces):**
```rust
// crate::app::window::pane
pub struct Pane { /* doc: NoteDoc, editor: LiveEditor, header: NoteHeader, banner: adw::Banner, … */ }
impl Pane {
    pub fn open(vault: &Vault, rel: &Path, raw: bool, on_edit: impl Fn() + 'static) -> Pane; // fresh editor, deferred load (G17)
    pub fn widget(&self) -> &gtk::Widget;
    pub fn rel(&self) -> &Path;
    pub fn save(&mut self, vault: &Vault) -> SaveOutcome;  // FILE-02 check + write_note + vault.note_written
    pub fn set_raw(&self, raw: bool);
}
pub enum SaveOutcome { Saved, Clean, Failed, Conflict, Deleted }
// crate::app::dialogs
pub async fn unsaved_changes(parent: &impl IsA<gtk::Widget>, name: &str) -> UnsavedChoice; // FILE-04
pub enum UnsavedChoice { Cancel, Discard, TryAgain }
// crate::editor (additions)
impl LiveEditor { pub fn set_newline(&self, nl: &'static str); }  // FILE-01: Enter and pasted line breaks become nl
// Vault additions
impl Vault { pub fn note_written(&self, rel: &Path, hash: ContentHash); pub fn last_written(&self, rel: &Path) -> Option<ContentHash>; }
```

**Draft brief:**
- **Opening a note:**
  - Build a fresh `LiveEditor`, `NoteHeader` and scroller per note.
  - Call `load` after the first `after-paint` (G17).
  - Before opening, claim the note (WIN-01). If it's open elsewhere,
    present that window instead.
  - Opening a note saves the current one first.
  - Carry the spike's two leak fixes: `NoteHeader`'s strong reference, and
    the editor's `StyleManager` and adjustment handler IDs disconnected on
    drop.
  - Verify no leaks: switch notes 100 times and check that a `Weak` to each
    old editor is dead.
- **Autosave (FILE-02):** 1 s after the last edit (one `glib` timeout,
  reset on each edit), plus on switching notes, closing the window and quit.
  Each save:
  1. Reads the disk hash.
  2. Calls `NoteDoc::prepare_save`.
  3. Writes with `write_note`.
  4. Calls `note_written`.
  - A `Conflict` or `Deleted` result hands over to Task 11's banners. Until
    Task 11, log it and don't write.
- **Read-only notes:**
  - Invalid UTF-8 opens read-only, with the error banner "This note isn't
    valid UTF-8 text, so Burrow won't edit it."
  - Notes over 10 MB open read-only and unrendered, with the info banner
    "This note is too large to edit in Burrow."
  - Read-only notes are never saved.
- **CRLF (FILE-01):** in a CRLF file, typed and pasted newlines become
  `\r\n`. Do this in the editor's insert-text handling, keeping the undo
  step whole. A fidelity check proves it.
- **Failed saves (FILE-04):**
  - A failed write shows a persistent toast, "Couldn't save “Name”", with
    **Retry**.
  - The note stays dirty and retries on the next edit.
  - Closing the window, switching vault, or quitting with any failed save
    asks first, using the spec's copy and buttons: "Unsaved Changes" /
    "“Name” couldn't be saved." [Cancel] [Discard (destructive)] [Try Again
    (suggested)].
  - Make a save fail under Xvfb with a read-only *folder* (chmod 0555),
    since a read-only file is still replaced.
- **Verification:**
  - Unit tests where the logic allows.
  - Container checks: edit, wait 1.2 s, file changed. Open and close
    without editing: mtime unchanged (FILE-03).
  - Screenshots of the banners and the failed-save toast and dialog.

### Task 10: Titles: the title field, New Note, auto-titling and empty notes (NOTE-01 to NOTE-04)

**Files:** Modify `crates/burrow/src/app/window/pane.rs`, `crates/burrow/src/app/window/mod.rs`, `crates/burrow/src/app/vault.rs`, `crates/burrow/src/note_header.rs`.

**Interfaces (produces):**
```rust
impl Vault {
    pub fn new_note(&self, folder: &Path) -> io::Result<PathBuf>; // NOTE-02: creates "Untitled.md" (unique), marks auto-titled
    pub fn rename_note(&self, from: &Path, new_title: &str) -> Result<PathBuf, RenameFailure>; // NOTE-04; moves state paths, tree, window
    pub fn is_auto_titled(&self, rel: &Path) -> bool;
    pub fn fix_title(&self, rel: &Path);                           // committed title → fixed
    pub fn delete_empty_note(&self, rel: &Path);                   // NOTE-03 empty notes: fs::remove_file, not trash
}
pub enum RenameFailure { Invalid(TitleError), Taken, Io(io::Error) }
```

**Draft brief:**
- **Title field (NOTE-01):**
  - It shows the stem.
  - Enter or focus leaving commits the title. Esc reverts it.
  - Typing alone renames nothing.
- **Validation (NOTE-04):**
  - Forbidden characters are refused as you type, with a tooltip naming
    the character.
  - A taken name puts the field in its error state (the `error` CSS class)
    with the tooltip "A note with this name already exists", and doesn't
    rename.
  - Committing an invalid title reverts it.
- **Renaming:**
  - `fs::rename` within the folder.
  - Then update the tree, `state.json` and the window's `NoteDoc` path.
  - No link rewriting: that's M4.
- **F2 and Rename Note…** focus the field with its text selected.
- **New Note (NOTE-02):**
  - Ctrl+N, the New Note buttons in the sidebar header and E5.
  - It goes in the selected folder, or the selected note's folder, or the
    root, as the vault preference says.
  - It opens in the current window with the cursor in the body.
- **Auto-titled notes (NOTE-03):**
  - On every autosave and when the note closes:
    `title::auto_title(text, stem, siblings)`. Rename silently if the name
    changes, with no toast.
  - The title field shows the derived name in the faint text colour (the
    `dim-label` class) while auto-titled (board A3).
  - Committing a title fixes it.
- **Empty notes:** an auto-titled note whose body `is_empty_note` is
  deleted outright when the window navigates away or closes.
- **Verification:**
  - Container `drive.sh` runs: type a first line, wait, check the file was
    renamed. Commit a title. Try a taken name. Ctrl+N then close: no file
    left.
  - A screenshot next to A3.

### Task 11: Outside changes (VLT-08)

**Files:** Modify `crates/burrow/src/app/vault.rs`, `crates/burrow/src/app/window/pane.rs`, `crates/burrow/src/app/window/mod.rs`, `crates/burrow/src/editor/mod.rs`.

**Interfaces (produces):**
```rust
impl Vault { pub fn start_watching(&self); fn apply(&self, batch: Vec<Change>); }
impl LiveEditor { pub fn reload_keeping_position(&self, text: &str); } // keeps cursor (clamped) and scroll; undoable when user-initiated (E1 Reload)
```

**Draft brief:**
- **Bridge:** carry the spike's watcher bridge, a `relm4::channel` with a
  `spawn_local` future and a `Weak<Inner>`.
- **`apply` steps:**
  1. Remap renames simultaneously (`watch::remap`).
  2. Update the tree, `state.json` paths and open windows.
  3. For a `Present` folder, rescan it.
  4. For a `Present` known note, compare its disk hash with
     `last_written`, or the window's saved hash. Equal is ignored (own
     write). Otherwise the window gets `ChangedOnDisk`.
  5. A `Removed` open note gets `DeletedOnDisk`.
  6. `Rescan` rescans everything and diffs.
- **Outside rename:** the window follows the file to its new path, with no
  banner (`Renamed`).
- **Window side:**
  - `ChangedOnDisk`:
    - no unsaved edits: `reload_keeping_position`, silently
    - unsaved edits: the E1 error banner, "This note was changed by another
      app while you were editing it." [Keep Mine (flat)] [Reload
      (destructive)]
    - Keep Mine writes the buffer immediately (forced save). Reload
      replaces the buffer with the disk version, as one undoable step.
  - `DeletedOnDisk`: the banner "This note was deleted by another app."
    [Keep Mine] re-creates the file, or [Close Note] shows the empty state
    or the most recent other note.
- **Verification:**
  - Container runs with a shell writing to the vault while the app runs:
    an outside edit with no local edits reloads silently, and the cursor
    stays.
  - An outside edit with local edits shows E1. Screenshot it next to the
    mockup.
  - An outside rename: the window follows.
  - An outside delete shows its banner.
  - A new file appears in the tree within 1 s.
  - A `mkdir -p` with a file in it appears too.

### Task 12: History and per-window syntax (NAV-07, ED-06, WIN-03)

**Files:** Modify `crates/burrow/src/app/window/mod.rs`. Create `crates/burrow-core/src/history.rs` with tests (pure back and forward stacks).

**Interfaces (produces):**
```rust
// burrow_core::history
pub struct History { /* back: Vec<PathBuf>, forward: Vec<PathBuf> */ }
impl History { pub fn visit(&mut self, from: Option<&Path>); pub fn back(&mut self, current: &Path) -> Option<PathBuf>; pub fn forward(&mut self, current: &Path) -> Option<PathBuf>;
               pub fn rename(&mut self, from: &Path, to: &Path); pub fn remove(&mut self, p: &Path); }
```

**Draft brief:**
- **Alt+Left and Alt+Right:**
  - GtkSourceView's `move-words` handles these keys before any window
    shortcut. Claim them in the capture phase on the window (milestone 2's
    binding audit).
  - They skip notes that are gone, and notes open in another window
    (present that window instead? No: skip them and record the ruling).
- **Show Markdown Syntax:**
  - A stateful `win.show-syntax` action, shown with a checkmark in the
    menu, on Ctrl+M (moving it off `DevWindow`'s local shortcut for app
    windows).
  - It starts from the GSettings key and is never written back (Ben).
  - It applies to the window's current and later notes.
- **Verification:** real keys in the container.

### Task 13: Milestone 2's carried items (ED-08, ED-09, ED-11, TEST-02, PERF-01)

**Files:** `crates/burrow/src/editor/*`, `crates/burrow/src/dev/fidelity.rs`, `crates/burrow/src/dev/bench.rs`, `crates/burrow/src/note_header.rs`.

**Draft brief:** do each item in the M2 plan's "Deferred" table marked M3,
and each item in "For milestone 3" and "Deferred to milestone 3" not already
covered by Tasks 9 and 11:
- Space tags and table heights should grow back on resize.
- The icon cache should follow the theme and size.
- Fix the Task 12/13 fidelity test weaknesses:
  - the vacuous `reveal_sweep`
  - a SKIP that should fail
  - `block_on` without a timeout
  - a nav check that only prints
  - the tautological open-cursor check
  - no real-pointer check
  - no save check.
- Fix the note header over-measuring at width 0.
- Follow the monospace font change (the StyleManager handlers are
  disconnected in Task 9).
- A re-parse should respect `pointer_down`.
- Raw-mode undo vs the front-matter guard: clear undo on a raw switch, or
  bypass the guard while undoing.
- `style_mismatches` should check the pill-room and pill-indent tags.
- `SPACE_WIDTH` should come from the font instead of the hard-coded 5.0.
- A fence directly after a heading should not sit 2 px low.
- The reveal path should follow a hidden run forward for adjacent fenced
  blocks.
- Test real images wider than the column at narrow width.

Each item gets a check shown RED first where it's testable. Items that turn
out larger than expected may be deferred again with a ruling. Don't let this
task balloon.

### Task 14: Close out milestone 3

**Draft brief:**
- **Full verification:**
  - tests, clippy and fmt
  - fidelity on r1, spacing, home-server and long-5000
  - the release bench, including a note-open timing through the real app
    path (PERF-03: 1 MB note under 200 ms)
  - `tools/i18n/update-pot.sh` produces a pot containing every new string.
- **Plan updates:** an "As built" section, and ticked boxes.
- **Ben's checklist (fish commands):**
  - generate the test vault into `$HOME/burrow-test-vault`
  - run `cargo run --release -p burrow`
  - first run, creating a vault and opening the test vault
  - edit in two windows
  - edit the same file in another editor, with and without local edits
  - rename a note by typing its first line
  - quit while a save has failed (chmod a folder)
  - dark mode and narrow windows
  - with the decisions and rulings list.
