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
| `crates/burrow/src/app/sidebar.rs` | `TreeStore` (shared), `SidebarItem`, `Sidebar` (per window), keys (NAV-01, NAV-03) | 7 (stub), 8, 10 |
| `crates/burrow/src/app/window/notice.rs` | The two-button banner for E1 and the deleted note (VLT-08) | 11 |
| `crates/burrow/src/app/probe.rs` | Developer probes: open timing (`BURROW_TRACE_OPEN`) and the leak check (`BURROW_LEAK_PROBE`) | 9 |
| `crates/burrow-core/src/history.rs` | Back and forward stacks (NAV-07) | 12 |
| `data/icons/hicolor/scalable/apps/tech.benpaulsen.Burrow.svg` | Interim app icon for the welcome window and About | 6 |
| `crates/burrow/src/app/switcher.rs` | Vault switcher popover D3 (VLT-05) | 8 |
| `crates/burrow/src/app/window/pane.rs` | `Pane`: a note's editor, header and document; autosave, banners, title field | 9, 10, 11 |
| `crates/burrow/src/app/dialogs.rs` | Unsaved Changes alert (FILE-04) | 9 |
| `crates/burrow/src/editor/*`, `crates/burrow/src/note_header.rs` | Leak fixes, keep-position reload, CRLF newlines, milestone 2's carried items | 9, 11, 13 |
| `tools/xvfb/app.sh` | Run the real app on a vault in the container | 7 |
| `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` | §20 decisions, new §6.1 rows | 0, and any task that adds a GTK workaround |

---

## How this plan was built, and how it executes

Every task below was implemented for real while the plan was written: each
section is generated from verified code, not written ahead of it. The work
ran in this order:

1. **Spike.** A throwaway spike settled the risky architecture. Its findings
   are in `docs/superpowers/plans/2026-11-11-burrow-m3-spike-findings.md`,
   and its code is on the local branch `m3-spike`.
2. **Stage A, in parallel.** Tasks 1–5 were each implemented test-first in
   their own worktree. Each was reviewed, fixed, and then merged on the
   staging branch `m3-draft`.
3. **Stages B and C, in sequence.** Tasks 6–13 were implemented one at a
   time on `m3-draft`. Each was reviewed by a separate agent, and its
   findings were fixed before the next task started.
4. **Rulings.** Every ruling made along the way is in spec §20.

Each task's steps reproduce its commits on `m3-draft` exactly. Some later
fix rounds appear as extra steps at the end of a task, so read every task to
its end.

**Execution, once Ben approves this plan:** merge `m3-draft` into `m3-vault`,
then do Task 14. Reimplementing Tasks 1–13 from this text would reproduce the
same commits, so nobody does it. The text is the record and the review
surface.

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

### Task 1: Vault scan, natural sort and the test vault (VLT-01, NAV-01)

**Files:** Create `crates/burrow-core/src/vault/mod.rs`, `crates/burrow-core/examples/test_vault.rs`, `crates/burrow-core/tests/vault_scan.rs`. Modify `crates/burrow-core/src/lib.rs` (`pub mod vault;`), `crates/burrow-core/src/fixture.rs`.

**Interfaces:**
```rust
// burrow_core::vault
pub const LARGE_NOTE_BYTES: u64 = 10 * 1024 * 1024;
pub enum EntryKind { Folder, Note { large: bool }, Image, Other }
pub struct Entry { pub path: PathBuf /* vault-relative */, pub kind: EntryKind, pub symlink: bool }
pub fn is_hidden_name(name: &OsStr) -> bool;
pub fn is_note_path(p: &Path) -> bool;
pub fn is_image_path(p: &Path) -> bool;
pub fn scan(root: &Path) -> io::Result<Vec<Entry>>;
pub fn scan_folder(root: &Path, rel: &Path) -> io::Result<Vec<Entry>>;
pub fn natural_cmp(a: &str, b: &str) -> Ordering;
pub fn sort_entries(entries: &mut [Entry]);
// burrow_core::fixture
pub fn write_test_vault(dir: &Path) -> io::Result<()>;
```
Behaviour notes: `sort_entries` gives depth-first order (each folder's
contents directly after it; subfolders before files; `natural_cmp` per name).
`natural_cmp` folds accents (NFD, drop combining marks, lowercase) so `Äpfel`
sorts beside `apfel`; ties break by shorter remainder, then lowercase text,
then bytes. `scan_folder(root, "")` equals `scan(root)`;
an unreadable `rel` is an error. A symlink to a folder or a broken symlink is
`Other` with `symlink: true`.

**Verification:** unit-tested (`cargo test -p burrow-core --test vault_scan`, 14 tests; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo fmt --check`).

- [x] **Step 1: Write the failing tests**

Create `crates/burrow-core/tests/vault_scan.rs`:

```rust
//! Vault scan, natural sort and the generated test vault (VLT-01, NAV-01).

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

use burrow_core::fixture::write_test_vault;
use burrow_core::vault::{
    Entry, EntryKind, LARGE_NOTE_BYTES, is_hidden_name, is_image_path, is_note_path, natural_cmp,
    scan, scan_folder, sort_entries,
};

fn touch(root: &Path, rel: &str, body: &[u8]) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, body).unwrap();
}

fn entry(path: &str, kind: EntryKind) -> Entry {
    Entry {
        path: PathBuf::from(path),
        kind,
        symlink: false,
    }
}

fn note() -> EntryKind {
    EntryKind::Note { large: false }
}

fn paths(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| e.path.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn natural_cmp_orders_digit_runs_numerically() {
    assert_eq!(natural_cmp("note 2", "note 10"), Ordering::Less);
    assert_eq!(natural_cmp("note 10", "note 2"), Ordering::Greater);
    assert_eq!(natural_cmp("a1b2", "a1b10"), Ordering::Less);
    assert_eq!(natural_cmp("x", "x"), Ordering::Equal);
}

#[test]
fn natural_cmp_ignores_case() {
    assert_eq!(natural_cmp("a", "B"), Ordering::Less);
    assert_eq!(natural_cmp("B", "a"), Ordering::Greater);
}

#[test]
fn natural_cmp_folds_accents_so_equal_bases_sort_together() {
    // The accent only breaks a tie between otherwise equal names.
    assert_eq!(natural_cmp("Äpfel", "apfel"), Ordering::Greater);
    assert_eq!(natural_cmp("Äpfel", "apfelz"), Ordering::Less);
    assert_eq!(natural_cmp("Äpfel", "Zebra"), Ordering::Less);
}

#[test]
fn natural_cmp_is_stable_for_names_differing_only_in_case() {
    assert_eq!(natural_cmp("Abc", "abc"), "Abc".cmp("abc"));
    assert_ne!(natural_cmp("Abc", "abc"), Ordering::Equal);
    assert_eq!(
        natural_cmp("abc", "Abc"),
        natural_cmp("Abc", "abc").reverse()
    );
}

#[test]
fn natural_cmp_handles_huge_and_leading_zero_runs() {
    let big = "9".repeat(40);
    let bigger = format!("1{}", "0".repeat(40));
    assert_eq!(natural_cmp(&big, &bigger), Ordering::Less);
    assert_eq!(natural_cmp("a2", "a02"), "a2".cmp("a02"));
    assert_eq!(natural_cmp("a02", "a10"), Ordering::Less);
}

#[test]
fn path_predicates() {
    assert!(is_hidden_name(".burrow".as_ref()));
    assert!(!is_hidden_name("note.md".as_ref()));
    assert!(is_note_path(Path::new("a/b.md")));
    assert!(is_note_path(Path::new("B.MD")));
    assert!(is_note_path(Path::new("B.Md")));
    assert!(!is_note_path(Path::new("b.markdown")));
    assert!(!is_note_path(Path::new("md")));
    assert!(is_image_path(Path::new("p.PNG")));
    for ext in ["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp"] {
        assert!(is_image_path(Path::new(&format!("x.{ext}"))), "{ext}");
    }
    assert!(!is_image_path(Path::new("x.txt")));
}

#[test]
fn sort_entries_puts_folders_first_per_parent() {
    let mut v = vec![
        entry("b.md", note()),
        entry("Z/inner.md", note()),
        entry("a.md", note()),
        entry("Z", EntryKind::Folder),
        entry("A/x.md", note()),
        entry("A", EntryKind::Folder),
        entry("A/sub", EntryKind::Folder),
        entry("A/sub/deep.md", note()),
    ];
    sort_entries(&mut v);
    assert_eq!(
        paths(&v),
        [
            "A",
            "A/sub",
            "A/sub/deep.md",
            "A/x.md",
            "Z",
            "Z/inner.md",
            "a.md",
            "b.md"
        ]
    );
}

#[test]
fn scan_lists_only_notes_images_folders_and_skips_dot_entries() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    touch(r, "a.md", b"x");
    touch(r, "UP.MD", b"x");
    touch(r, "old.markdown", b"x");
    touch(r, "pic.PNG", b"x");
    touch(r, "data.bin", b"x");
    touch(r, ".hidden.md", b"x");
    touch(r, ".obsidian/app.json", b"{}");
    touch(r, ".trash/gone.md", b"x");
    touch(r, ".burrow/index.db", b"x");
    touch(r, "dir/.secret.md", b"x");
    touch(r, "dir/n.md", b"x");
    fs::create_dir(r.join("empty")).unwrap();

    let got = scan(r).unwrap();
    let kinds: Vec<_> = got
        .iter()
        .map(|e| (e.path.to_str().unwrap(), e.kind.clone()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("dir", EntryKind::Folder),
            ("dir/n.md", note()),
            ("empty", EntryKind::Folder),
            ("a.md", note()),
            ("data.bin", EntryKind::Other),
            ("old.markdown", EntryKind::Other),
            ("pic.PNG", EntryKind::Image),
            ("UP.MD", note()),
        ]
    );
    assert!(got.iter().all(|e| !e.symlink));
}

#[test]
fn scan_marks_large_notes_only_above_the_limit() {
    let t = tempfile::tempdir().unwrap();
    let f = fs::File::create(t.path().join("exact.md")).unwrap();
    f.set_len(LARGE_NOTE_BYTES).unwrap();
    let f = fs::File::create(t.path().join("over.md")).unwrap();
    f.set_len(LARGE_NOTE_BYTES + 1).unwrap();
    let got = scan(t.path()).unwrap();
    assert_eq!(got[0], entry("exact.md", EntryKind::Note { large: false }));
    assert_eq!(got[1], entry("over.md", EntryKind::Note { large: true }));
}

#[cfg(unix)]
#[test]
fn scan_handles_symlinks() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    touch(r, "real/inner.md", b"x");
    touch(r, "target.md", &[b'x'; 20]);
    symlink(r.join("real"), r.join("linkdir")).unwrap();
    symlink(r.join("target.md"), r.join("linknote.md")).unwrap();
    symlink(r.join("missing.md"), r.join("broken.md")).unwrap();

    let got = scan(r).unwrap();
    assert_eq!(
        paths(&got),
        [
            "real",
            "real/inner.md",
            "broken.md",
            "linkdir",
            "linknote.md",
            "target.md"
        ]
    );
    let by = |p: &str| got.iter().find(|e| e.path == Path::new(p)).unwrap().clone();
    assert_eq!(
        by("linkdir"),
        Entry {
            path: "linkdir".into(),
            kind: EntryKind::Other,
            symlink: true
        }
    );
    assert_eq!(
        by("linknote.md"),
        Entry {
            path: "linknote.md".into(),
            kind: note(),
            symlink: true
        }
    );
    assert_eq!(by("broken.md").kind, EntryKind::Other);
    assert!(by("broken.md").symlink);
    assert!(!by("target.md").symlink);
}

#[cfg(unix)]
#[test]
fn symlinked_note_size_comes_from_its_target() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    let big = fs::File::create(r.join("big.md")).unwrap();
    big.set_len(LARGE_NOTE_BYTES + 1).unwrap();
    symlink("big.md", r.join("link.md")).unwrap();
    let got = scan(r).unwrap();
    let l = got.iter().find(|e| e.path == Path::new("link.md")).unwrap();
    assert_eq!(l.kind, EntryKind::Note { large: true });
    assert!(l.symlink);
}

#[cfg(unix)]
#[test]
fn unreadable_subfolder_is_skipped_but_unreadable_root_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    touch(r, "open/a.md", b"x");
    touch(r, "locked/b.md", b"x");
    fs::set_permissions(r.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    // Root can read anything; skip the check then.
    let can_read = fs::read_dir(r.join("locked")).is_ok();
    let got = scan(r).unwrap();
    fs::set_permissions(r.join("locked"), fs::Permissions::from_mode(0o755)).unwrap();
    if !can_read {
        assert_eq!(paths(&got), ["locked", "open", "open/a.md"]);
    }
    assert!(scan(&r.join("nope")).is_err());
}

#[test]
fn scan_folder_lists_one_folder_recursively_with_vault_relative_paths() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    touch(r, "top.md", b"x");
    touch(r, "A/one.md", b"x");
    touch(r, "A/B/two.md", b"x");
    touch(r, "A/.hid.md", b"x");
    touch(r, "C/three.md", b"x");
    let got = scan_folder(r, Path::new("A")).unwrap();
    assert_eq!(paths(&got), ["A/B", "A/B/two.md", "A/one.md"]);
    assert!(scan_folder(r, Path::new("gone")).is_err());
    assert_eq!(scan_folder(r, Path::new("")).unwrap(), scan(r).unwrap());
}

#[test]
fn generated_test_vault_scans_to_the_expected_entries() {
    let t = tempfile::tempdir().unwrap();
    write_test_vault(t.path()).unwrap();
    let got = scan(t.path()).unwrap();
    let list: Vec<String> = got
        .iter()
        .map(|e| {
            let k = match &e.kind {
                EntryKind::Folder => "folder",
                EntryKind::Note { large: false } => "note",
                EntryKind::Note { large: true } => "large",
                EntryKind::Image => "image",
                EntryKind::Other => "other",
            };
            format!(
                "{k}{} {}",
                if e.symlink { "@" } else { "" },
                e.path.display()
            )
        })
        .collect();
    assert_eq!(
        list,
        [
            "folder attachments",
            "image attachments/pic.png",
            "folder Empty folder",
            "folder Projects",
            "folder Projects/Homelab",
            "note Projects/Homelab/Network.md",
            "note Projects/Plan.md",
            "folder Recipes",
            "note Recipes/Pancakes.md",
            "note apple.md",
            "note Banana.md",
            "note BOM.md",
            "note CRLF.md",
            "large Huge.md",
            "note Long note.md",
            "note No trailing newline.md",
            "note Not UTF-8.md",
            "note Note 1.md",
            "note Note 2.md",
            "note Note 10.md",
            "note@ Plan link.md",
            "note R1 reference.md",
            "other@ Recipes link",
            "note Unicode — ✓ café.md",
        ]
    );
    let png = fs::read(t.path().join("attachments/pic.png")).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        fs::read(t.path().join("Not UTF-8.md")).unwrap(),
        [0xFF, 0xFE]
    );
    assert!(
        fs::read(t.path().join("BOM.md"))
            .unwrap()
            .starts_with(b"\xEF\xBB\xBF")
    );
    assert!(
        fs::read_to_string(t.path().join("CRLF.md"))
            .unwrap()
            .contains("\r\n")
    );
    assert!(
        !fs::read_to_string(t.path().join("No trailing newline.md"))
            .unwrap()
            .ends_with('\n')
    );
    assert_eq!(
        fs::metadata(t.path().join("Huge.md")).unwrap().len(),
        LARGE_NOTE_BYTES + 1
    );
    assert!(t.path().join(".obsidian/app.json").exists());
}
```

- [x] **Step 2: Run and see them fail**

Run: `cargo test -p burrow-core --test vault_scan`
Expected: compile errors, `unresolved import burrow_core::vault` and no `write_test_vault` in `burrow_core::fixture`.

- [x] **Step 3: Implement the vault module**

In `crates/burrow-core/Cargo.toml` add `unicode-normalization = "0.1"` to `[dependencies]` (before `unicode-segmentation`; the lock file gains the dependency edge). In `crates/burrow-core/src/lib.rs` add `pub mod vault;` after `pub mod title;`. Create `crates/burrow-core/src/vault/mod.rs` (tasks 2 and 4 add `pub mod state;` and `pub mod watch;` at the marked comment):

```rust
//! The vault on disk: scanning, classification and natural sort (VLT-01, NAV-01).

// Submodules (`pub mod state;`, `pub mod watch;`) are declared here.

use std::cmp::Ordering;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Notes bigger than this open read-only or not at all (`large`).
pub const LARGE_NOTE_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Folder,
    Note { large: bool },
    Image,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Relative to the vault root.
    pub path: PathBuf,
    pub kind: EntryKind,
    pub symlink: bool,
}

/// Dot-files and dot-folders (`.burrow`, `.obsidian`, `.trash`, …) are not
/// part of the vault.
pub fn is_hidden_name(name: &OsStr) -> bool {
    name.as_encoded_bytes().first() == Some(&b'.')
}

fn has_extension(p: &Path, matches: impl Fn(&str) -> bool) -> bool {
    p.extension().and_then(OsStr::to_str).is_some_and(matches)
}

/// Extension exactly `md`, in any case (`.MD` counts, `.markdown` doesn't).
pub fn is_note_path(p: &Path) -> bool {
    has_extension(p, |e| e.eq_ignore_ascii_case("md"))
}

pub fn is_image_path(p: &Path) -> bool {
    const EXTS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp"];
    has_extension(p, |e| EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The whole vault, sorted.
pub fn scan(root: &Path) -> io::Result<Vec<Entry>> {
    scan_folder(root, Path::new(""))
}

/// One folder of the vault, recursively; paths stay vault-relative. An
/// unreadable `rel` is an error, an unreadable folder below it is skipped.
pub fn scan_folder(root: &Path, rel: &Path) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    walk(root, rel, &mut out, true)?;
    sort_entries(&mut out);
    Ok(out)
}

fn walk(root: &Path, rel: &Path, out: &mut Vec<Entry>, top: bool) -> io::Result<()> {
    let dir = match fs::read_dir(root.join(rel)) {
        Ok(d) => d,
        Err(e) if top => return Err(e),
        Err(_) => return Ok(()),
    };
    for item in dir {
        let Ok(item) = item else { continue };
        let name = item.file_name();
        if is_hidden_name(&name) {
            continue;
        }
        let path = rel.join(&name);
        let Ok(meta) = fs::symlink_metadata(item.path()) else {
            continue;
        };
        let symlink = meta.file_type().is_symlink();
        // A symlink is classified by its target (size included); a broken
        // one is `Other`.
        let target = if symlink {
            fs::metadata(item.path()).ok()
        } else {
            Some(meta)
        };
        let kind = match &target {
            Some(m) if m.is_dir() && !symlink => EntryKind::Folder,
            Some(m) if m.is_file() && is_note_path(&path) => EntryKind::Note {
                large: m.len() > LARGE_NOTE_BYTES,
            },
            Some(m) if m.is_file() && is_image_path(&path) => EntryKind::Image,
            _ => EntryKind::Other,
        };
        let is_folder = kind == EntryKind::Folder;
        out.push(Entry {
            path: path.clone(),
            kind,
            symlink,
        });
        if is_folder {
            walk(root, &path, out, false)?;
        }
    }
    Ok(())
}

/// Case- and accent-insensitive, digit runs compared as numbers (`note 2` <
/// `note 10`, `Äpfel` beside `apfel`). Names equal after folding order by
/// shorter remainder, then lowercase text, then bytes, so the order is total
/// and stable.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    natural_cmp_folded(&fold(a), &fold(b), a, b)
}

/// Decompose, drop combining marks, lowercase.
fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// `natural_cmp` with the folds precomputed (`fa` of `a`, `fb` of `b`).
fn natural_cmp_folded(fa: &str, fb: &str, a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (fa, fb);
    while let (Some(cx), Some(cy)) = (x.chars().next(), y.chars().next()) {
        if cx.is_ascii_digit() && cy.is_ascii_digit() {
            let (nx, rx) = split_digits(x);
            let (ny, ry) = split_digits(y);
            let (tx, ty) = (nx.trim_start_matches('0'), ny.trim_start_matches('0'));
            let ord = tx.len().cmp(&ty.len()).then_with(|| tx.cmp(ty));
            if ord != Ordering::Equal {
                return ord;
            }
            (x, y) = (rx, ry);
        } else {
            if cx != cy {
                return cx.cmp(&cy);
            }
            (x, y) = (&x[cx.len_utf8()..], &y[cy.len_utf8()..]);
        }
    }
    x.len()
        .cmp(&y.len())
        .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
        .then_with(|| a.cmp(b))
}

fn split_digits(s: &str) -> (&str, &str) {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    s.split_at(end)
}

/// Depth-first order: in each folder, subfolders first, then the rest, each
/// group by `natural_cmp` on the name.
pub fn sort_entries(entries: &mut [Entry]) {
    /// Per path component: (is not a folder, name, folded name). Every parent
    /// component is a folder, the last is as classified.
    type Key = Vec<(bool, String, String)>;
    fn key(e: &Entry) -> Key {
        let names: Vec<String> = e
            .path
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let last = names.len().saturating_sub(1);
        let leaf_is_file = e.kind != EntryKind::Folder;
        names
            .into_iter()
            .enumerate()
            .map(|(i, n)| {
                let folded = fold(&n);
                (i == last && leaf_is_file, n, folded)
            })
            .collect()
    }
    let mut keyed: Vec<(Key, Entry)> = entries.iter().cloned().map(|e| (key(&e), e)).collect();
    keyed.sort_by(|(a, _), (b, _)| {
        for ((ta, na, fa), (tb, nb, fb)) in a.iter().zip(b) {
            let ord = ta.cmp(tb).then_with(|| natural_cmp_folded(fa, fb, na, nb));
            if ord != Ordering::Equal {
                return ord;
            }
        }
        a.len().cmp(&b.len())
    });
    for (slot, (_, e)) in entries.iter_mut().zip(keyed) {
        *slot = e;
    }
}
```

- [x] **Step 4: Implement the test vault**

In `crates/burrow-core/src/fixture.rs`, add after the module doc comment (before `/// Front matter, as on board R1.`):

```rust
use std::path::Path;
use std::{fs, io};
```

Append at the end of the file:

```rust
/// A valid 1x1 PNG (for the test vault's `attachments/pic.png`).
const PIXEL_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xFF, 0xFF, 0x3F,
    0x00, 0x05, 0xFE, 0x02, 0xFE, 0xA7, 0x35, 0x81, 0x84, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// Write Ben's checklist vault into `dir` (M3 manual checks): folders, natural
/// sort names, the R1 and long notes, awkward encodings, a note over the
/// large-note limit, symlinks and hidden entries. Deterministic.
pub fn write_test_vault(dir: &Path) -> io::Result<()> {
    let w = |rel: &str, body: &[u8]| -> io::Result<()> {
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(p, body)
    };
    fs::create_dir_all(dir.join("Empty folder"))?;
    w(
        "Projects/Plan.md",
        b"# Plan\n\nSee [[Network]] and [[Pancakes]].\n",
    )?;
    w(
        "Projects/Homelab/Network.md",
        b"# Network\n\n- router\n- switch\n",
    )?;
    w(
        "Recipes/Pancakes.md",
        b"# Pancakes\n\n- [x] flour\n- [x] eggs\n",
    )?;
    for name in ["Note 1", "Note 2", "Note 10", "apple", "Banana"] {
        w(&format!("{name}.md"), format!("# {name}\n").as_bytes())?;
    }
    w("R1 reference.md", r1_note().as_bytes())?;
    w("Long note.md", long_note(5000).as_bytes())?;
    w("CRLF.md", b"# CRLF\r\n\r\nSecond line.\r\n")?;
    w(
        "BOM.md",
        b"\xEF\xBB\xBF# BOM\n\nStarts with a byte order mark.\n",
    )?;
    w(
        "No trailing newline.md",
        b"# No trailing newline\n\nLast line",
    )?;
    w("Not UTF-8.md", &[0xFF, 0xFE])?;
    w(
        "Unicode \u{2014} \u{2713} caf\u{e9}.md",
        "# Caf\u{e9} \u{2713}\n".as_bytes(),
    )?;
    w(".obsidian/app.json", b"{}\n")?;
    w("attachments/pic.png", PIXEL_PNG)?;

    // Huge.md: one byte over the large-note limit, of generated text.
    let want = 10 * 1024 * 1024 + 1;
    let line = "Huge note, generated filler text.\n";
    let mut huge = line.repeat(want / line.len() + 1).into_bytes();
    huge.truncate(want);
    w("Huge.md", &huge)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("Projects/Plan.md", dir.join("Plan link.md"))?;
        symlink("Recipes", dir.join("Recipes link"))?;
    }
    Ok(())
}
```

Create `crates/burrow-core/examples/test_vault.rs`:

```rust
//! Write Ben's checklist vault: `cargo run -q -p burrow-core --example test_vault -- DIR`.
//! Refuses a non-empty DIR.

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(dir) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("usage: test_vault DIR");
        return ExitCode::from(2);
    };
    if std::fs::read_dir(&dir).is_ok_and(|mut d| d.next().is_some()) {
        eprintln!("{} is not empty; refusing to write into it", dir.display());
        return ExitCode::FAILURE;
    }
    let result =
        std::fs::create_dir_all(&dir).and_then(|()| burrow_core::fixture::write_test_vault(&dir));
    match result {
        Ok(()) => {
            println!("wrote {}", dir.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{}: {e}", dir.display());
            ExitCode::FAILURE
        }
    }
}
```

- [x] **Step 5: Run and see them pass**

Run: `cargo test -p burrow-core && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`
Expected: all pass (14 tests in `vault_scan`). Also `cargo run -q -p burrow-core --example test_vault -- $(mktemp -d)/v` writes the vault; a second run on the same directory exits 1 with "is not empty".

- [x] **Step 6: Commit**

```
feat(core): vault scan, natural sort and test vault (VLT-01, NAV-01)
```

Then, as a second commit (fold accents, coordinator ruling):

```
fix(core): fold accents in natural sort (NAV-01)
```

(If reproducing from scratch, the code above is already the final version; one commit is fine.)

---

### Task 2: `.burrow/` settings and state (VLT-02)

**Files:** Create `crates/burrow-core/src/vault/state.rs`, `crates/burrow-core/tests/vault_state.rs`. Modify `crates/burrow-core/Cargo.toml` (add `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"` under `[dependencies]`), `crates/burrow-core/src/lib.rs` (add `pub mod vault;` after `pub mod title;`). Create `crates/burrow-core/src/vault/mod.rs` containing only `pub mod state;` if Task 1 hasn't merged (the controller merges).

**Interfaces:** as in the brief, built exactly. Paths are `PathBuf`, stored vault-relative with `/` separators. `load_*` never writes. `load_state` drops stored paths that are absolute or contain `..` (a window's `note` becomes `None`). `remove_path` leaves a window open with `note = None`. Invalid files log to stderr with `eprintln!`.

**Verification:** unit-tested (`cargo test -p burrow-core --test vault_state`: 16 tests; plus `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check`).

- [x] **Step 1: Write the failing tests**

Add the dependency lines, `pub mod vault;` in lib.rs, and a `vault/mod.rs` with `pub mod state;`. Create `crates/burrow-core/tests/vault_state.rs`:

```rust
use burrow_core::vault::state::*;
use std::path::{Path, PathBuf};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

#[test]
fn settings_defaults() {
    let d = tempfile::tempdir().unwrap();
    let s = load_settings(d.path());
    assert_eq!(s.new_notes_in, NewNotesIn::CurrentFolder);
    assert_eq!(s.attachment_folder, "attachments");
    assert!(s.use_obsidian_property_types);
}

#[test]
fn settings_round_trip_and_kebab_keys() {
    let d = tempfile::tempdir().unwrap();
    let s = VaultSettings {
        new_notes_in: NewNotesIn::VaultRoot,
        attachment_folder: "files".into(),
        use_obsidian_property_types: false,
    };
    save_settings(d.path(), &s).unwrap();
    assert_eq!(load_settings(d.path()), s);
    let raw = std::fs::read_to_string(burrow_dir(d.path()).join("settings.json")).unwrap();
    assert!(raw.contains("\"new-notes-in\": \"vault-root\""), "{raw}");
}

#[test]
fn settings_ignore_unknown_and_fill_missing() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(burrow_dir(d.path())).unwrap();
    std::fs::write(
        burrow_dir(d.path()).join("settings.json"),
        r#"{"attachment-folder": "pics", "future-thing": 3}"#,
    )
    .unwrap();
    let s = load_settings(d.path());
    assert_eq!(s.attachment_folder, "pics");
    assert_eq!(s.new_notes_in, NewNotesIn::CurrentFolder);
}

#[test]
fn state_round_trip() {
    let d = tempfile::tempdir().unwrap();
    let mut s = VaultState::default();
    s.auto_titled.insert(p("a/b.md"));
    s.expanded.insert(p("a"));
    s.recent = vec![p("a/b.md"), p("c.md")];
    s.windows.push(WindowState {
        note: Some(p("a/b.md")),
        width: 800,
        height: 600,
        sidebar_shown: false,
    });
    save_state(d.path(), &s).unwrap();
    assert_eq!(load_state(d.path()), s);
    let raw = std::fs::read_to_string(burrow_dir(d.path()).join("state.json")).unwrap();
    assert!(
        raw.contains("a/b.md") && raw.contains("auto-titled"),
        "{raw}"
    );
}

#[test]
fn window_defaults() {
    let w: WindowState = serde_json::from_str("{}").unwrap();
    assert_eq!(w.note, None);
    assert_eq!((w.width, w.height, w.sidebar_shown), (1000, 760, true));
}

#[test]
fn missing_state_is_default() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(load_state(d.path()), VaultState::default());
}

#[test]
fn invalid_state_loads_default_and_is_left_alone() {
    let d = tempfile::tempdir().unwrap();
    let dir = burrow_dir(d.path());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("state.json"), "{ not json").unwrap();
    assert_eq!(load_state(d.path()), VaultState::default());
    assert_eq!(
        std::fs::read_to_string(dir.join("state.json")).unwrap(),
        "{ not json"
    );
    std::fs::write(dir.join("settings.json"), "[1,2]").unwrap();
    assert_eq!(load_settings(d.path()), VaultSettings::default());
    assert_eq!(
        std::fs::read_to_string(dir.join("settings.json")).unwrap(),
        "[1,2]"
    );
}

#[test]
fn absolute_paths_are_skipped_on_load() {
    let d = tempfile::tempdir().unwrap();
    let dir = burrow_dir(d.path());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("state.json"),
        r#"{"recent": ["/etc/passwd", "ok.md", "../x.md"],
            "expanded": ["/tmp", "d"],
            "auto-titled": ["/a.md", "b.md"],
            "windows": [{"note": "/abs.md"}, {"note": "n.md"}]}"#,
    )
    .unwrap();
    let s = load_state(d.path());
    assert_eq!(s.recent, vec![p("ok.md")]);
    assert_eq!(s.expanded.into_iter().collect::<Vec<_>>(), vec![p("d")]);
    assert_eq!(
        s.auto_titled.into_iter().collect::<Vec<_>>(),
        vec![p("b.md")]
    );
    assert_eq!(s.windows.len(), 2);
    assert_eq!(s.windows[0].note, None);
    assert_eq!(s.windows[1].note, Some(p("n.md")));
}

#[test]
fn save_creates_burrow_dir() {
    let d = tempfile::tempdir().unwrap();
    save_state(d.path(), &VaultState::default()).unwrap();
    assert!(burrow_dir(d.path()).join("state.json").is_file());
}

#[test]
fn touch_recent_moves_dedupes_and_caps() {
    let mut s = VaultState::default();
    s.touch_recent(Path::new("a.md"));
    s.touch_recent(Path::new("b.md"));
    s.touch_recent(Path::new("a.md"));
    assert_eq!(s.recent, vec![p("a.md"), p("b.md")]);
    for i in 0..RECENT_CAP + 10 {
        s.touch_recent(Path::new(&format!("n{i}.md")));
    }
    assert_eq!(s.recent.len(), RECENT_CAP);
    assert_eq!(s.recent[0], p(&format!("n{}.md", RECENT_CAP + 9)));
}

#[test]
fn most_recent_except_skips_open() {
    let mut s = VaultState::default();
    s.touch_recent(Path::new("a.md"));
    s.touch_recent(Path::new("b.md"));
    s.touch_recent(Path::new("c.md"));
    let open = |q: &Path| q == Path::new("c.md") || q == Path::new("b.md");
    assert_eq!(s.most_recent_except(&open), Some(Path::new("a.md")));
    assert_eq!(s.most_recent_except(&|_| true), None);
}

fn sample() -> VaultState {
    let mut s = VaultState::default();
    for x in ["Projects/a.md", "Projects2/b.md", "Projects.md", "Projects"] {
        s.auto_titled.insert(p(x));
        s.recent.push(p(x));
    }
    s.expanded.insert(p("Projects"));
    s.expanded.insert(p("Projects/sub"));
    s.expanded.insert(p("Projects2"));
    s.windows.push(WindowState {
        note: Some(p("Projects/a.md")),
        ..serde_json::from_str("{}").unwrap()
    });
    s
}

#[test]
fn rename_path_is_component_wise() {
    let mut s = sample();
    s.rename_path(Path::new("Projects"), Path::new("Work"));
    assert_eq!(
        s.recent,
        vec![
            p("Work/a.md"),
            p("Projects2/b.md"),
            p("Projects.md"),
            p("Work")
        ]
    );
    assert!(s.auto_titled.contains(&p("Work/a.md")));
    assert!(s.auto_titled.contains(&p("Projects2/b.md")));
    assert!(!s.auto_titled.contains(&p("Projects/a.md")));
    assert!(s.expanded.contains(&p("Work")) && s.expanded.contains(&p("Work/sub")));
    assert!(s.expanded.contains(&p("Projects2")));
    assert_eq!(s.windows[0].note, Some(p("Work/a.md")));
}

#[test]
fn rename_single_note() {
    let mut s = sample();
    s.rename_path(Path::new("Projects.md"), Path::new("P.md"));
    assert!(s.recent.contains(&p("P.md")));
    assert!(s.recent.contains(&p("Projects/a.md")));
}

#[test]
fn remove_path_is_component_wise() {
    let mut s = sample();
    s.remove_path(Path::new("Projects"));
    assert_eq!(s.recent, vec![p("Projects2/b.md"), p("Projects.md")]);
    assert_eq!(s.auto_titled.len(), 2);
    assert_eq!(
        s.expanded.into_iter().collect::<Vec<_>>(),
        vec![p("Projects2")]
    );
    assert_eq!(s.windows.len(), 1);
    assert_eq!(s.windows[0].note, None);
}

#[test]
fn rename_path_dedupes_recent_keeping_first() {
    let mut s = VaultState {
        recent: vec![p("a.md"), p("b.md"), p("c.md")],
        ..Default::default()
    };
    s.rename_path(Path::new("c.md"), Path::new("a.md"));
    assert_eq!(s.recent, vec![p("a.md"), p("b.md")]);
}

#[test]
fn load_state_dedupes_and_caps_recent() {
    let d = tempfile::tempdir().unwrap();
    let mut s = VaultState {
        recent: vec![p("a.md"), p("b.md"), p("a.md")],
        ..Default::default()
    };
    for i in 0..RECENT_CAP + 5 {
        s.recent.push(p(&format!("n{i}.md")));
    }
    save_state(d.path(), &s).unwrap();
    let loaded = load_state(d.path());
    assert_eq!(&loaded.recent[..3], &[p("a.md"), p("b.md"), p("n0.md")]);
    assert_eq!(loaded.recent.len(), RECENT_CAP);
}
```

- [x] **Step 2: Run and see them fail**

Run: `cargo test -p burrow-core --test vault_state`
Expected: compile error E0583, file not found for module `state`.

- [x] **Step 3: Implement**

Create `crates/burrow-core/src/vault/state.rs`:

```rust
//! `.burrow/` settings and state files (VLT-02). Deleting `.burrow/` never
//! loses user content: everything here is preferences and UI memory.

use std::collections::BTreeSet;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::fs::write_atomic;

/// Maximum number of entries kept in `VaultState::recent`.
pub const RECENT_CAP: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum NewNotesIn {
    #[default]
    CurrentFolder,
    VaultRoot,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct VaultSettings {
    pub new_notes_in: NewNotesIn,
    pub attachment_folder: String,
    pub use_obsidian_property_types: bool,
}

impl Default for VaultSettings {
    fn default() -> Self {
        VaultSettings {
            new_notes_in: NewNotesIn::default(),
            attachment_folder: "attachments".into(),
            use_obsidian_property_types: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct WindowState {
    pub note: Option<PathBuf>,
    pub width: i32,
    pub height: i32,
    pub sidebar_shown: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        WindowState {
            note: None,
            width: 1000,
            height: 760,
            sidebar_shown: true,
        }
    }
}

/// All paths are vault-relative with `/` separators.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct VaultState {
    pub auto_titled: BTreeSet<PathBuf>,
    pub windows: Vec<WindowState>,
    pub expanded: BTreeSet<PathBuf>,
    pub recent: Vec<PathBuf>,
}

/// Re-prefix `p` if it is `from` or lies under it (component-wise).
fn reprefix(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
    let rest = p.strip_prefix(from).ok()?;
    Some(if rest.as_os_str().is_empty() {
        to.to_path_buf()
    } else {
        to.join(rest)
    })
}

/// A stored path must be relative and free of `..` and root components.
fn is_safe(p: &Path) -> bool {
    !p.as_os_str().is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))
}

impl VaultState {
    pub fn touch_recent(&mut self, note: &Path) {
        self.recent.retain(|p| p != note);
        self.recent.insert(0, note.to_path_buf());
        self.recent.truncate(RECENT_CAP);
    }

    /// The most recent note for which `open` is false (WIN-01 New Window).
    pub fn most_recent_except(&self, open: &dyn Fn(&Path) -> bool) -> Option<&Path> {
        self.recent.iter().map(PathBuf::as_path).find(|p| !open(p))
    }

    /// Re-prefix every stored path at or under `from` onto `to`.
    pub fn rename_path(&mut self, from: &Path, to: &Path) {
        let map = |p: &PathBuf| reprefix(p, from, to).unwrap_or_else(|| p.clone());
        self.auto_titled = self.auto_titled.iter().map(map).collect();
        self.expanded = self.expanded.iter().map(map).collect();
        self.recent = self.recent.iter().map(map).collect();
        self.dedupe_recent();
        for w in &mut self.windows {
            if let Some(n) = &w.note {
                w.note = Some(map(n));
            }
        }
    }

    /// Drop every stored path at or under `path`. A window showing a removed
    /// note stays, with no note.
    pub fn remove_path(&mut self, path: &Path) {
        let under = |p: &PathBuf| p.starts_with(path);
        self.auto_titled.retain(|p| !under(p));
        self.expanded.retain(|p| !under(p));
        self.recent.retain(|p| !under(p));
        for w in &mut self.windows {
            if w.note.as_ref().is_some_and(under) {
                w.note = None;
            }
        }
    }

    /// Remove duplicates from `recent`, keeping the first occurrence.
    fn dedupe_recent(&mut self) {
        let mut seen = BTreeSet::new();
        self.recent.retain(|p| seen.insert(p.clone()));
    }

    /// Drop absolute or escaping paths read from disk, and tidy `recent`.
    fn sanitize(&mut self) {
        self.auto_titled.retain(|p| is_safe(p));
        self.expanded.retain(|p| is_safe(p));
        self.recent.retain(|p| is_safe(p));
        self.dedupe_recent();
        self.recent.truncate(RECENT_CAP);
        for w in &mut self.windows {
            if w.note.as_ref().is_some_and(|p| !is_safe(p)) {
                w.note = None;
            }
        }
    }
}

pub fn burrow_dir(root: &Path) -> PathBuf {
    root.join(".burrow")
}

fn load_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            eprintln!("burrow: ignoring invalid {}: {e}", path.display());
            T::default()
        }),
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                eprintln!("burrow: cannot read {}: {e}", path.display());
            }
            T::default()
        }
    }
}

fn save_json<T: Serialize>(root: &Path, name: &str, value: &T) -> io::Result<()> {
    std::fs::create_dir_all(burrow_dir(root))?;
    let mut text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    text.push('\n');
    write_atomic(&burrow_dir(root).join(name), &text)
}

/// Missing or invalid files load the defaults; an invalid file is left
/// untouched until the next save.
pub fn load_settings(root: &Path) -> VaultSettings {
    load_json(&burrow_dir(root).join("settings.json"))
}

pub fn save_settings(root: &Path, s: &VaultSettings) -> io::Result<()> {
    save_json(root, "settings.json", s)
}

pub fn load_state(root: &Path) -> VaultState {
    let mut s: VaultState = load_json(&burrow_dir(root).join("state.json"));
    s.sanitize();
    s
}

pub fn save_state(root: &Path, s: &VaultState) -> io::Result<()> {
    save_json(root, "state.json", s)
}
```

- [x] **Step 4: Run and see them pass**

Run: `cargo test -p burrow-core --test vault_state && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`
Expected: 16 passed; clippy and fmt clean.

- [x] **Step 5: Commit**

`feat(core): .burrow settings and state files (VLT-02)`

---

### Task 3: Note documents: open checks, hashes, save and disk decisions (FILE-01 to FILE-04, VLT-01, VLT-08)

**Files:** Create `crates/burrow-core/src/doc.rs`, `crates/burrow-core/tests/doc.rs`. Modify `crates/burrow-core/src/fs.rs`, `crates/burrow-core/src/lib.rs` (`pub mod doc;`), `crates/burrow-core/tests/fs.rs`.

**Interfaces:** as in `crates/burrow-core/src/doc.rs` below, plus in `fs`: `ContentHash`, `content_hash`, `write_note`, `LineEnding::newline`. Differences from the draft: `Opened` derives `Clone, Debug`; there is no `keep_mine`: Keep Mine (E1) and re-creating a deleted file both use `NoteDoc::prepare_forced_save(&self, text) -> SaveStep` (call only after a real `Conflict` or `Deleted`); added `NoteDoc::mark_clean(&mut self)`; `pub const LARGE_NOTE_BYTES: u64` lives in `doc.rs`.

**Verification:** unit-tested (`cargo test -p burrow-core`, clippy with `-D warnings`, `cargo fmt --check`).

- [x] **Step 1: Write the failing tests**

Append to `crates/burrow-core/tests/fs.rs`:

```rust
#[test]
fn newline_strings() {
    assert_eq!(LineEnding::Lf.newline(), "\n");
    assert_eq!(LineEnding::CrLf.newline(), "\r\n");
}

#[test]
fn content_hash_distinguishes_bytes() {
    assert_eq!(content_hash(b"abc"), content_hash(b"abc"));
    assert_ne!(content_hash(b"abc"), content_hash(b"abd"));
}

#[test]
fn write_note_keeps_a_symlink_and_writes_the_target() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.md");
    let mid = dir.path().join("mid.md");
    let link = dir.path().join("link.md");
    std::fs::write(&real, "old").unwrap();
    std::os::unix::fs::symlink(&real, &mid).unwrap();
    std::os::unix::fs::symlink(&mid, &link).unwrap();

    write_note(&link, "new").unwrap();

    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(std::fs::symlink_metadata(&mid).unwrap().is_symlink());
    assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
}

#[test]
fn write_note_replaces_a_read_only_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ro.md");
    std::fs::write(&path, "old").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    write_note(&path, "new").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "new");
}

#[test]
fn write_note_creates_a_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fresh.md");
    write_note(&path, "hi").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hi");
}
```

Create `crates/burrow-core/tests/doc.rs`:

```rust
use burrow_core::doc::*;
use burrow_core::fs::*;
use std::path::PathBuf;

fn open_text(text: &str) -> (tempfile::TempDir, PathBuf, Opened) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("N.md");
    std::fs::write(&path, text).unwrap();
    let o = open_note(&path).unwrap();
    (dir, path, o)
}

fn doc_for(text: &str) -> (NoteDoc, Opened) {
    let (_d, path, o) = open_text(text);
    (NoteDoc::new(path, &o), o)
}

#[test]
fn opens_a_plain_note() {
    let (_d, _p, o) = open_text("hello\r\nthere\r\n");
    assert_eq!(o.text, "hello\r\nthere\r\n");
    assert_eq!(o.read_only, None);
    assert_eq!(o.ending, LineEnding::CrLf);
    assert_eq!(o.hash, content_hash(b"hello\r\nthere\r\n"));
}

#[test]
fn missing_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    assert!(open_note(&dir.path().join("nope.md")).is_err());
}

#[test]
fn invalid_utf8_opens_read_only_lossy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b.md");
    let bytes = [b'a', 0xff, b'b'];
    std::fs::write(&path, bytes).unwrap();
    let o = open_note(&path).unwrap();
    assert_eq!(o.read_only, Some(ReadOnly::NotUtf8));
    assert_eq!(o.text, "a\u{fffd}b");
    assert_eq!(o.hash, content_hash(&bytes));
}

#[test]
fn nul_byte_opens_read_only() {
    let (_d, _p, o) = open_text("a\0b");
    assert_eq!(o.read_only, Some(ReadOnly::NotUtf8));
    assert_eq!(o.text, "a\0b");
}

#[test]
fn large_valid_note_opens_read_only_with_text() {
    let big = "a".repeat(LARGE_NOTE_BYTES as usize + 1);
    let (_d, _p, o) = open_text(&big);
    assert_eq!(o.read_only, Some(ReadOnly::TooLarge));
    assert_eq!(o.text.len(), big.len());
}

#[test]
fn note_at_the_limit_is_editable() {
    let big = "a".repeat(LARGE_NOTE_BYTES as usize);
    let (_d, _p, o) = open_text(&big);
    assert_eq!(o.read_only, None);
}

#[test]
fn large_invalid_utf8_is_not_utf8() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b.md");
    let mut bytes = vec![b'a'; LARGE_NOTE_BYTES as usize + 1];
    bytes[0] = 0xff;
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(open_note(&path).unwrap().read_only, Some(ReadOnly::NotUtf8));
}

#[test]
fn unchanged_text_is_clean_even_if_disk_differs() {
    let (doc, o) = doc_for("one\ntwo\n");
    let other = Some(content_hash(b"other"));
    assert_eq!(doc.prepare_save(&o.text, Some(o.hash)), SaveStep::Clean);
    assert_eq!(doc.prepare_save(&o.text, other), SaveStep::Clean);
    assert_eq!(doc.prepare_save(&o.text, None), SaveStep::Clean);
}

#[test]
fn changed_text_with_matching_disk_writes() {
    let (mut doc, o) = doc_for("one\n");
    doc.edited();
    let step = doc.prepare_save("one\ntwo\n", Some(o.hash));
    assert_eq!(
        step,
        SaveStep::Write {
            text: "one\ntwo\n".into(),
            hash: content_hash(b"one\ntwo\n")
        }
    );
}

#[test]
fn changed_text_with_different_disk_conflicts() {
    let (doc, _o) = doc_for("one\n");
    let step = doc.prepare_save("two\n", Some(content_hash(b"elsewhere")));
    assert_eq!(step, SaveStep::Conflict);
}

#[test]
fn changed_text_with_missing_file_is_deleted() {
    let (doc, _o) = doc_for("one\n");
    assert_eq!(doc.prepare_save("two\n", None), SaveStep::Deleted);
}

#[test]
fn read_only_never_saves() {
    let (_d, _p, o) = open_text("a\0b");
    let mut doc = NoteDoc::new(_p.clone(), &o);
    doc.edited();
    assert!(!doc.is_dirty());
    assert_eq!(doc.prepare_save("x", Some(o.hash)), SaveStep::ReadOnly);
    assert_eq!(doc.prepare_forced_save("x"), SaveStep::ReadOnly);
    assert_eq!(doc.read_only(), Some(ReadOnly::NotUtf8));
}

#[test]
fn crlf_is_restored_on_save() {
    let (mut doc, o) = doc_for("one\r\ntwo\r\n");
    doc.edited();
    let step = doc.prepare_save("one\ntwo\nthree\n", Some(o.hash));
    let want = "one\r\ntwo\r\nthree\r\n";
    assert_eq!(
        step,
        SaveStep::Write {
            text: want.into(),
            hash: content_hash(want.as_bytes())
        }
    );
}

#[test]
fn crlf_note_with_lf_buffer_is_still_clean() {
    let (doc, o) = doc_for("one\r\ntwo\r\n");
    assert_eq!(
        doc.prepare_save("one\ntwo\n", Some(o.hash)),
        SaveStep::Clean
    );
}

#[test]
fn bom_is_kept() {
    let (mut doc, o) = doc_for("\u{feff}# T\r\nbody\r\n");
    assert!(o.text.starts_with('\u{feff}'));
    assert_eq!(doc.prepare_save(&o.text, Some(o.hash)), SaveStep::Clean);
    doc.edited();
    match doc.prepare_save("\u{feff}# T\nbody!\n", Some(o.hash)) {
        SaveStep::Write { text, .. } => assert_eq!(text, "\u{feff}# T\r\nbody!\r\n"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn write_round_trip_through_disk() {
    let (_d, path, o) = open_text("\u{feff}a\r\nb\r\n");
    let mut doc = NoteDoc::new(path.clone(), &o);
    doc.edited();
    let SaveStep::Write { text, hash } = doc.prepare_save("\u{feff}a\nb\nc\n", Some(o.hash)) else {
        panic!()
    };
    write_note(&path, &text).unwrap();
    doc.wrote(hash);
    assert!(!doc.is_dirty());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        "\u{feff}a\r\nb\r\nc\r\n".as_bytes()
    );
    let again = open_note(&path).unwrap();
    assert_eq!(again.hash, hash);
}

#[test]
fn forced_save_skips_checks() {
    let (doc, _o) = doc_for("one\n");
    let elsewhere = Some(content_hash(b"elsewhere"));
    let want = SaveStep::Write {
        text: "two\n".into(),
        hash: content_hash(b"two\n"),
    };
    assert_eq!(doc.prepare_save("two\n", elsewhere), SaveStep::Conflict);
    assert_eq!(doc.prepare_forced_save("two\n"), want);
    assert_eq!(doc.prepare_save("two\n", None), SaveStep::Deleted);
    assert_eq!(doc.prepare_forced_save("two\n"), want);
}

#[test]
fn write_failure_keeps_dirty_and_flags() {
    let (mut doc, o) = doc_for("one\n");
    doc.edited();
    doc.write_failed();
    assert!(doc.is_dirty() && doc.save_failed());
    let SaveStep::Write { hash, .. } = doc.prepare_save("two\n", Some(o.hash)) else {
        panic!()
    };
    doc.wrote(hash);
    assert!(!doc.is_dirty() && !doc.save_failed());
}

#[test]
fn write_failure_without_edits_still_counts_as_dirty() {
    let (mut doc, _o) = doc_for("one\n");
    doc.write_failed();
    assert!(doc.is_dirty());
}

#[test]
fn mark_clean_clears_dirty_and_failed() {
    let (mut doc, _o) = doc_for("one\n");
    doc.edited();
    doc.write_failed();
    doc.mark_clean();
    assert!(!doc.is_dirty());
    assert!(!doc.save_failed());
}

#[test]
fn on_disk_decisions() {
    let (mut doc, o) = doc_for("one\n");
    let other = Some(content_hash(b"other"));
    assert_eq!(doc.on_disk(Some(o.hash)), DiskStep::Ignore);
    assert_eq!(doc.on_disk(other), DiskStep::Reload);
    assert_eq!(doc.on_disk(None), DiskStep::Deleted);
    doc.edited();
    assert_eq!(doc.on_disk(Some(o.hash)), DiskStep::Ignore);
    assert_eq!(doc.on_disk(other), DiskStep::Conflict);
    assert_eq!(doc.on_disk(None), DiskStep::Deleted);
}

#[test]
fn own_write_is_ignored_afterwards() {
    let (mut doc, o) = doc_for("one\n");
    doc.edited();
    let SaveStep::Write { hash, .. } = doc.prepare_save("two\n", Some(o.hash)) else {
        panic!()
    };
    doc.wrote(hash);
    assert_eq!(doc.on_disk(Some(hash)), DiskStep::Ignore);
}

#[test]
fn reloaded_adopts_new_state() {
    let (mut doc, _o) = doc_for("one\n");
    doc.edited();
    doc.write_failed();
    let (_d2, _p2, fresh) = open_text("new\r\ntext\r\n");
    doc.reloaded(&fresh);
    assert!(!doc.is_dirty() && !doc.save_failed());
    assert_eq!(doc.ending(), LineEnding::CrLf);
    assert_eq!(doc.on_disk(Some(fresh.hash)), DiskStep::Ignore);
}

#[test]
fn set_path_follows_a_rename() {
    let (mut doc, _o) = doc_for("x");
    doc.set_path(PathBuf::from("/v/Other.md"));
    assert_eq!(doc.path(), std::path::Path::new("/v/Other.md"));
}

#[test]
fn unedited_mixed_line_endings_are_clean() {
    // FILE-03: an unedited file is never "changed", even if normalising
    // its line endings would change its bytes.
    let (doc, o) = doc_for("a\r\nb\nc\n");
    assert_eq!(doc.prepare_save(&o.text, Some(o.hash)), SaveStep::Clean);
}

#[test]
fn edited_mixed_line_endings_are_normalised() {
    let (mut doc, o) = doc_for("a\r\nb\nc\n");
    doc.edited();
    let want = "a\r\nb\r\nc\r\nd\r\n";
    assert_eq!(
        doc.prepare_save("a\r\nb\nc\nd\n", Some(o.hash)),
        SaveStep::Write {
            text: want.into(),
            hash: content_hash(want.as_bytes())
        }
    );
}
```

- [x] **Step 2: Run and see them fail**

Run: `cargo test -p burrow-core --test fs --test doc`. Expected: compile errors (unresolved `burrow_core::doc`, `content_hash`, `write_note`, `newline`).

- [x] **Step 3: Implement**

In `crates/burrow-core/src/lib.rs` add `pub mod doc;` (before `pub mod fixture;`). In `crates/burrow-core/src/fs.rs` add the imports `use std::collections::hash_map::DefaultHasher;` and `use std::hash::{Hash, Hasher};`. Change the symlink caveat in `write_atomic`'s doc to:

```rust
/// - If `path` is a symlink, the link itself is replaced by a regular file.
///   Notes are written with `write_note`, which resolves symlinks first
///   (FILE-02) and calls this on the target.
```

Add this before `normalize_line_endings`' doc comment:

```rust
impl LineEnding {
    /// The line break itself.
    pub fn newline(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        }
    }
}
```

and append to the end of `fs.rs`:

```rust
/// A hash of a file's bytes, used to tell whether it changed (FILE-03,
/// FILE-04). `DefaultHasher` is not stable across Rust releases, so these
/// values are only ever compared within one process; never store them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ContentHash(pub u64);

pub fn content_hash(bytes: &[u8]) -> ContentHash {
    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    ContentHash(h.finish())
}

/// Write a note. If `path` is a symlink (or a chain of them), the write goes
/// to the final target so the link survives (FILE-02). A path that does not
/// exist yet is written as it is.
pub fn write_note(path: &Path, contents: &str) -> io::Result<()> {
    let target = match fs::canonicalize(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => path.to_path_buf(),
        Err(e) => return Err(e),
    };
    write_atomic(&target, contents)
}
```

Create `crates/burrow-core/src/doc.rs`:

```rust
//! A note open in a window: open checks, change detection by content hash,
//! and the decisions about saving and disk changes (spec FILE-01 to FILE-04,
//! VLT-01, VLT-08). Pure logic; the caller does the I/O.

use std::io;
use std::path::{Path, PathBuf};

use crate::fs::{
    ContentHash, LineEnding, content_hash, detect_line_ending, normalize_line_endings,
};

/// Notes larger than this open read-only.
pub const LARGE_NOTE_BYTES: u64 = 10 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadOnly {
    NotUtf8,
    TooLarge,
}

#[derive(Clone, Debug)]
pub struct Opened {
    pub text: String,
    pub read_only: Option<ReadOnly>,
    /// Hash of the file's bytes as read.
    pub hash: ContentHash,
    pub ending: LineEnding,
}

/// Read a note and decide whether it may be edited. Invalid UTF-8 or a NUL
/// byte gives `NotUtf8` (text is lossy); a valid file over
/// `LARGE_NOTE_BYTES` gives `TooLarge` (FILE-01).
pub fn open_note(path: &Path) -> io::Result<Opened> {
    let bytes = std::fs::read(path)?;
    let hash = content_hash(&bytes);
    let (text, read_only) = match String::from_utf8(bytes) {
        Ok(text) if text.contains('\0') => (text, Some(ReadOnly::NotUtf8)),
        Ok(text) if text.len() as u64 > LARGE_NOTE_BYTES => (text, Some(ReadOnly::TooLarge)),
        Ok(text) => (text, None),
        Err(e) => (
            String::from_utf8_lossy(e.as_bytes()).into_owned(),
            Some(ReadOnly::NotUtf8),
        ),
    };
    let ending = detect_line_ending(&text);
    Ok(Opened {
        text,
        read_only,
        hash,
        ending,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum SaveStep {
    /// Nothing to write: the text equals what was last saved (FILE-03).
    Clean,
    ReadOnly,
    /// Write `text`, then call `NoteDoc::wrote(hash)`.
    Write {
        text: String,
        hash: ContentHash,
    },
    /// The file changed on disk since it was loaded or saved.
    Conflict,
    /// The file is gone from disk.
    Deleted,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DiskStep {
    Ignore,
    Reload,
    Conflict,
    Deleted,
}

pub struct NoteDoc {
    path: PathBuf,
    ending: LineEnding,
    saved: ContentHash,
    dirty: bool,
    failed: bool,
    read_only: Option<ReadOnly>,
}

impl NoteDoc {
    pub fn new(path: PathBuf, opened: &Opened) -> Self {
        Self {
            path,
            ending: opened.ending,
            saved: opened.hash,
            dirty: false,
            failed: false,
            read_only: opened.read_only,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn set_path(&mut self, p: PathBuf) {
        self.path = p;
    }

    pub fn ending(&self) -> LineEnding {
        self.ending
    }

    pub fn read_only(&self) -> Option<ReadOnly> {
        self.read_only
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn save_failed(&self) -> bool {
        self.failed
    }

    /// The buffer changed.
    pub fn edited(&mut self) {
        if self.read_only.is_none() {
            self.dirty = true;
        }
    }

    /// Decide what saving `buffer_text` should do. `disk` is the hash of the
    /// file as it is now, or `None` if it no longer exists. Text equal to the
    /// last saved content is always `Clean`, even when the disk differs: an
    /// unchanged note is never written (FILE-03).
    pub fn prepare_save(&self, buffer_text: &str, disk: Option<ContentHash>) -> SaveStep {
        if self.read_only.is_some() {
            return SaveStep::ReadOnly;
        }
        // An unedited buffer is never "changed", even if normalising its
        // line endings (mixed CRLF/LF) would alter the bytes (FILE-03).
        if content_hash(buffer_text.as_bytes()) == self.saved {
            return SaveStep::Clean;
        }
        let text = normalize_line_endings(buffer_text, self.ending).into_owned();
        let hash = content_hash(text.as_bytes());
        if hash == self.saved {
            return SaveStep::Clean;
        }
        match disk {
            None => SaveStep::Deleted,
            Some(d) if d != self.saved => SaveStep::Conflict,
            Some(_) => SaveStep::Write { text, hash },
        }
    }

    /// The write for "Keep Mine" (E1) and for re-creating a deleted file:
    /// skips the conflict, deleted and clean checks. Always `Write`, except
    /// `ReadOnly` for a read-only note. Call it only after `prepare_save`
    /// returned a real `Conflict` or `Deleted`.
    pub fn prepare_forced_save(&self, buffer_text: &str) -> SaveStep {
        if self.read_only.is_some() {
            return SaveStep::ReadOnly;
        }
        let text = normalize_line_endings(buffer_text, self.ending).into_owned();
        let hash = content_hash(text.as_bytes());
        SaveStep::Write { text, hash }
    }

    /// The write succeeded.
    pub fn wrote(&mut self, hash: ContentHash) {
        self.saved = hash;
        self.dirty = false;
        self.failed = false;
    }

    /// The write failed; the note stays dirty (FILE-04).
    pub fn write_failed(&mut self) {
        self.dirty = true;
        self.failed = true;
    }

    /// Call this when `prepare_save` returns `Clean` on a dirty document (an
    /// edit was undone): nothing is unsaved, and any earlier failure is moot.
    pub fn mark_clean(&mut self) {
        self.dirty = false;
        self.failed = false;
    }

    /// What to do about the file's current state on disk (`None` = gone).
    pub fn on_disk(&self, disk: Option<ContentHash>) -> DiskStep {
        match disk {
            None => DiskStep::Deleted,
            Some(d) if d == self.saved => DiskStep::Ignore,
            Some(_) if self.dirty => DiskStep::Conflict,
            Some(_) => DiskStep::Reload,
        }
    }

    /// The file was re-read: adopt its hash, ending and read-only state.
    pub fn reloaded(&mut self, opened: &Opened) {
        self.saved = opened.hash;
        self.ending = opened.ending;
        self.read_only = opened.read_only;
        self.dirty = false;
        self.failed = false;
    }
}
```

- [x] **Step 4: Run and see them pass**

Run: `cargo test -p burrow-core && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`. Expected: all pass.

(TDD note: `unedited_mixed_line_endings_are_clean` was seen failing against a `prepare_save` that compared only the normalised hash; the `Clean` check on the raw buffer hash fixes it.)

- [x] **Step 5: Commit**

`feat(core): note documents, content hashes, save and disk decisions (FILE-01..04, VLT-01, VLT-08)`

---

### Task 4: The vault watcher (VLT-08)

**Files:** Create `crates/burrow-core/src/vault/watch.rs`, `crates/burrow-core/tests/watch.rs`. Modify `crates/burrow-core/Cargo.toml` (notify, notify-debouncer-full) and `crates/burrow-core/src/lib.rs` (`pub mod vault;`). Create `crates/burrow-core/src/vault/mod.rs` containing only `pub mod watch;` if Task 1 hasn't (Task 1 owns it; the controller merges).

**Interfaces:**
```rust
// burrow_core::vault::watch
pub enum Change { Present { path: PathBuf, is_dir: bool }, Removed(PathBuf), Renamed { from: PathBuf, to: PathBuf }, Rescan }
pub const DEBOUNCE: Duration = Duration::from_millis(200);
pub struct VaultWatcher { /* debouncer */ }
impl VaultWatcher { pub fn start(root: &Path, on_changes: impl FnMut(Vec<Change>) + Send + 'static) -> notify::Result<Self>; }
pub fn classify(root: &Path, events: &[notify_debouncer_full::DebouncedEvent]) -> Vec<Change>;
pub fn remap(path: &Path, renames: &[(PathBuf, PathBuf)]) -> PathBuf;
```
`remap` applies the renames simultaneously against pre-batch paths, one substitution, longest `from` wins. Nested renames in one batch (`f -> g` plus `f/a.md -> f/b.md`) give an unspecified but deterministic, order-independent path, because the debouncer loses their order: callers must check the remapped path exists and rescan when it does not (Task 11's `apply` does). So a->b, b->a is a swap, and a->b, b->c sends a to b and b to c (not a to c).

**Verification:** unit-tested (`cargo test -p burrow-core --lib vault::watch`: 5 remap tests; `cargo test -p burrow-core --test watch`: 3 real-inotify tests, about 15 s, plus 1 ignored printer; clippy and fmt clean).

- [x] **Step 1: Dependencies and module wiring**

In `crates/burrow-core/Cargo.toml` `[dependencies]`, before `regex`:
```toml
notify = "8.2.2"
notify-debouncer-full = "0.7.0"
```
In `crates/burrow-core/src/lib.rs` add `pub mod vault;` after `pub mod title;`. Create `crates/burrow-core/src/vault/mod.rs` with `pub mod watch;` (only if it doesn't exist; otherwise add that line).

- [x] **Step 2: Write the failing tests**

Create `crates/burrow-core/tests/watch.rs`:
```rust
//! The event shapes `burrow_core::vault::watch` hands the app (VLT-08),
//! with delivery latency. Real inotify on a temp folder.
use burrow_core::vault::watch::{Change, VaultWatcher};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Probe {
    _w: VaultWatcher,
    rx: mpsc::Receiver<(Instant, Vec<Change>)>,
    root: PathBuf,
    _dir: tempfile::TempDir,
}

fn probe(setup: impl Fn(&Path)) -> Probe {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    setup(&root);
    let (tx, rx) = mpsc::channel();
    let w = VaultWatcher::start(&root, move |c| tx.send((Instant::now(), c)).unwrap()).unwrap();
    Probe {
        _w: w,
        rx,
        root,
        _dir: dir,
    }
}

impl Probe {
    /// Everything delivered within `window` after `act`, and the latency of
    /// the first batch.
    fn run(&self, act: impl Fn(&Path)) -> (Vec<Change>, Duration) {
        let t0 = Instant::now();
        act(&self.root);
        let mut all = Vec::new();
        let mut first = None;
        while let Ok((at, c)) = self.rx.recv_timeout(Duration::from_millis(700)) {
            first.get_or_insert(at - t0);
            all.extend(c);
        }
        (all, first.unwrap_or_default())
    }
}

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}
fn present(s: &str, is_dir: bool) -> Change {
    Change::Present { path: p(s), is_dir }
}

#[test]
fn shapes_and_latency() {
    let w = |r: &Path| fs::write(r.join("a.md"), "x").unwrap();
    let mut worst = Duration::ZERO;
    let mut check = |name: &str, setup: &dyn Fn(&Path), act: &dyn Fn(&Path), want: Vec<Change>| {
        let pr = probe(setup);
        let (got, lat) = pr.run(act);
        println!("{name:<40} {:>4} ms  {got:?}", lat.as_millis());
        worst = worst.max(lat);
        assert_eq!(got, want, "{name}");
    };
    check("create", &|_| {}, &w, vec![present("a.md", false)]);
    check(
        "append in place",
        &w,
        &|r| {
            use std::io::Write;
            fs::OpenOptions::new()
                .append(true)
                .open(r.join("a.md"))
                .unwrap()
                .write_all(b"y")
                .unwrap()
        },
        vec![present("a.md", false)],
    );
    check(
        "remove",
        &w,
        &|r| fs::remove_file(r.join("a.md")).unwrap(),
        vec![Change::Removed(p("a.md"))],
    );
    check(
        "rename",
        &w,
        &|r| fs::rename(r.join("a.md"), r.join("b.md")).unwrap(),
        vec![Change::Renamed {
            from: p("a.md"),
            to: p("b.md"),
        }],
    );
    check(
        "move across folders",
        &|r| {
            fs::create_dir(r.join("f1")).unwrap();
            fs::create_dir(r.join("f2")).unwrap();
            fs::write(r.join("f1/a.md"), "x").unwrap();
        },
        &|r| fs::rename(r.join("f1/a.md"), r.join("f2/a.md")).unwrap(),
        vec![Change::Renamed {
            from: p("f1/a.md"),
            to: p("f2/a.md"),
        }],
    );
    check(
        "rename folder",
        &|r| {
            fs::create_dir(r.join("f1")).unwrap();
            fs::write(r.join("f1/a.md"), "x").unwrap();
        },
        &|r| fs::rename(r.join("f1"), r.join("g1")).unwrap(),
        vec![Change::Renamed {
            from: p("f1"),
            to: p("g1"),
        }],
    );
    check(
        "Burrow's write_atomic over a note",
        &w,
        &|r| burrow_core::fs::write_atomic(&r.join("a.md"), "new").unwrap(),
        vec![present("a.md", false)],
    );
    check(
        "read, then write_atomic (an autosave's pre-write check)",
        &w,
        &|r| {
            let _ = fs::read(r.join("a.md")).unwrap();
            burrow_core::fs::write_atomic(&r.join("a.md"), "new").unwrap()
        },
        vec![present("a.md", false)],
    );
    check(
        "vim-style save (a.md -> a.md~, write, rm)",
        &w,
        &|r| {
            fs::rename(r.join("a.md"), r.join("a.md~")).unwrap();
            fs::write(r.join("a.md"), "vim").unwrap();
            fs::remove_file(r.join("a.md~")).unwrap();
        },
        vec![present("a.md", false), Change::Removed(p("a.md~"))],
    );
    check(
        "dot-files ignored (.burrow/, swap)",
        &|r| fs::create_dir(r.join(".burrow")).unwrap(),
        &|r| {
            fs::write(r.join(".burrow/state.json"), "{}").unwrap();
            fs::write(r.join(".a.md.swp"), "s").unwrap();
        },
        vec![],
    );
    check(
        "folder created after the watch, file in it 300 ms later",
        &|_| {},
        &|r| {
            fs::create_dir(r.join("new")).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            fs::write(r.join("new/n.md"), "x").unwrap();
        },
        vec![present("new", true), present("new/n.md", false)],
    );
    check(
        "move a folder in from outside",
        &|_| {},
        &|r| {
            let out = r
                .parent()
                .unwrap()
                .join(format!("burrow-out-{}", std::process::id()));
            fs::create_dir_all(out.join("sub")).unwrap();
            fs::write(out.join("sub/x.md"), "x").unwrap();
            fs::rename(&out, r.join("moved")).unwrap();
        },
        vec![present("moved", true)],
    );
    check(
        "rename to a dot-name (hide)",
        &w,
        &|r| fs::rename(r.join("a.md"), r.join(".a.md")).unwrap(),
        vec![Change::Removed(p("a.md"))],
    );
    check(
        "after a folder rename, new files carry the new path",
        &|r| {
            fs::create_dir_all(r.join("f1/deep")).unwrap();
        },
        &|r| {
            fs::rename(r.join("f1"), r.join("g1")).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            fs::write(r.join("g1/deep/b.md"), "x").unwrap();
        },
        vec![
            Change::Renamed {
                from: p("f1"),
                to: p("g1"),
            },
            present("g1/deep/b.md", false),
        ],
    );
    check(
        "a folder moved in is watched too",
        &|_| {},
        &|r| {
            let out = r
                .parent()
                .unwrap()
                .join(format!("burrow-in-{}", std::process::id()));
            fs::create_dir_all(out.join("sub")).unwrap();
            fs::rename(&out, r.join("moved")).unwrap();
            std::thread::sleep(Duration::from_millis(300));
            fs::write(r.join("moved/sub/y.md"), "x").unwrap();
        },
        vec![present("moved", true), present("moved/sub/y.md", false)],
    );
    println!("worst first-batch latency: {} ms", worst.as_millis());
    assert!(worst < Duration::from_millis(1000));
}

/// `mkdir -p a/b/c && touch a/b/c/deep.md` reports the top folder; whether the
/// file is also reported races the watcher adding its watches, so only the
/// shape is checked: `a` as a folder, and nothing outside `a/`.
#[test]
fn mkdir_p_with_immediate_file() {
    let pr = probe(|_| {});
    let (got, _) = pr.run(|r| {
        fs::create_dir_all(r.join("a/b/c")).unwrap();
        fs::write(r.join("a/b/c/deep.md"), "x").unwrap();
    });
    assert!(got.contains(&present("a", true)), "{got:?}");
    for c in &got {
        match c {
            Change::Present { path, .. } => assert!(path.starts_with("a"), "{got:?}"),
            other => panic!("unexpected {other:?} in {got:?}"),
        }
    }
}

/// Starting the watch on a big vault: one inotify watch per folder, added by
/// walking the tree on the calling thread.
#[test]
fn start_cost_large_vault() {
    let dir = tempfile::tempdir().unwrap();
    for f in 0..250 {
        let d = dir.path().join(format!("folder {f}/sub"));
        fs::create_dir_all(&d).unwrap();
        for n in 0..20 {
            fs::write(d.join(format!("note {n}.md")), "x").unwrap();
        }
    }
    let t = Instant::now();
    let _w = VaultWatcher::start(dir.path(), |_| {}).unwrap();
    println!(
        "watch start, 500 folders / 5000 notes: {} ms",
        t.elapsed().as_millis()
    );
    assert!(t.elapsed() < Duration::from_secs(5));
}

/// Prints the debouncer's raw events for a handful of operations, to see what
/// `classify` is given. Run with:
/// `cargo test -p burrow-core --test watch raw_events -- --ignored --nocapture`
#[test]
#[ignore = "diagnostic printer, not a check"]
fn raw_events() {
    use notify::RecursiveMode;
    use notify_debouncer_full::{NoCache, new_debouncer_opt};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::write(root.join("a.md"), "x").unwrap();
    let (tx, rx) = mpsc::channel();
    let mut d = new_debouncer_opt::<_, notify::RecommendedWatcher, _>(
        burrow_core::vault::watch::DEBOUNCE,
        None,
        move |res: notify_debouncer_full::DebounceEventResult| {
            let _ = tx.send(res);
        },
        NoCache,
        notify::Config::default().with_follow_symlinks(false),
    )
    .unwrap();
    d.watch(&root, RecursiveMode::Recursive).unwrap();
    fs::rename(root.join("a.md"), root.join("b.md")).unwrap();
    fs::write(root.join("c.md"), "y").unwrap();
    fs::remove_file(root.join("c.md")).unwrap();
    while let Ok(res) = rx.recv_timeout(Duration::from_millis(700)) {
        match res {
            Ok(events) => {
                for e in events {
                    println!("raw: {:?} {:?} {:?}", e.kind, e.paths, e.attrs.info());
                }
            }
            Err(errs) => println!("raw errors: {errs:?}"),
        }
    }
}
```
Create `crates/burrow-core/src/vault/watch.rs` containing only the unit tests below (and the `use std::path::{Path, PathBuf};` they need via `super::*`), to start red:
```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn r(a: &str, b: &str) -> (PathBuf, PathBuf) {
        (PathBuf::from(a), PathBuf::from(b))
    }

    #[test]
    fn untouched_path_stays() {
        assert_eq!(
            remap(Path::new("x.md"), &[r("a.md", "b.md")]),
            Path::new("x.md")
        );
        assert_eq!(remap(Path::new("x.md"), &[]), Path::new("x.md"));
    }

    #[test]
    fn swap_is_simultaneous() {
        let swap = [r("a.md", "b.md"), r("b.md", "a.md")];
        assert_eq!(remap(Path::new("a.md"), &swap), Path::new("b.md"));
        assert_eq!(remap(Path::new("b.md"), &swap), Path::new("a.md"));
    }

    #[test]
    fn folder_prefix() {
        let m = [r("f1", "g1")];
        assert_eq!(remap(Path::new("f1"), &m), Path::new("g1"));
        assert_eq!(
            remap(Path::new("f1/deep/a.md"), &m),
            Path::new("g1/deep/a.md")
        );
        // A sibling that merely shares the string prefix is not beneath it.
        assert_eq!(remap(Path::new("f10/a.md"), &m), Path::new("f10/a.md"));
    }

    #[test]
    fn chain_in_one_batch() {
        let chain = [r("a.md", "b.md"), r("b.md", "c.md")];
        assert_eq!(remap(Path::new("a.md"), &chain), Path::new("b.md"));
        assert_eq!(remap(Path::new("b.md"), &chain), Path::new("c.md"));
        assert_eq!(remap(Path::new("c.md"), &chain), Path::new("c.md"));
    }

    #[test]
    fn longest_from_wins() {
        let m = [r("f", "g"), r("f/a.md", "f/b.md")];
        assert_eq!(remap(Path::new("f/a.md"), &m), Path::new("f/b.md"));
        assert_eq!(remap(Path::new("f/c.md"), &m), Path::new("g/c.md"));
        let reversed = [r("f/a.md", "f/b.md"), r("f", "g")];
        assert_eq!(remap(Path::new("f/a.md"), &reversed), Path::new("f/b.md"));
        assert_eq!(remap(Path::new("f/c.md"), &reversed), Path::new("g/c.md"));
    }
}
```

- [x] **Step 3: Run and see them fail**

Run: `cargo test -p burrow-core --lib vault::watch`
Expected: compile errors, `remap` (and the spike's types) not found.

- [x] **Step 4: Implement**

Put this above the `#[cfg(test)]` module in `crates/burrow-core/src/vault/watch.rs` (the file is the spike's `watch.rs`, with the raw-event env printer removed from `start`, which now reads `Ok(events) => classify(&root_owned, &events),`):
```rust
//! Recursive vault watching (VLT-08). GTK-free: the callback runs
//! on the debouncer's thread; the app forwards the batches to the main loop.

use notify::RecursiveMode;
use notify::event::{EventKind, ModifyKind, RenameMode};
use notify_debouncer_full::{
    DebounceEventResult, DebouncedEvent, Debouncer, NoCache, new_debouncer_opt,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long the debouncer waits for a path to go quiet. Delivery happens
/// this long after the last event plus up to a quarter of it (the tick).
pub const DEBOUNCE: Duration = Duration::from_millis(200);

/// What happened to the vault, in vault-relative paths, dot-paths dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The path exists now and its content may differ from what Burrow last
    /// saw: a new file, an atomic replace (temp + rename, Burrow's own saves
    /// included) or an in-place write. The consumer looks it up: unknown means
    /// added, known means compare the content hash. A folder must be
    /// rescanned: files created in it before its watch was added are never
    /// reported (`mkdir -p a/b && touch a/b/x.md` reports only `a`).
    Present { path: PathBuf, is_dir: bool },
    /// Gone (deleted, or moved out of the vault). For a folder, everything
    /// beneath it went too; no events are sent for the children.
    Removed(PathBuf),
    /// One rename with both ends inside the vault. For a folder the children
    /// moved with it; no events are sent for them.
    Renamed { from: PathBuf, to: PathBuf },
    /// The kernel dropped events (inotify queue overflow): rescan everything.
    Rescan,
}

pub struct VaultWatcher {
    _debouncer: Debouncer<notify::RecommendedWatcher, NoCache>,
}

impl VaultWatcher {
    /// Watch `root` recursively. `on_changes` runs on the debouncer's thread
    /// with each non-empty batch.
    pub fn start(
        root: &Path,
        mut on_changes: impl FnMut(Vec<Change>) + Send + 'static,
    ) -> notify::Result<Self> {
        let root_owned = root.to_path_buf();
        // VLT-01: symlinked folders are not followed (loop risk).
        let config = notify::Config::default().with_follow_symlinks(false);
        let mut debouncer = new_debouncer_opt::<_, notify::RecommendedWatcher, _>(
            DEBOUNCE,
            None,
            move |result: DebounceEventResult| {
                let changes = match result {
                    Ok(events) => classify(&root_owned, &events),
                    // Errors (a watch couldn't be added, the queue overflowed
                    // without a flag) all mean "the picture may be stale".
                    Err(_) => vec![Change::Rescan],
                };
                if !changes.is_empty() {
                    on_changes(changes);
                }
            },
            NoCache,
            config,
        )?;
        debouncer.watch(root, RecursiveMode::Recursive)?;
        Ok(Self {
            _debouncer: debouncer,
        })
    }
}

/// Vault-relative path, or None for the root itself, paths outside it, and
/// anything under a dot-file or dot-folder (VLT-01).
fn relative(root: &Path, p: &Path) -> Option<PathBuf> {
    let rel = p.strip_prefix(root).ok()?;
    if rel.as_os_str().is_empty()
        || rel
            .components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
    {
        return None;
    }
    Some(rel.to_path_buf())
}

pub fn classify(root: &Path, events: &[DebouncedEvent]) -> Vec<Change> {
    let mut out = Vec::new();
    for e in events {
        if e.need_rescan() {
            out.push(Change::Rescan);
            continue;
        }
        let first = e.paths.first().map(PathBuf::as_path);
        let present = |p: &Path, out: &mut Vec<Change>| {
            if let Some(rel) = relative(root, p) {
                out.push(Change::Present {
                    is_dir: p.is_dir(),
                    path: rel,
                });
            }
        };
        match e.kind {
            EventKind::Create(_) | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Any) => {
                if let Some(p) = first {
                    present(p, &mut out)
                }
            }
            // A rename over a path that had events pending (a read just
            // before an atomic save is enough) is reported as a Remove(Any)
            // tagged "override", then the Create: the file never went away.
            EventKind::Remove(_) if e.attrs.info() == Some("override") => {}
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
                if let Some(rel) = first.and_then(|p| relative(root, p)) {
                    out.push(Change::Removed(rel));
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::To)) => {
                if let Some(p) = first {
                    present(p, &mut out)
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if e.paths.len() == 2 => {
                match (relative(root, &e.paths[0]), relative(root, &e.paths[1])) {
                    (Some(from), Some(to)) => out.push(Change::Renamed { from, to }),
                    // Renamed to a dot-name (hidden): gone, as far as Burrow knows.
                    (Some(from), None) => out.push(Change::Removed(from)),
                    (None, Some(_)) => present(&e.paths[1], &mut out),
                    (None, None) => {}
                }
            }
            // A rename without a cookie pair: judge by whether it's there.
            EventKind::Modify(ModifyKind::Name(_)) => {
                if let Some(p) = first {
                    if p.exists() {
                        present(p, &mut out)
                    } else if let Some(rel) = relative(root, p) {
                        out.push(Change::Removed(rel))
                    }
                }
            }
            // Opens, closes, chmod, atime: never content changes.
            EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(_)) => {}
            EventKind::Any | EventKind::Other | EventKind::Modify(ModifyKind::Other) => {
                out.push(Change::Rescan)
            }
        }
    }
    // A batch can repeat a path (create, then modify): drop adjacent repeats.
    // Non-adjacent repeats are harmless, the consumer handles each idempotently.
    out.dedup();
    // Removed then present again in one batch: it was replaced, not removed.
    let present: Vec<PathBuf> = out
        .iter()
        .filter_map(|c| match c {
            Change::Present { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect();
    out.retain(|c| !matches!(c, Change::Removed(p) if present.contains(p)));
    out
}

/// Where `path` is after a batch's renames, applied simultaneously: each
/// rename moves what was at its `from` (the path itself or anything beneath
/// it) to `to`, judged against the paths as they were before the batch. So
/// the swap `a -> b, b -> a` sends a to b and b to a, and the pair
/// `a -> b, b -> c` sends a to b and b to c. When several renames cover the
/// path (a folder and a note inside it) the longest `from` wins.
///
/// Nested renames in one batch (`f -> g` with `f/a.md -> f/b.md`) lose their
/// order in the debouncer, so no single substitution is right: the result is
/// unspecified, though deterministic and independent of listing order.
/// Callers must check that the remapped path exists and rescan when it
/// doesn't.
pub fn remap(path: &Path, renames: &[(PathBuf, PathBuf)]) -> PathBuf {
    renames
        .iter()
        .filter_map(|(from, to)| {
            let rest = path.strip_prefix(from).ok()?;
            Some((from.components().count(), to, rest))
        })
        .max_by_key(|(depth, _, _)| *depth)
        .map(|(_, to, rest)| {
            if rest.as_os_str().is_empty() {
                to.clone()
            } else {
                to.join(rest)
            }
        })
        .unwrap_or_else(|| path.to_path_buf())
}
```

- [x] **Step 5: Run and see them pass**

Run: `cargo test -p burrow-core --lib vault::watch && cargo test -p burrow-core --test watch`
Expected: 5 passed; then 3 passed, 1 ignored (about 15 s).

- [x] **Step 6: Commit**

`feat(core): vault watcher and remap (VLT-08)`, then `fix(core): remap nested renames, mkdir -p test race (VLT-08)` for the final form of the code above.

---

### Task 5: Auto-title naming and rename checks (NOTE-03, NOTE-04)

**Files:** Modify `crates/burrow-core/src/title.rs`, `crates/burrow-core/tests/title.rs`.

**Interfaces (produces):**
```rust
pub fn file_name(title: &str) -> String;
pub fn auto_title(text: &str, siblings: &[String]) -> String;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameError { Invalid(TitleError), Taken }
pub fn check_rename(new_title: &str, siblings: &[String]) -> Result<(), RenameError>;
pub fn is_forbidden_char(c: char) -> bool;
pub fn is_empty_note(text: &str) -> bool;
```
Also fixes two milestone 1 carried items: a lone `===` line no longer titles a note, and truncation cuts at a grapheme boundary.

**Note:** `siblings` is the *other* notes in the folder and never includes the note itself (callers guarantee it); this is what makes a case-only self-rename legal while a case-variant sibling ("plan" next to "Plan") is refused. (Task 10 removed the unused `current` parameter from both.) The commit message for this task is the one in Step 5, plus a follow-up `fix(core): case-variant siblings block rename and auto-title (NOTE-04)` that is already folded into the code below.

**Verification:** unit-tested (`cargo test -p burrow-core --test title`, then the workspace tests, clippy with `-D warnings`, and `cargo fmt --all --check`).

- [x] **Step 1: Write the failing tests**

Append to `crates/burrow-core/tests/title.rs` (verbatim):

```rust
// --- Milestone 3, task 5 ---------------------------------------------------

#[test]
fn lone_setext_underline_never_titles_a_note() {
    assert_eq!(derive_title("===\nHello"), "Hello");
    assert_eq!(derive_title("  =  \nHello"), "Hello");
    assert_eq!(derive_title("==="), UNTITLED);
    // Real highlight markup still works.
    assert_eq!(derive_title("==hi=="), "hi");
}

#[test]
fn truncation_never_splits_a_grapheme() {
    // 79 letters then a family emoji (7 chars, one grapheme): the 80-char cut
    // would land inside it.
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
    let t = derive_title(&format!("{}{family}", "a".repeat(79)));
    assert_eq!(t, "a".repeat(79));
    // A combining accent stays with its base.
    let t = derive_title(&format!("{}e\u{301}x", "a".repeat(79)));
    assert_eq!(t, "a".repeat(79));
    // Flags (two regional indicators) stay whole.
    let flags = "\u{1F1E9}\u{1F1EA}".repeat(50);
    let t = derive_title(&flags);
    assert_eq!(t.chars().count() % 2, 0);
    assert!(t.chars().count() <= MAX_TITLE_CHARS);
    // The byte cap also respects graphemes.
    let t = derive_title(&family.repeat(30));
    assert!(t.len() <= MAX_DERIVED_TITLE_BYTES);
    assert_eq!(t.chars().count() % 7, 0);
}

#[test]
fn file_name_adds_the_extension() {
    assert_eq!(file_name("Groceries"), "Groceries.md");
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn auto_title_is_unique_among_siblings() {
    let sib = s(&["Untitled", "untitled 2", "Plan"]);
    assert_eq!(auto_title("", &sib), "Untitled 3");
    assert_eq!(auto_title("Plan\nbody", &sib), "Plan 2");
    assert_eq!(auto_title("Fresh", &sib), "Fresh");
}

#[test]
fn auto_title_is_idempotent_and_ignores_itself() {
    // `siblings` never includes the note itself.
    let sib = s(&["Plan", "Other"]);
    // Already named correctly: keeps its own name.
    assert_eq!(auto_title("Plan 2\nbody", &sib), "Plan 2");
    // Feeding the result back in changes nothing.
    let first = auto_title("Plan\nbody", &sib);
    assert_eq!(first, "Plan 2");
    assert_eq!(auto_title("Plan\nbody", &sib), first);
    // A case-only change of its own name is fine.
    let sib = s(&["Other"]);
    assert_eq!(auto_title("plan\nbody", &sib), "plan");
}

#[test]
fn auto_title_avoids_a_case_variant_sibling() {
    // "Plan" and "plan" can be two notes on a case-sensitive filesystem.
    let sib = s(&["plan"]);
    assert_eq!(auto_title("Plan\nbody", &sib), "Plan 2");
}

#[test]
fn check_rename_validates_then_checks_siblings() {
    let sib = s(&["Plan", "Other"]);
    assert_eq!(check_rename("Fresh", &sib), Ok(()));
    assert_eq!(
        check_rename("a/b", &sib),
        Err(RenameError::Invalid(TitleError::InvalidChar('/')))
    );
    assert_eq!(
        check_rename("", &sib),
        Err(RenameError::Invalid(TitleError::Empty))
    );
    assert_eq!(check_rename("other", &sib), Err(RenameError::Taken));
    assert_eq!(check_rename("OTHER", &sib), Err(RenameError::Taken));
}

#[test]
fn check_rename_allows_a_case_only_rename_of_itself() {
    let sib = s(&["Other"]);
    assert_eq!(check_rename("plan", &sib), Ok(()));
    assert_eq!(check_rename("Plan", &sib), Ok(()));
}

#[test]
fn check_rename_refuses_a_case_variant_sibling() {
    // Another note "plan" exists next to "Plan": renaming over it would
    // overwrite it.
    let sib = s(&["plan"]);
    assert_eq!(check_rename("plan", &sib), Err(RenameError::Taken));
}

#[test]
fn forbidden_chars_are_refused_as_you_type() {
    for c in [
        '/', '\\', ':', '*', '?', '"', '<', '>', '|', '#', '^', '[', ']', '\n', '\u{7}',
    ] {
        assert!(is_forbidden_char(c), "{c:?}");
    }
    for c in ['a', ' ', '.', 'é', '日', '-', '_'] {
        assert!(!is_forbidden_char(c), "{c:?}");
    }
}

#[test]
fn empty_notes_are_whitespace_only_without_front_matter() {
    assert!(is_empty_note(""));
    assert!(is_empty_note(" \n\t\r\n"));
    assert!(is_empty_note("\u{feff}\n"));
    assert!(!is_empty_note("x"));
    assert!(!is_empty_note("---\na: b\n---\n"));
    assert!(!is_empty_note("---\na: b\n---"));
}
```

- [x] **Step 2: Run and see them fail**

Run `cargo test -p burrow-core --test title`. Expected: compile errors (`file_name`, `auto_title`, `check_rename`, `RenameError`, `is_forbidden_char`, `is_empty_note` not found).

- [x] **Step 3: Implement**

Apply this diff to `crates/burrow-core/src/title.rs` (the new `unicode_segmentation` import, the `SETEXT_UNDERLINE` regex and its use in `line_title`, the grapheme-aware tail of `truncate_words`, and the new public items at the end):

```diff
@@ -4,6 +4,7 @@
 use crate::markdown::{BOM, Src, front_matter_close};
 use regex::Regex;
 use std::sync::LazyLock;
+use unicode_segmentation::UnicodeSegmentation;
 
 pub const MAX_TITLE_CHARS: usize = 80;
 /// Derived titles also stay under this many bytes: `validate_title` allows
@@ -23,6 +24,9 @@ static BLOCK_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
 static THEMATIC_BREAK: LazyLock<Regex> = LazyLock::new(|| {
     Regex::new(r"^[ \t]*(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})$").unwrap()
 });
+/// A setext underline (`===`) with nothing above it: no text either.
+static SETEXT_UNDERLINE: LazyLock<Regex> =
+    LazyLock::new(|| Regex::new(r"^[ \t]*=+[ \t]*$").unwrap());
 static IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!\[([^\]]*)\]\([^)]*\)").unwrap());
 static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]*)\]\([^)]*\)").unwrap());
 static WIKI: LazyLock<Regex> =
@@ -53,7 +57,7 @@ pub fn derive_title(text: &str) -> String {
 
 /// The title text one line yields, or "" when it yields none.
 fn line_title(line: &str) -> String {
-    if THEMATIC_BREAK.is_match(line) {
+    if THEMATIC_BREAK.is_match(line) || SETEXT_UNDERLINE.is_match(line) {
         return String::new();
     }
     let s = BLOCK_PREFIX.replace(line, "");
@@ -102,19 +106,26 @@ fn trim_title(s: &str) -> &str {
 }
 
 /// Cut to at most `max_chars` characters and `max_bytes` bytes, at a word
-/// boundary when there is one (and always at a character boundary).
+/// boundary when there is one (and always at a grapheme boundary).
 fn truncate_words(s: &str, max_chars: usize, max_bytes: usize) -> &str {
     // The byte offset where character `max_chars` (the first excess one) starts.
     let mut cut = s.char_indices().nth(max_chars).map_or(s.len(), |(i, _)| i);
     if cut > max_bytes {
         cut = max_bytes;
-        while !s.is_char_boundary(cut) {
-            cut -= 1;
-        }
     }
     if cut == s.len() {
         return s;
     }
+    // Back up to the last grapheme boundary at or before `cut`.
+    cut = s
+        .grapheme_indices(true)
+        .map(|(i, _)| i)
+        .take_while(|&i| i <= cut)
+        .last()
+        .unwrap_or(0);
+    if cut == 0 {
+        return "";
+    }
     let head = &s[..cut];
     if s[cut..].starts_with(' ') {
         return head;
@@ -170,3 +181,59 @@ pub fn validate_title(title: &str) -> Result<(), TitleError> {
     }
     Ok(())
 }
+
+/// `title` plus the `.md` extension.
+pub fn file_name(title: &str) -> String {
+    format!("{title}.md")
+}
+
+/// Whether `name` is one of `siblings`, ignoring case. `siblings` are the
+/// *other* notes in the folder and never include the note itself (callers
+/// guarantee it), so a case-only rename of the note itself passes while a
+/// case-variant sibling still counts as taken.
+fn taken_by_sibling(name: &str, siblings: &[String]) -> bool {
+    let lower = name.to_lowercase();
+    siblings.iter().any(|s| s.to_lowercase() == lower)
+}
+
+/// The title an auto-titled note should have now: `derive_title(text)`, made
+/// unique among `siblings` (stems of the *other* notes in its folder, never
+/// including the note itself, compared case-insensitively). Idempotent: the
+/// note's own stem is not in `siblings`, so a note already named correctly
+/// gets its own name back.
+pub fn auto_title(text: &str, siblings: &[String]) -> String {
+    unique_name(&derive_title(text), |n| taken_by_sibling(n, siblings))
+}
+
+#[derive(Clone, Debug, PartialEq, Eq)]
+pub enum RenameError {
+    Invalid(TitleError),
+    Taken,
+}
+
+/// NOTE-04: validate `new_title`, then refuse a name taken by another note in
+/// the folder (case-insensitive). `siblings` excludes the note itself, so a
+/// case-only rename of the note is legal.
+pub fn check_rename(new_title: &str, siblings: &[String]) -> Result<(), RenameError> {
+    validate_title(new_title).map_err(RenameError::Invalid)?;
+    if taken_by_sibling(new_title, siblings) {
+        return Err(RenameError::Taken);
+    }
+    Ok(())
+}
+
+/// Characters the title field refuses as you type (NOTE-04).
+pub fn is_forbidden_char(c: char) -> bool {
+    FORBIDDEN.contains(&c) || c.is_control()
+}
+
+/// NOTE-03 empty notes: whitespace only, and no front matter.
+pub fn is_empty_note(text: &str) -> bool {
+    let text = text.strip_prefix(BOM).unwrap_or(text);
+    text.trim().is_empty() && front_matter_close(&Src::new(text)).is_none()
+}
```

- [x] **Step 4: Run and see them pass**

Run `cargo test -p burrow-core`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all --check`. Expected: all pass (33 tests in `tests/title.rs`).

- [x] **Step 5: Commit**

```
feat(core): auto-title naming, rename checks, setext and grapheme fixes (NOTE-03, NOTE-04)
```

---

### Task 6: App foundation: entry point, i18n, settings, welcome window (VLT-03, VLT-04, §12 storage, §15)

**Files:** Create `crates/burrow/build.rs`, `data/tech.benpaulsen.Burrow.gschema.xml`, `data/icons/hicolor/scalable/apps/tech.benpaulsen.Burrow.svg`, `crates/burrow/src/i18n.rs`, `crates/burrow/src/settings.rs`, `crates/burrow/src/app/mod.rs`, `crates/burrow/src/app/app.rs`, `crates/burrow/src/app/welcome.rs`, `po/POTFILES`, `po/LINGUAS`, `po/burrow.pot` (generated), `tools/i18n/update-pot.sh`. Modify `crates/burrow/src/main.rs`, `crates/burrow/Cargo.toml`, `crates/burrow/src/style.css`.

**Interfaces (produces):**
```rust
// crate::i18n
pub fn init();
pub fn gettext(s: &str) -> String;
pub fn gettext_f(s: &str, args: &[(&str, &str)]) -> String;
pub fn ngettext_f(one: &str, many: &str, n: u32, args: &[(&str, &str)]) -> String;
// crate::settings
pub fn settings() -> gio::Settings;
#[cfg(test)] pub fn in_memory() -> gio::Settings;
pub fn last_vault(s: &gio::Settings) -> Option<PathBuf>;
pub fn remember_vault(s: &gio::Settings, root: &Path);
pub fn recent_vaults(s: &gio::Settings) -> Vec<PathBuf>;
// crate::app
pub fn run() -> glib::ExitCode;
pub struct App { pub settings: gio::Settings, /* private: welcome, vault_root, placeholder */ }
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> R;     // thread_local; never nest
impl App { pub fn start(&mut self); pub fn open_vault(&mut self, root: PathBuf); pub fn quit(&mut self); }
// crate::app::welcome
pub struct Welcome { banner: adw::Banner }
pub enum WelcomeMsg { Create, OpenExisting, Chosen(PathBuf), Missing(PathBuf) }
// Actions on the application: app.quit (Ctrl+Q), app.about
```

Verification: unit tests (settings, i18n); container-verified (screenshots `shots/m3t6-f3.png`, `shots/m3t6-missing.png`, `shots/m3t6-vault.png`, `shots/m3t6-about.png`; runs below). Environment for container runs: `export BURROW_XVFB_CONTAINER=burrow-m3-draft`. Never touch the host's GSettings: container runs use `GSETTINGS_BACKEND=keyfile` with `XDG_CONFIG_HOME` and `HOME` under `/tmp` in the container.


- [x] **Step 1: Dependency, schema and its build script**

In `crates/burrow/Cargo.toml` add under `[dependencies]` (first line): `gettext-rs = { version = "0.8.0", features = ["gettext-system"] }`.

`data/tech.benpaulsen.Burrow.gschema.xml`:
```xml
<?xml version="1.0" encoding="UTF-8"?>
<schemalist gettext-domain="burrow">
  <enum id="tech.benpaulsen.Burrow.LineWidth">
    <value nick="narrow" value="0"/>
    <value nick="medium" value="1"/>
    <value nick="wide" value="2"/>
    <value nick="full" value="3"/>
  </enum>
  <schema id="tech.benpaulsen.Burrow" path="/tech/benpaulsen/Burrow/">
    <key name="last-vault" type="s">
      <default>''</default>
      <summary>Last vault</summary>
      <description>The folder of the vault open when Burrow last quit. Empty on first run (VLT-04).</description>
    </key>
    <key name="recent-vaults" type="as">
      <default>[]</default>
      <summary>Recent vaults</summary>
      <description>Vault folders, most recently opened first (VLT-05).</description>
    </key>
    <key name="use-system-font" type="b">
      <default>true</default>
      <summary>Use system font</summary>
    </key>
    <key name="editor-font" type="s">
      <default>''</default>
      <summary>Editor font</summary>
      <description>A Pango font description, used when use-system-font is off.</description>
    </key>
    <key name="line-width" enum="tech.benpaulsen.Burrow.LineWidth">
      <default>'medium'</default>
      <summary>Line width</summary>
    </key>
    <key name="spell-check" type="b">
      <default>true</default>
      <summary>Spell check</summary>
    </key>
    <key name="show-markdown-syntax" type="b">
      <default>false</default>
      <summary>Show Markdown syntax in new windows</summary>
      <description>What a new window starts with. Ctrl+M toggles it per window and is not saved here.</description>
    </key>
  </schema>
</schemalist>
```

`crates/burrow/build.rs`:
```rust
//! Compile the GSettings schema into OUT_DIR so a dev build (`cargo run`, the
//! Xvfb container) finds it without installing anything (spec §12).
use std::path::Path;
use std::process::Command;

fn main() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let schema = data.join("tech.benpaulsen.Burrow.gschema.xml");
    println!("cargo:rerun-if-changed={}", schema.display());
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("schemas");
    std::fs::create_dir_all(&out).unwrap();
    // glib-compile-schemas compiles every *.gschema.xml in a folder; copy
    // ours alone so stray files can't break the build.
    std::fs::copy(&schema, out.join("tech.benpaulsen.Burrow.gschema.xml")).unwrap();
    match Command::new("glib-compile-schemas")
        .arg("--strict")
        .arg(&out)
        .status()
    {
        Ok(s) if s.success() => {}
        // A malformed schema is a bug: fail the build.
        Ok(s) => panic!("glib-compile-schemas failed: {s}"),
        // Not installed (Debian splits it into libglib2.0-bin): the app falls
        // back to the installed schema at runtime.
        Err(e) => {
            println!("cargo:warning=glib-compile-schemas not run ({e}); using the installed schema")
        }
    }
}
```

Run `cargo build -p burrow`. Expect it to succeed and `target/debug/build/burrow-*/out/schemas/gschemas.compiled` to exist.


- [x] **Step 2: Settings helpers (tests first)**

Write the `#[cfg(test)] mod tests` block first and watch it fail to compile, then add the functions.

`crates/burrow/src/settings.rs`:
```rust
//! App-wide settings in GSettings (VLT-04, spec §12).
//!
//! The schema is compiled at build time into OUT_DIR (`build.rs`), so dev
//! builds need nothing installed. An installed build finds the system copy.

use relm4::gtk::gio;
use relm4::gtk::gio::prelude::*;
use std::path::{Path, PathBuf};

pub const SCHEMA_ID: &str = "tech.benpaulsen.Burrow";

/// Most recent vaults kept (VLT-05).
const RECENT_MAX: usize = 10;

fn schema() -> Option<gio::SettingsSchema> {
    let default = gio::SettingsSchemaSource::default();
    // Prefer the dev copy: it matches this binary's code.
    let dev_dir = Path::new(env!("OUT_DIR")).join("schemas");
    let dev = dev_dir
        .join("gschemas.compiled")
        .exists()
        .then(|| gio::SettingsSchemaSource::from_directory(&dev_dir, default.as_ref(), false).ok())
        .flatten();
    dev.or(default)?.lookup(SCHEMA_ID, true)
}

/// The app's settings, on the default backend (dconf on a desktop). Panics
/// if no schema is found: that's a broken build or install.
pub fn settings() -> gio::Settings {
    let schema = schema().unwrap_or_else(|| panic!("GSettings schema {SCHEMA_ID} not found"));
    gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None)
}

/// Settings in memory, for tests: nothing reaches the user's dconf.
#[cfg(test)]
pub fn in_memory() -> gio::Settings {
    let schema = schema().expect("schema");
    gio::Settings::new_full(&schema, Some(&gio::memory_settings_backend_new()), None)
}

/// The vault open when Burrow last quit; `None` on first run (VLT-04).
pub fn last_vault(s: &gio::Settings) -> Option<PathBuf> {
    let v = s.string("last-vault");
    (!v.is_empty()).then(|| PathBuf::from(v.as_str()))
}

/// Vaults, most recently opened first.
#[allow(dead_code)] // the vault switcher (VLT-05) reads it
pub fn recent_vaults(s: &gio::Settings) -> Vec<PathBuf> {
    s.strv("recent-vaults")
        .iter()
        .map(|g| PathBuf::from(g.as_str()))
        .collect()
}

/// Make `root` the last vault and put it first in recent-vaults (VLT-05):
/// de-duplicated, at most ten.
pub fn remember_vault(s: &gio::Settings, root: &Path) {
    let root = root.to_string_lossy();
    let mut recent: Vec<String> = s
        .strv("recent-vaults")
        .iter()
        .map(|g| g.to_string())
        .filter(|v| *v != root)
        .collect();
    recent.insert(0, root.to_string());
    recent.truncate(RECENT_MAX);
    let recent: Vec<&str> = recent.iter().map(String::as_str).collect();
    s.set_strv("recent-vaults", recent.as_slice()).ok();
    s.set_string("last-vault", &root).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let s = in_memory();
        assert_eq!(last_vault(&s), None);
        assert!(recent_vaults(&s).is_empty());
        assert!(s.boolean("use-system-font"));
        assert_eq!(s.string("editor-font"), "");
        assert!(s.boolean("spell-check"));
        assert!(!s.boolean("show-markdown-syntax"));
        assert_eq!(s.string("line-width"), "medium");
        // A value the enum doesn't have is refused, not stored.
        assert!(s.set_string("line-width", "huge").is_err());
        s.set_string("line-width", "wide").unwrap();
        assert_eq!(s.enum_("line-width"), 2);
    }

    #[test]
    fn remember_moves_to_front_and_dedupes() {
        let s = in_memory();
        for p in ["/a", "/b", "/a"] {
            remember_vault(&s, Path::new(p));
        }
        assert_eq!(
            recent_vaults(&s),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        assert_eq!(last_vault(&s), Some(PathBuf::from("/a")));
    }

    #[test]
    fn recent_is_capped_at_ten() {
        let s = in_memory();
        for i in 0..12 {
            remember_vault(&s, Path::new(&format!("/v{i}")));
        }
        let r = recent_vaults(&s);
        assert_eq!(r.len(), 10);
        assert_eq!(r[0], PathBuf::from("/v11"));
        assert_eq!(r[9], PathBuf::from("/v2"));
    }

    #[test]
    fn two_in_memory_settings_dont_share() {
        let (a, b) = (in_memory(), in_memory());
        remember_vault(&a, Path::new("/x"));
        assert_eq!(last_vault(&b), None);
    }
}
```

Run `cargo test -p burrow settings`. Expect 4 passing tests.


- [x] **Step 3: i18n wrappers, POTFILES, pot script**

Note the `ngettext_f` `#[allow(dead_code)]` until milestone 4 uses it.

`crates/burrow/src/i18n.rs`:
```rust
//! Translations (spec §15). Every user-visible string goes through here.
//!
//! - `gettext("Move to Trash")` for plain strings.
//! - `gettext_f("“{name}” moved to trash", &[("name", &title)])` for strings
//!   with placeholders: translators see and move the named `{name}`, which
//!   `format!` can't offer (its format string must be a literal).
//! - `ngettext_f` for plurals ("Updated links in {n} notes").
//!
//! The message catalogue is `po/burrow.pot`, regenerated by
//! `tools/i18n/update-pot.sh` (xgettext's Rust parser, keywords listed there).

use gettextrs::LocaleCategory;
use std::path::PathBuf;

pub const DOMAIN: &str = "burrow";

/// Where compiled catalogues live: `$BURROW_LOCALEDIR` at runtime (dev runs,
/// tests), else the install prefix's, baked in at build time (meson will set
/// it), else the Flatpak default.
fn locale_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("BURROW_LOCALEDIR") {
        return d.into();
    }
    option_env!("BURROW_LOCALEDIR")
        .unwrap_or("/app/share/locale")
        .into()
}

/// Call first thing in `main`, before any string is looked up. GTK sets the
/// locale again during its init; doing it here too makes strings looked up
/// before GTK starts (command-line errors) translate as well.
pub fn init() {
    // SAFETY: called first thing in `main`, before any thread exists
    // (setlocale isn't thread-safe; GTK calls it again during its init).
    unsafe {
        gettextrs::setlocale(LocaleCategory::LcAll, "");
    }
    // Failures here only mean "untranslated": never fatal.
    let _ = gettextrs::bindtextdomain(DOMAIN, locale_dir());
    let _ = gettextrs::bind_textdomain_codeset(DOMAIN, "UTF-8");
    let _ = gettextrs::textdomain(DOMAIN);
}

pub fn gettext(msgid: &str) -> String {
    gettextrs::gettext(msgid)
}

/// Translate, then fill `{key}` placeholders.
pub fn gettext_f(msgid: &str, args: &[(&str, &str)]) -> String {
    fill(gettextrs::gettext(msgid), args)
}

/// Plural form for `n`, then fill `{key}` placeholders (`{n}` is not filled
/// automatically: pass it).
#[allow(dead_code)] // first used by milestone 4 ("Updated links in {n} notes")
pub fn ngettext_f(msgid: &str, plural: &str, n: u32, args: &[(&str, &str)]) -> String {
    fill(gettextrs::ngettext(msgid, plural, n), args)
}

fn fill(mut s: String, args: &[(&str, &str)]) -> String {
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untranslated_strings_pass_through_and_fill() {
        // No init: the C locale, so msgids come back as they are.
        assert_eq!(gettext("Move to Trash"), "Move to Trash");
        assert_eq!(
            gettext_f("“{name}” moved to trash", &[("name", "Gift ideas")]),
            "“Gift ideas” moved to trash"
        );
        assert_eq!(
            ngettext_f(
                "Updated links in {n} note",
                "Updated links in {n} notes",
                3,
                &[("n", "3")]
            ),
            "Updated links in 3 notes"
        );
    }
}
```

`po/POTFILES`:
```
# Source files with translatable strings (tools/i18n/update-pot.sh).
crates/burrow/src/main.rs
crates/burrow/src/app/mod.rs
crates/burrow/src/app/app.rs
crates/burrow/src/app/welcome.rs
```

`po/LINGUAS` holds one comment line: `# Language codes with a translation in this folder, one per line.`

`tools/i18n/update-pot.sh`:
```sh
#!/bin/sh
# Regenerate po/burrow.pot from the files in po/POTFILES (spec §15).
# Needs xgettext 0.24 or later (its Rust parser). Keywords match
# crates/burrow/src/i18n.rs.
set -eu
cd "$(dirname "$0")/../.."
list=$(mktemp)
grep -v '^#' po/POTFILES | grep . > "$list"
xgettext --language=Rust --from-code=UTF-8 --add-comments=Translators \
  --keyword=gettext --keyword=gettext_f --keyword=ngettext_f:1,2 \
  --package-name=burrow \
  --files-from="$list" --output=po/burrow.pot
rm -f "$list"
echo "po/burrow.pot: $(grep -c '^msgid ' po/burrow.pot) entries (including the header)"
```

Run `chmod +x tools/i18n/update-pot.sh && tools/i18n/update-pot.sh`. Expect `po/burrow.pot: 10 entries (25 after Task 7 and the fix round) (including the header)` and two entries flagged `#, rust-format` (`{path}`, `{name}`). `cargo test -p burrow i18n` passes.


- [x] **Step 4: Icon for dev builds**

Copy the interim icon without its background square, so it sits on any window colour:

```
mkdir -p data/icons/hicolor/scalable/apps
grep -v '<rect width="128" height="128" fill="#fafafb"/>' design/icon/burrow-interim.svg > data/icons/hicolor/scalable/apps/tech.benpaulsen.Burrow.svg
```
`app::run` adds `data/icons` to the icon theme's search path (below), so the icon name `tech.benpaulsen.Burrow` resolves before the app is installed.


- [x] **Step 5: Welcome window (F3, VLT-03; banner VLT-04)**

The page is laid out by hand (not `AdwStatusPage`) because F3 sets title and description closer together. The description clamps at 430 px so it wraps after "new vault," as in the mockup. `Missing` is the launch-time banner and the reply when a chosen folder is not a directory; `Error(String)` carries the new spec §20 messages ("Couldn't create the folder at {path}.", "Couldn't open the folder chooser."). "Create a Vault" is a `FileDialog::save` suggesting `Notes` in ~/Documents (fall back to home), then `create_dir_all`; a dismissed dialog is silent.

`crates/burrow/src/app/welcome.rs`:
```rust
//! The welcome window (VLT-03, board F3), with VLT-04's error banner when
//! the last vault has gone.

use super::with_app;
use crate::i18n::{gettext, gettext_f};
use relm4::adw::prelude::*;
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::path::{Path, PathBuf};

pub struct Welcome {
    banner: adw::Banner,
}

#[derive(Debug)]
pub enum WelcomeMsg {
    /// "Create a Vault": choose where, make the folder, open it.
    Create,
    /// "Open Existing Folder…": choose a folder, open it.
    OpenExisting,
    /// A folder was chosen: open it as the vault (this window goes).
    Chosen(PathBuf),
    /// A vault folder can't be found: say so in the banner.
    Missing(PathBuf),
    /// Something else went wrong: show this text in the banner.
    Error(String),
}

impl Welcome {
    fn show_error(&self, text: &str) {
        self.banner.set_title(text);
        self.banner.set_revealed(true);
    }
}

/// Where the "Create a Vault" chooser starts: `~/Documents`, else home.
fn documents_dir() -> PathBuf {
    gtk::glib::user_special_dir(gtk::glib::UserDirectory::Documents)
        .filter(|d| d.is_dir())
        .unwrap_or_else(gtk::glib::home_dir)
}

/// Ask for a folder, then send `Chosen`. A dismissed dialog stays silent;
/// any other failure says so in the banner.
///
/// `create` is the "Create a Vault" flavour: a save dialog that starts in
/// `~/Documents` suggesting a new `Notes` folder (a folder chooser can't offer
/// one, and would let Create turn `~/Documents` itself into the vault). The
/// chosen name is made as a folder.
fn choose_folder(sender: &ComponentSender<Welcome>, create: bool) {
    let dialog = gtk::FileDialog::builder().modal(true).build();
    if create {
        dialog.set_title(&gettext("Create a Vault"));
        dialog.set_accept_label(Some(&gettext("Create")));
        dialog.set_initial_folder(Some(&gtk::gio::File::for_path(documents_dir())));
        dialog.set_initial_name(Some(&gettext("Notes")));
    } else {
        dialog.set_title(&gettext("Open Existing Folder…"));
    }
    let window = relm4::main_application().active_window();
    let s = sender.clone();
    let done = move |r: Result<gtk::gio::File, gtk::glib::Error>| {
        let file = match r {
            Ok(f) => f,
            Err(e) if e.matches(gtk::DialogError::Dismissed) => return,
            Err(e) => {
                eprintln!("burrow: folder chooser failed: {e}");
                s.input(WelcomeMsg::Error(gettext(
                    "Couldn't open the folder chooser.",
                )));
                return;
            }
        };
        let Some(path) = file.path() else { return };
        if create && let Err(e) = std::fs::create_dir_all(&path) {
            eprintln!("burrow: can't create {}: {e}", path.display());
            s.input(WelcomeMsg::Error(gettext_f(
                "Couldn't create the folder at {path}.",
                &[("path", &path.to_string_lossy())],
            )));
            return;
        }
        s.input(WelcomeMsg::Chosen(path));
    };
    if create {
        dialog.save(window.as_ref(), None::<&gtk::gio::Cancellable>, done);
    } else {
        dialog.select_folder(window.as_ref(), None::<&gtk::gio::Cancellable>, done);
    }
}

impl SimpleComponent for Welcome {
    /// The vault folder that couldn't be found, if the app launched because
    /// of that.
    type Init = Option<PathBuf>;
    type Input = WelcomeMsg;
    type Output = ();
    type Root = adw::ApplicationWindow;
    type Widgets = ();

    fn init_root() -> Self::Root {
        adw::ApplicationWindow::builder()
            .default_width(720)
            .default_height(560)
            .title(gettext("Burrow"))
            .build()
    }

    fn init(
        missing: Option<PathBuf>,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let create = gtk::Button::builder()
            .label(gettext("Create a Vault"))
            .css_classes(["pill", "suggested-action"])
            .build();
        let open = gtk::Button::builder()
            .label(gettext("Open Existing Folder…"))
            .css_classes(["pill"])
            .build();
        let s = sender.clone();
        create.connect_clicked(move |_| s.input(WelcomeMsg::Create));
        let s = sender.clone();
        open.connect_clicked(move |_| s.input(WelcomeMsg::OpenExisting));
        let buttons = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .halign(gtk::Align::Center)
            .width_request(220)
            .build();
        buttons.append(&create);
        buttons.append(&open);
        // Laid out by hand rather than as an AdwStatusPage: F3 sets the title
        // and the two-line description closer together than the page does.
        let icon = gtk::Image::builder()
            .icon_name(crate::APP_ID)
            .pixel_size(128)
            .build();
        let title = gtk::Label::builder()
            .label(gettext("Welcome to Burrow"))
            .css_classes(["title-1"])
            .margin_top(12)
            .build();
        let description = gtk::Label::builder()
            .label(gettext(
                "Plain Markdown notes in a folder you own. Start a new vault, or open an existing one, even from Obsidian.",
            ))
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes(["welcome-description"])
            .margin_top(12)
            .margin_bottom(24)
            .build();
        let description = adw::Clamp::builder()
            .maximum_size(430)
            .tightening_threshold(430)
            .child(&description)
            .build();
        let page = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .valign(gtk::Align::Center)
            .vexpand(true)
            .margin_start(24)
            .margin_end(24)
            .margin_bottom(20)
            .build();
        page.append(&icon);
        page.append(&title);
        page.append(&description);
        page.append(&buttons);
        let banner = adw::Banner::builder().css_classes(["error"]).build();
        let model = Welcome {
            banner: banner.clone(),
        };
        if let Some(p) = missing {
            sender.input(WelcomeMsg::Missing(p));
        }
        let tv = adw::ToolbarView::new();
        // F3's header carries only the close button.
        tv.add_top_bar(
            &adw::HeaderBar::builder()
                .show_title(false)
                .css_classes(["flat"])
                .build(),
        );
        tv.add_top_bar(&banner);
        tv.set_content(Some(&page));
        root.set_content(Some(&tv));
        ComponentParts { model, widgets: () }
    }

    fn update(&mut self, msg: WelcomeMsg, sender: ComponentSender<Self>) {
        match msg {
            WelcomeMsg::Create => choose_folder(&sender, true),
            WelcomeMsg::OpenExisting => choose_folder(&sender, false),
            WelcomeMsg::Chosen(p) => {
                if !Path::new(&p).is_dir() {
                    sender.input(WelcomeMsg::Missing(p));
                    return;
                }
                // From an idle: open_vault destroys this window, and that
                // mustn't happen inside this component's own update.
                gtk::glib::idle_add_local_once(move || with_app(|a| a.open_vault(p)));
            }
            WelcomeMsg::Error(text) => self.show_error(&text),
            WelcomeMsg::Missing(p) => self.show_error(&gettext_f(
                "The vault at {path} couldn't be found.",
                &[("path", &p.to_string_lossy())],
            )),
        }
    }
}
```


- [x] **Step 6: App lifecycle, module, entry point, CSS**

`app/mod.rs` needs `#[allow(clippy::module_inception)]` because the brief fixes the `app/app.rs` layout.

`crates/burrow/src/app/mod.rs`:
```rust
//! The app proper (milestone 3): `burrow` with no arguments runs this. The
//! developer modes keep `DevWindow` (see `main.rs`).

#[allow(clippy::module_inception)] // the brief's layout: app/app.rs holds App
mod app;
pub mod welcome;

#[allow(unused_imports)] // Task 7 names `App`
pub use app::{App, run, with_app};
```

`crates/burrow/src/app/app.rs`:
```rust
//! Application lifecycle (VLT-03, VLT-04): startup, activation, quit, and
//! which window shows when.

use super::welcome::Welcome;
use crate::i18n::{gettext, gettext_f};
use relm4::adw::prelude::*;
use relm4::gtk::gio;
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::cell::RefCell;
use std::path::{Path, PathBuf};

/// The app's state: settings and whichever window is up. Reached from
/// anywhere on the main thread through [`with_app`].
pub struct App {
    pub settings: gio::Settings,
    welcome: Option<Controller<Welcome>>,
    /// The open vault's folder. Task 7 replaces this and `placeholder` with
    /// the vault service and its note windows.
    vault_root: Option<PathBuf>,
    placeholder: Option<adw::ApplicationWindow>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Run `f` on the app state. Don't nest calls (a `BorrowMutError`): widget
/// callbacks are fine, since they run from the main loop.
///
/// Panics before `startup` has installed the state.
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with(|a| {
        f(a.borrow_mut()
            .as_mut()
            .expect("App not installed (before startup)"))
    })
}

impl App {
    fn new(settings: gio::Settings) -> Self {
        App {
            settings,
            welcome: None,
            vault_root: None,
            placeholder: None,
        }
    }

    /// VLT-03/04: open the last vault, or the welcome window (with an error
    /// banner when the last vault's folder is gone).
    pub fn start(&mut self) {
        match crate::settings::last_vault(&self.settings) {
            Some(root) if root.is_dir() => self.open_vault(root),
            Some(root) => self.show_welcome(Some(root)),
            None => self.show_welcome(None),
        }
    }

    fn show_welcome(&mut self, missing: Option<PathBuf>) {
        let ctl = Welcome::builder().launch(missing).detach();
        let window = ctl.widget().clone();
        relm4::main_application().add_window(&window);
        self.welcome = Some(ctl);
        window.present();
    }

    /// Open `root` as the vault and remember it. The new window appears
    /// before the welcome window goes, so the app never has no window (it
    /// would quit).
    ///
    /// Until Task 7 the "vault window" is a placeholder.
    pub fn open_vault(&mut self, root: PathBuf) {
        crate::settings::remember_vault(&self.settings, &root);
        let window = placeholder_window(&root);
        relm4::main_application().add_window(&window);
        window.present();
        self.vault_root = Some(root);
        if let Some(old) = self.placeholder.replace(window) {
            old.destroy();
        }
        if let Some(ctl) = self.welcome.take() {
            ctl.widget().destroy();
        }
    }

    /// Close every window; the application exits with the last one.
    pub fn quit(&mut self) {
        if let Some(ctl) = self.welcome.take() {
            ctl.widget().destroy();
        }
        if let Some(w) = self.placeholder.take() {
            w.destroy();
        }
        self.vault_root = None;
        relm4::main_application().quit();
    }
}

/// Stand-in for the note window until Task 7: names the vault.
fn placeholder_window(root: &Path) -> adw::ApplicationWindow {
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let page = adw::StatusPage::builder()
        .icon_name("folder-documents-symbolic")
        .title(gettext_f("Vault “{name}”", &[("name", &name)]))
        .description(root.to_string_lossy())
        .build();
    let tv = adw::ToolbarView::new();
    tv.add_top_bar(&adw::HeaderBar::new());
    tv.set_content(Some(&page));
    adw::ApplicationWindow::builder()
        .default_width(900)
        .default_height(640)
        .title(gettext("Burrow"))
        .content(&tv)
        .build()
}

/// The About dialog (spec §15), over the active window.
fn show_about() {
    let dialog = adw::AboutDialog::builder()
        .application_name(gettext("Burrow"))
        .application_icon(crate::APP_ID)
        .developer_name("Ben Paulsen")
        .developers(["Ben Paulsen"])
        .version(env!("CARGO_PKG_VERSION"))
        .license_type(gtk::License::Gpl30)
        .comments(gettext(
            "A native GNOME notes app for plain Markdown vaults",
        ))
        .build();
    dialog.present(relm4::main_application().active_window().as_ref());
}

/// Run the app (`burrow` with no arguments).
pub fn run() -> gtk::glib::ExitCode {
    let app = relm4::main_adw_application();
    app.set_application_id(Some(crate::APP_ID));
    app.connect_startup(|app| {
        relm4::set_global_css(include_str!("../style.css"));
        // Dev builds: the icon sits in the source tree until it is installed.
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::IconTheme::for_display(&display)
                .add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/icons"));
        }
        APP.with(|a| *a.borrow_mut() = Some(App::new(crate::settings::settings())));
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(|_, _| with_app(|a| a.quit()));
        app.add_action(&quit);
        let about = gio::SimpleAction::new("about", None);
        about.connect_activate(|_, _| show_about());
        app.add_action(&about);
        app.set_accels_for_action("app.quit", &["<Control>q"]);
    });
    // activate: the first launch, and every later `burrow` while this one
    // runs (GApplication forwards it over D-Bus; there is one instance).
    app.connect_activate(|app| {
        // The first window, not the active one: none may be active yet.
        if let Some(w) = app.windows().first() {
            w.present();
        } else {
            with_app(|a| a.start());
        }
    });
    // Only argv[0]: GApplication must not parse Burrow's own options.
    let argv0: Vec<String> = std::env::args().take(1).collect();
    app.run_with_args(&argv0)
}
```

Modify `crates/burrow/src/main.rs`; its full new content:
`crates/burrow/src/main.rs`:
```rust
//! Burrow: a native GNOME notes app for plain Markdown vaults.
//!
//! `burrow` with no arguments runs the app (milestone 3). The developer
//! modes (`burrow --dev-open FILE`, `--fidelity`, ... see `dev::args`) run the
//! single-file `DevWindow`.

mod app;
mod dev;
mod editor;
mod i18n;
mod note_header;
mod settings;

use relm4::prelude::*;

pub const APP_ID: &str = "tech.benpaulsen.Burrow";

fn main() -> relm4::gtk::glib::ExitCode {
    i18n::init();
    if std::env::args().len() == 1 {
        return app::run();
    }
    let args = match dev::args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("burrow: {e}\n{}", dev::args::USAGE);
            std::process::exit(2);
        }
    };
    let app = RelmApp::new(APP_ID).with_args(Vec::new());
    // A dev run must never hand itself to a running Burrow over D-Bus (it
    // would just activate that one and exit).
    app.allow_multiple_instances(true);
    relm4::set_global_css(include_str!("style.css"));
    app.run::<dev::window::DevWindow>(args);
    relm4::gtk::glib::ExitCode::SUCCESS
}
```

Append to `crates/burrow/src/style.css`:
```css
/* AdwBanner has no error style in libadwaita 1.10: the welcome window's
   missing-vault banner (VLT-04) and later error banners use this. */
banner.error > revealer > widget {
  background-color: @error_bg_color;
  color: @error_fg_color;
}
banner.error > revealer > widget button {
  color: @error_fg_color;
}

/* The welcome window's description (F3). */
label.welcome-description {
  font-size: 15px;
  color: alpha(@window_fg_color, 0.7);
}
```

Run `cargo fmt && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`. Expect all clean and passing.


- [x] **Step 7: Container verification**

Set up an isolated home per scenario (do not use `sh -c` with `rm`; use a fresh directory name instead of cleaning one):

```
export BURROW_XVFB_CONTAINER=burrow-m3-draft
. tools/xvfb/common.sh; up; build
podman exec $C mkdir -p /tmp/hh4/cfg/gtk-4.0
podman exec $C cp /root/.config/gtk-4.0/settings.ini /tmp/hh4/cfg/gtk-4.0/settings.ini     # close-only decoration layout
podman exec -d -w /src -e DISPLAY=:99 -e GDK_BACKEND=x11 -e NO_AT_BRIDGE=1 -e GSK_RENDERER=cairo \
  -e HOME=/tmp/hh4 -e XDG_CONFIG_HOME=/tmp/hh4/cfg -e GSETTINGS_BACKEND=keyfile \
  $C dbus-run-session -- ./target-container/debug/burrow
W=$(podman exec -e DISPLAY=:99 $C xdotool search --sync --onlyvisible --name '^Burrow$')
podman exec -e DISPLAY=:99 $C import -window $W /src/shots/m3t6-f3.png
```
1. **First run (F3).** No settings. Look at `shots/m3t6-f3.png` beside `design/mockups/F3-First-run.png`. It must show: the notebook icon, "Welcome to Burrow", the description wrapped after "Start a new vault," and two 220 px pill buttons (suggested "Create a Vault", then "Open Existing Folder…"), a close-only header, no banner. Measured against the mockup: title and buttons within about 10 px.
2. **Missing vault (VLT-04).** Create `/tmp/hh5/cfg/glib-2.0/settings/keyfile` in the container containing `[tech/benpaulsen/Burrow]` and `last-vault='/tmp/gone-vault'`, launch with `HOME=/tmp/hh5 XDG_CONFIG_HOME=/tmp/hh5/cfg`, screenshot to `shots/m3t6-missing.png`. Expect a red banner across the top, white text: "The vault at /tmp/gone-vault couldn't be found." above the F3 content.
3. **Existing vault, second launch, quit.** Keyfile with `last-vault='/tmp/vaultA'` (the folder exists). In one session bus (`dbus-run-session -- sh script`): start `burrow`, wait 4 s, start `burrow` again, then `gdbus call --session --dest tech.benpaulsen.Burrow --object-path /tech/benpaulsen/Burrow --method org.freedesktop.Application.ActivateAction quit '[]' '{}'`. Measured: visible Burrow windows before 1, after the second launch 1; the second `burrow` exits 0; one process; after the quit action 0 processes. `shots/m3t6-vault.png` shows the placeholder "Vault “vaultA”" with its path. The keyfile afterwards holds the vault in `recent-vaults`.
4. **About.** In the same style of session call `ActivateAction about`; `shots/m3t6-about.png` shows the dialog: icon, "Burrow", "Ben Paulsen", version 0.1.0, Details / Credits / Legal rows.
5. **Developer modes.** `cargo run -q -p burrow-core --example fixtures -- target/fixtures`, then `tools/xvfb/run.sh --fidelity target/fixtures/r1.md`: no `FAIL` lines.
6. **Create a Vault (fix round 1).** Click Create: a save dialog opens with Name "Notes" selected (`shots/m3t6-save-dialog.png`; the container's fallback dialog starts in home, ignoring initial_folder). Create `/tmp/hh6/Documents/Notes` as a regular file, choose that path and Replace: the banner reads "Couldn't create the folder at /tmp/hh6/Documents/Notes." (`shots/m3t6-create-error.png`). Choosing `/tmp/hh6/Documents/Fresh` creates the folder and opens it as the vault (`last-vault` updated). Also add to spec §20 ("Decided while planning milestone 3") the "Welcome window errors" bullet.
7. When finished: `tools/xvfb/down.sh`.

Commit: `feat(app): entry point, i18n, GSettings, welcome window (VLT-03, VLT-04)`.

---

### Task 7: The vault service and note windows (WIN-01, WIN-02, WIN-03, WIN-05, VLT-02, VLT-04)

**Files:** Create `crates/burrow/src/app/vault.rs`, `crates/burrow/src/app/window/mod.rs`, `crates/burrow/src/app/sidebar.rs` (a stub: `SidebarEvent` and a flat note list, which Task 8 replaces), `tools/xvfb/app.sh`. Modify `crates/burrow/src/app/app.rs`, `crates/burrow/src/app/mod.rs`, `crates/burrow/src/style.css`, `crates/burrow/Cargo.toml` (dev-dependency `tempfile = "3"`), `po/POTFILES`, `po/burrow.pot` (regenerate).

**Interfaces:** as the brief, with these additions: `WinId` also derives `PartialOrd, Ord`; `Vault::notes() -> Vec<PathBuf>`, `Vault::app_settings() -> gio::Settings` (a window must not call `with_app`, which is borrowed while `open_vault` launches windows), `Vault::new_window_on_recent() -> WinId` (what `win.new-window` calls), `Vault::set_window_geometry(win, (w, h), sidebar_shown)`; `pub const MIN_WINDOW: i32 = 360`, `pub fn restored_size(&WindowState) -> (i32, i32)`. `claim` does not present the owner: the caller does. `App` now holds `vault: Option<Vault>`; `open_vault` keeps its signature and shows the welcome banner if the scan fails.

Verification: unit tests (claims, size clamp, vault open, New Window note choice, state.json); container-verified (shots `a1.png`, `a1-hidden.png`, `a1-nas.png`, `e5.png`, `e5-menu.png`, `restore-w1.png`, runs below). Run with `export BURROW_XVFB_CONTAINER=burrow-m3-draft`.

- [x] **Step 1: Dependency, module list and CSS**

Apply to `crates/burrow/Cargo.toml`:
```diff
diff --git a/crates/burrow/Cargo.toml b/crates/burrow/Cargo.toml
index 855e4ac..78a5506 100644
--- a/crates/burrow/Cargo.toml
+++ b/crates/burrow/Cargo.toml
@@ -6,6 +6,9 @@ edition.workspace = true
 license.workspace = true
 rust-version.workspace = true
 
+[dev-dependencies]
+tempfile = "3"
+
 [dependencies]
 gettext-rs = { version = "0.8.0", features = ["gettext-system"] }
 burrow-core = { path = "../burrow-core" }
```

Apply to `crates/burrow/src/app/mod.rs`:
```diff
diff --git a/crates/burrow/src/app/mod.rs b/crates/burrow/src/app/mod.rs
index 68662eb..1ab1cd6 100644
--- a/crates/burrow/src/app/mod.rs
+++ b/crates/burrow/src/app/mod.rs
@@ -3,7 +3,10 @@
 
 #[allow(clippy::module_inception)] // the brief's layout: app/app.rs holds App
 mod app;
+pub mod sidebar;
+pub mod vault;
 pub mod welcome;
+pub mod window;
 
-#[allow(unused_imports)] // Task 7 names `App`
+#[allow(unused_imports)] // later tasks name `App`
 pub use app::{App, run, with_app};
```

Apply to `crates/burrow/src/style.css`:
```diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index 1cf0363..b205ffb 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -57,3 +57,12 @@ label.welcome-description {
   font-size: 15px;
   color: alpha(@window_fg_color, 0.7);
 }
+
+/* The key caps in the empty state's "or press Ctrl + N" hint (E5). */
+label.keycap {
+  background-color: alpha(@window_fg_color, 0.08);
+  border-radius: 6px;
+  padding: 2px 6px;
+  font-size: 12px;
+  font-weight: 600;
+}
```

Apply to `po/POTFILES`:
```diff
diff --git a/po/POTFILES b/po/POTFILES
index a941615..15ff475 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -3,3 +3,5 @@ crates/burrow/src/main.rs
 crates/burrow/src/app/mod.rs
 crates/burrow/src/app/app.rs
 crates/burrow/src/app/welcome.rs
+crates/burrow/src/app/window/mod.rs
+crates/burrow/src/app/sidebar.rs
```

- [x] **Step 2: `crates/burrow/src/app/vault.rs`**

`crates/burrow/src/app/vault.rs`:
```rust
//! The vault service (VLT-02, VLT-04, WIN-01): one per open vault, main
//! thread only, shared by every note window through a cloned handle.
//!
//! It owns the window registry (a `Controller` per `WinId`), which note each
//! window has (WIN-01), and `.burrow/state.json` (recent notes, windows).
//!
//! Borrow discipline (spike findings §1): a method never holds its borrow
//! across a call that can run window code. `launch` runs a component's
//! `init` at once and `present`/`destroy` can emit signals synchronously, so
//! those calls come after the borrow is dropped. Messages to windows are
//! queued, so sending is always safe, and always `.send(..).ok()`: `emit`
//! panics once the window has shut down.

use super::window::{NoteWindow, WinInit, WinMsg};
use burrow_core::vault::state::{self, VaultSettings, VaultState, WindowState};
use burrow_core::vault::{self, Entry, EntryKind};
use relm4::adw;
use relm4::gtk::{gio, glib, prelude::*};
use relm4::prelude::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The smallest window Burrow restores (WIN-04's minimum size). A stored
/// size below it (an edited file, a bug) would give an unusable window.
pub const MIN_WINDOW: i32 = 360;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WinId(pub u32);

/// Which window has which note (WIN-01): a note is open in one window only.
#[derive(Default)]
struct Claims(HashMap<WinId, PathBuf>);

impl Claims {
    fn owner(&self, note: &Path) -> Option<WinId> {
        self.0
            .iter()
            .find(|(_, n)| n.as_path() == note)
            .map(|(w, _)| *w)
    }

    fn claim(&mut self, win: WinId, note: &Path) -> Result<(), WinId> {
        match self.owner(note) {
            Some(other) if other != win => Err(other),
            _ => {
                self.0.insert(win, note.to_path_buf());
                Ok(())
            }
        }
    }

    fn release(&mut self, win: WinId) {
        self.0.remove(&win);
    }
}

struct WinEntry {
    ctl: Controller<NoteWindow>,
    /// Kept up to date by the window (`set_window_geometry`): read when the
    /// window has gone, and for the sidebar flag, which only the window knows.
    size: (i32, i32),
    sidebar_shown: bool,
}

struct Inner {
    root: PathBuf,
    /// App-wide settings (GSettings), for the windows to read.
    app_settings: gio::Settings,
    settings: VaultSettings,
    state: VaultState,
    /// The scan at open. The sidebar tree (Task 8) is built from it.
    entries: Vec<Entry>,
    windows: BTreeMap<WinId, WinEntry>,
    claims: Claims,
    next_id: u32,
    /// Set by `close_all`: windows that go from now on are part of the
    /// session `state.json` restores.
    quitting: bool,
    /// Windows that closed while quitting, or the last one to close: their
    /// state goes into `state.json` with the windows still open.
    departed: Vec<(WinId, WindowState)>,
}

#[derive(Clone)]
pub struct Vault(Rc<RefCell<Inner>>);

/// The size to open a stored window at (never below `MIN_WINDOW`).
pub fn restored_size(ws: &WindowState) -> (i32, i32) {
    (ws.width.max(MIN_WINDOW), ws.height.max(MIN_WINDOW))
}

/// A window's size as it is now. GTK keeps the default size current as the
/// user resizes, which is the pattern libadwaita documents for saving it.
fn live_size(w: &adw::ApplicationWindow) -> (i32, i32) {
    w.default_size()
}

impl Vault {
    /// Scan the vault and load `.burrow/`. Starts nothing: no window, no
    /// watcher (Task 11).
    pub fn open(root: PathBuf, settings: gio::Settings) -> io::Result<Vault> {
        let entries = vault::scan(&root)?;
        Ok(Vault(Rc::new(RefCell::new(Inner {
            settings: state::load_settings(&root),
            state: state::load_state(&root),
            root,
            app_settings: settings,
            entries,
            windows: BTreeMap::new(),
            claims: Claims::default(),
            next_id: 1,
            quitting: false,
            departed: Vec::new(),
        }))))
    }

    pub fn root(&self) -> PathBuf {
        self.0.borrow().root.clone()
    }

    pub fn name(&self) -> String {
        self.0
            .borrow()
            .root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// The vault's own preferences (`.burrow/settings.json`).
    #[allow(dead_code)] // read by the settings tasks
    pub fn settings(&self) -> VaultSettings {
        self.0.borrow().settings.clone()
    }

    /// App-wide settings, so a window never needs `with_app` (that is
    /// borrowed while `open_vault` launches the first window).
    pub fn app_settings(&self) -> gio::Settings {
        self.0.borrow().app_settings.clone()
    }

    /// The vault's notes at open, vault-relative, in tree order.
    pub fn notes(&self) -> Vec<PathBuf> {
        self.0
            .borrow()
            .entries
            .iter()
            .filter(|e| matches!(e.kind, EntryKind::Note { .. }))
            .map(|e| e.path.clone())
            .collect()
    }

    /// Whether the vault has any note. Reads `entries`, which the tasks that
    /// watch the vault keep current, so it is not just the open-time scan.
    pub fn has_notes(&self) -> bool {
        self.0
            .borrow()
            .entries
            .iter()
            .any(|e| matches!(e.kind, EntryKind::Note { .. }))
    }

    fn note_exists(&self, rel: &Path) -> bool {
        self.0.borrow().root.join(rel).is_file()
    }

    /// The most recently viewed note that still exists and isn't open in a
    /// window (WIN-01 New Window).
    fn recent_unopened(&self) -> Option<PathBuf> {
        let b = self.0.borrow();
        b.state
            .most_recent_except(&|p| b.claims.owner(p).is_some() || !b.root.join(p).is_file())
            .map(Path::to_path_buf)
    }

    /// VLT-04: the windows of the last session, from `state.json`; or one
    /// window on the most recent note. A vault never viewed has no recent
    /// list, so its first note stands in.
    pub fn restore_windows(&self) {
        let saved = self.0.borrow().state.windows.clone();
        if saved.is_empty() {
            let note = self
                .recent_unopened()
                .or_else(|| self.notes().into_iter().next());
            self.open_window(note, WindowState::default());
            return;
        }
        for ws in saved {
            // A note that's gone, or already restored in another window (a
            // note is open in one window only), leaves the window empty.
            let note = ws
                .note
                .clone()
                .filter(|n| self.note_exists(n) && self.0.borrow().claims.owner(n).is_none());
            self.open_window(note, ws);
        }
    }

    /// WIN-01: a window on `note`, or on the empty state. A note already open
    /// is presented instead of opened twice.
    pub fn new_window(&self, note: Option<PathBuf>) -> WinId {
        if let Some(id) = note
            .as_deref()
            .and_then(|n| self.0.borrow().claims.owner(n))
        {
            self.present(id);
            return id;
        }
        self.open_window(note, WindowState::default())
    }

    /// New Window (Ctrl+Shift+N, WIN-01): on the most recently viewed note
    /// that isn't open, or on the empty state.
    pub fn new_window_on_recent(&self) -> WinId {
        self.new_window(self.recent_unopened())
    }

    fn open_window(&self, note: Option<PathBuf>, ws: WindowState) -> WinId {
        let id = {
            let mut b = self.0.borrow_mut();
            let id = WinId(b.next_id);
            b.next_id += 1;
            id
        };
        let state = WindowState { note, ..ws.clone() };
        let init = WinInit {
            vault: self.clone(),
            id,
            note: state.note.clone(),
            state,
        };
        // No borrow held: `init` runs now and calls back into the vault.
        let ctl = NoteWindow::builder().launch(init).detach();
        let window = ctl.widget().clone();
        relm4::main_application().add_window(&window);
        self.0.borrow_mut().windows.insert(
            id,
            WinEntry {
                ctl,
                size: restored_size(&ws),
                sidebar_shown: ws.sidebar_shown,
            },
        );
        window.present();
        id
    }

    /// WIN-01: the window `win` takes `note`. `Err(owner)` if another window
    /// has it; that window should be presented instead.
    pub fn claim(&self, win: WinId, note: &Path) -> Result<(), WinId> {
        self.0.borrow_mut().claims.claim(win, note)
    }

    /// The window's note is no longer open there.
    pub fn release(&self, win: WinId) {
        self.0.borrow_mut().claims.release(win);
    }

    /// Bring a window to the front.
    pub fn present(&self, win: WinId) {
        let w = self
            .0
            .borrow()
            .windows
            .get(&win)
            .map(|e| e.ctl.widget().clone());
        if let Some(w) = w {
            w.present(); // after the borrow is dropped
        }
    }

    /// Message a window.
    pub fn send(&self, win: WinId, msg: WinMsg) {
        if let Some(e) = self.0.borrow().windows.get(&win) {
            e.ctl.sender().send(msg).ok();
        }
    }

    /// A window tells the vault its size and sidebar flag, for `state.json`.
    pub fn set_window_geometry(&self, win: WinId, size: (i32, i32), sidebar_shown: bool) {
        if let Some(e) = self.0.borrow_mut().windows.get_mut(&win) {
            e.size = size;
            e.sidebar_shown = sidebar_shown;
        }
    }

    /// The window has been destroyed: forget it. Its controller is dropped
    /// from an idle, because this runs inside that component's own `update`.
    pub fn window_closed(&self, win: WinId) {
        let (entry, last) = {
            let mut b = self.0.borrow_mut();
            let note = b.claims.0.get(&win).cloned();
            b.claims.release(win);
            let Some(e) = b.windows.remove(&win) else {
                return;
            };
            let last = b.windows.is_empty();
            if b.quitting || last {
                let ws = WindowState {
                    note,
                    width: e.size.0,
                    height: e.size.1,
                    sidebar_shown: e.sidebar_shown,
                };
                b.departed.push((win, ws));
            }
            (e, last)
        };
        // Quitting writes once, when the last window is gone. Closing one of
        // several writes now, so a crash keeps the others.
        if last || !self.0.borrow().quitting {
            self.save_state();
        }
        glib::idle_add_local_once(move || drop(entry));
    }

    /// Quit or switch vault: every window saves and closes itself (Task 9
    /// adds the save). The state of the whole session goes to `state.json`
    /// when the last one has gone.
    pub fn close_all(&self) {
        let ids: Vec<WinId> = {
            let mut b = self.0.borrow_mut();
            b.quitting = true;
            b.windows.keys().copied().collect()
        };
        for id in ids {
            self.send(id, WinMsg::Close);
        }
    }

    /// A note was shown in a window (the recent list, VLT-04's "most recent
    /// note").
    pub fn note_viewed(&self, note: &Path) {
        self.0.borrow_mut().state.touch_recent(note);
    }

    /// Write `.burrow/state.json` now: the windows open and the ones that
    /// closed during this quit.
    pub fn save_state(&self) {
        // Widgets first, with no borrow held.
        let live: Vec<(WinId, adw::ApplicationWindow)> = self
            .0
            .borrow()
            .windows
            .iter()
            .map(|(id, e)| (*id, e.ctl.widget().clone()))
            .collect();
        let sizes: HashMap<WinId, (i32, i32)> =
            live.iter().map(|(id, w)| (*id, live_size(w))).collect();
        let mut b = self.0.borrow_mut();
        let mut windows: Vec<(WinId, WindowState)> = b
            .windows
            .iter()
            .map(|(id, e)| {
                let size = sizes.get(id).copied().unwrap_or(e.size);
                let ws = WindowState {
                    note: b.claims.0.get(id).cloned(),
                    width: size.0,
                    height: size.1,
                    sidebar_shown: e.sidebar_shown,
                };
                (*id, ws)
            })
            .collect();
        windows.extend(b.departed.iter().cloned());
        windows.sort_by_key(|(id, _)| *id);
        b.state.windows = windows.into_iter().map(|(_, ws)| ws).collect();
        if let Err(e) = state::save_state(&b.root, &b.state) {
            eprintln!(
                "burrow: can't write {}/.burrow/state.json: {e}",
                b.root.display()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault_in(dir: &Path) -> Vault {
        Vault::open(dir.to_path_buf(), crate::settings::in_memory()).unwrap()
    }

    #[test]
    fn claims_are_one_per_note() {
        let mut c = Claims::default();
        let (a, b) = (WinId(1), WinId(2));
        assert_eq!(c.claim(a, Path::new("x.md")), Ok(()));
        // The owner can claim again; another window is told who has it.
        assert_eq!(c.claim(a, Path::new("x.md")), Ok(()));
        assert_eq!(c.claim(b, Path::new("x.md")), Err(a));
        assert_eq!(c.claim(b, Path::new("y.md")), Ok(()));
        // A window holds one note: claiming another gives up the first.
        assert_eq!(c.claim(a, Path::new("z.md")), Ok(()));
        assert_eq!(c.owner(Path::new("x.md")), None);
        c.release(a);
        assert_eq!(c.owner(Path::new("z.md")), None);
        assert_eq!(c.claim(b, Path::new("z.md")), Ok(()));
    }

    #[test]
    fn stored_sizes_are_clamped() {
        let small = WindowState {
            width: 10,
            height: -5,
            ..WindowState::default()
        };
        assert_eq!(restored_size(&small), (360, 360));
        let ok = WindowState {
            width: 1000,
            height: 400,
            ..WindowState::default()
        };
        assert_eq!(restored_size(&ok), (1000, 400));
    }

    #[test]
    fn opens_and_names_a_vault() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("Sub")).unwrap();
        std::fs::write(dir.path().join("Sub/b.md"), "b").unwrap();
        std::fs::write(dir.path().join("a.md"), "a").unwrap();
        std::fs::write(dir.path().join("pic.png"), "x").unwrap();
        let v = vault_in(dir.path());
        assert_eq!(v.root(), dir.path());
        assert_eq!(v.name(), dir.path().file_name().unwrap().to_string_lossy());
        let mut notes = v.notes();
        notes.sort();
        assert_eq!(notes, [PathBuf::from("Sub/b.md"), PathBuf::from("a.md")]);
        assert!(Vault::open(dir.path().join("missing"), crate::settings::in_memory()).is_err());
    }

    #[test]
    fn new_window_note_is_the_latest_viewed_one_that_isnt_open() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["a.md", "b.md", "c.md"] {
            std::fs::write(dir.path().join(n), n).unwrap();
        }
        let v = vault_in(dir.path());
        assert_eq!(v.recent_unopened(), None);
        for n in ["a.md", "b.md", "c.md", "gone.md"] {
            v.note_viewed(Path::new(n));
        }
        // gone.md is newest but missing from disk.
        assert_eq!(v.recent_unopened(), Some(PathBuf::from("c.md")));
        v.claim(WinId(1), Path::new("c.md")).unwrap();
        assert_eq!(v.recent_unopened(), Some(PathBuf::from("b.md")));
        v.claim(WinId(2), Path::new("b.md")).unwrap();
        v.claim(WinId(3), Path::new("a.md")).unwrap();
        assert_eq!(v.recent_unopened(), None);
        v.release(WinId(1));
        assert_eq!(v.recent_unopened(), Some(PathBuf::from("c.md")));
    }

    #[test]
    fn state_json_holds_open_and_departed_windows_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        v.note_viewed(Path::new("a.md"));
        {
            let mut b = v.0.borrow_mut();
            let ws = |n: &str, w| WindowState {
                note: Some(PathBuf::from(n)),
                width: w,
                height: 500,
                sidebar_shown: w != 700,
            };
            b.departed.push((WinId(2), ws("b.md", 700)));
            b.departed.push((WinId(1), ws("a.md", 900)));
        }
        v.save_state();
        let s = state::load_state(dir.path());
        assert_eq!(s.windows.len(), 2);
        assert_eq!(s.windows[0].note, Some(PathBuf::from("a.md")));
        assert_eq!(s.windows[1].width, 700);
        assert!(!s.windows[1].sidebar_shown);
        assert_eq!(s.recent, [PathBuf::from("a.md")]);
    }
}
```

Run `cargo test -p burrow app::vault`: expect 5 passing tests.

- [x] **Step 3: `crates/burrow/src/app/sidebar.rs`**

`crates/burrow/src/app/sidebar.rs`:
```rust
//! The sidebar's events and, until Task 8's tree replaces it, a flat list of
//! the vault's notes so the window has something to click (NAV-01).

use crate::i18n::gettext;
use relm4::gtk;
use relm4::gtk::prelude::*;
use std::path::{Path, PathBuf};

/// What the sidebar asks its window to do. Task 8's tree sends the rest.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarEvent {
    Open(PathBuf),
    OpenInNewWindow(PathBuf),
    Rename(PathBuf),
    ExpandedChanged,
}

/// Stand-in sidebar: one row per note, by name. Task 8 replaces it with the
/// tree.
pub struct StubSidebar {
    scroller: gtk::ScrolledWindow,
    list: gtk::ListBox,
}

impl StubSidebar {
    pub fn new(notes: &[PathBuf], on_event: impl Fn(SidebarEvent) + 'static) -> Self {
        let list = gtk::ListBox::builder()
            .css_classes(["navigation-sidebar"])
            .build();
        for rel in notes {
            let name = rel
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let label = gtk::Label::builder()
                .label(name)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let row = gtk::ListBoxRow::builder().child(&label).build();
            // The row remembers its note in its widget name.
            row.set_widget_name(&rel.to_string_lossy());
            list.append(&row);
        }
        list.connect_row_activated(move |_, row| {
            on_event(SidebarEvent::Open(PathBuf::from(
                row.widget_name().as_str(),
            )));
        });
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        if notes.is_empty() {
            // E5's sidebar.
            page.append(
                &gtk::Label::builder()
                    .label(gettext("No notes yet"))
                    .css_classes(["dim-label"])
                    .margin_top(24)
                    .build(),
            );
        }
        page.append(&list);
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&page)
            .build();
        StubSidebar { scroller, list }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.scroller.upcast_ref()
    }

    /// Highlight `note`'s row, or none.
    pub fn select(&self, note: Option<&Path>) {
        let mut child = self.list.first_child();
        while let Some(row) = child {
            if let Some(row) = row.downcast_ref::<gtk::ListBoxRow>()
                && note.is_some_and(|n| row.widget_name().as_str() == n.to_string_lossy())
            {
                self.list.select_row(Some(row));
                return;
            }
            child = row.next_sibling();
        }
        self.list.unselect_all();
    }
}
```

- [x] **Step 4: `crates/burrow/src/app/window/mod.rs`**

`crates/burrow/src/app/window/mod.rs`:
```rust
//! A note window (WIN-01, WIN-02, WIN-03, WIN-05): the sidebar, the header
//! bar with its folder breadcrumb and the main menu, and one note, or the
//! empty state.
//!
//! Until Task 8 the sidebar is a flat stand-in, and until Task 9 the note is
//! the developer editor: it loads the file and never saves.

use super::sidebar::{SidebarEvent, StubSidebar};
use super::vault::{Vault, WinId, restored_size};
use crate::editor::LiveEditor;
use crate::i18n::{gettext, gettext_f};
use crate::note_header::NoteHeader;
use burrow_core::vault::state::WindowState;
use relm4::adw::prelude::*;
use relm4::gtk::{gio, glib};
use relm4::prelude::*;
use relm4::{adw, gtk};
use std::path::{Path, PathBuf};

/// NAV-01: the sidebar is 272 px wide.
const SIDEBAR_WIDTH: f64 = 272.0;

pub struct WinInit {
    pub vault: Vault,
    pub id: WinId,
    pub note: Option<PathBuf>,
    pub state: WindowState,
}

/// What a window can be asked to do. Variants marked with a task are sent
/// from code that task adds.
#[allow(dead_code)] // the later tasks construct the rest
#[derive(Debug)]
pub enum WinMsg {
    /// Show this note here.
    Open(PathBuf),
    OpenInNewWindow(PathBuf),
    /// Task 10: New Note (Ctrl+N).
    NewNote,
    /// The vault saw this window's note renamed or moved (Task 11).
    Renamed(PathBuf),
    /// Task 11: the note changed on disk, or was deleted.
    ChangedOnDisk,
    DeletedOnDisk,
    Sidebar(SidebarEvent),
    /// NAV-07: Alt+Left and Alt+Right.
    Back,
    Forward,
    /// F9.
    ToggleSidebar,
    /// Ctrl+M (ED-06), for this window only.
    SetRaw(bool),
    /// Task 10: Rename Note… (F2).
    RenameNote,
    /// Task 9: the autosave timer.
    Autosave,
    /// close-request, Ctrl+W, or the vault closing every window.
    Close,
    /// Task 8: the vault's tree changed.
    TreeChanged,
}

/// The note on show: a fresh editor and header per note (M2: reloading a
/// shown editor is slow). Task 9 replaces this with `pane::Pane`.
struct Shown {
    rel: PathBuf,
    // Held so the view and buffer live as long as the note is shown.
    _editor: LiveEditor,
    _header: NoteHeader,
}

pub struct NoteWindow {
    id: WinId,
    vault: Vault,
    shown: Option<Shown>,
    sidebar: StubSidebar,
    split: adw::NavigationSplitView,
    content_page: adw::NavigationPage,
    content_toolbar: adw::ToolbarView,
    content_header: adw::HeaderBar,
    breadcrumb: gtk::Label,
    sidebar_button: gtk::Button,
    sidebar_shown: bool,
    raw: gio::SimpleAction,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
    closed: bool,
}

/// The note's name: its file name without `.md`.
fn stem(rel: &Path) -> String {
    rel.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// WIN-02: the name of the note's folder, or the vault's for a root note.
fn breadcrumb_for(rel: Option<&Path>, vault_name: &str) -> String {
    rel.and_then(Path::parent)
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| vault_name.to_owned())
}

/// A path for display, with the home folder as `~`.
fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// A key cap in the "or press Ctrl + N" hint (E5).
fn keycap(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .css_classes(["keycap"])
        .build()
}

/// WIN-05, board E5: the empty state of an empty vault. A vault with notes,
/// in a window with none open, gets "No Note Open" and no Ctrl+N hint (Ben,
/// 2026-11-12).
fn empty_page(root: &Path, vault_has_notes: bool) -> adw::StatusPage {
    let path = tilde(root, &glib::home_dir());
    // The path is set in monospace, so the sentence is markup. Markup in a
    // translation is a risk, so only the path (escaped) carries any.
    let description = gettext_f(
        "Notes are plain Markdown files in {path}.",
        &[(
            "path",
            &format!("<tt>{}</tt>", glib::markup_escape_text(&path)),
        )],
    );
    let new_note = gtk::Button::builder()
        .label(gettext("New Note"))
        .action_name("win.new-note")
        .css_classes(["pill", "suggested-action"])
        .halign(gtk::Align::Center)
        .width_request(220)
        .build();
    let hint = gtk::Box::builder()
        .spacing(6)
        .halign(gtk::Align::Center)
        .css_classes(["dim-label"])
        .build();
    hint.append(&gtk::Label::new(Some(&gettext("or press"))));
    hint.append(&keycap(&gettext("Ctrl")));
    hint.append(&gtk::Label::new(Some("+")));
    hint.append(&keycap("N"));
    let below = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .build();
    below.append(&new_note);
    if !vault_has_notes {
        below.append(&hint);
    }
    let page = adw::StatusPage::builder()
        .icon_name("text-x-generic-symbolic")
        .css_classes(["compact"])
        .title(if vault_has_notes {
            gettext("No Note Open")
        } else {
            gettext("No Notes Yet")
        })
        .child(&below)
        .build();
    page.set_description(Some(&if vault_has_notes {
        gettext("Choose a note in the sidebar, or create a new one.")
    } else {
        description
    }));
    page
}

/// WIN-03, board D4. Only what milestone 3 builds.
fn main_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    let windows = gio::Menu::new();
    windows.append(Some(&gettext("New Window")), Some("win.new-window"));
    windows.append(
        Some(&gettext("Show Markdown Syntax")),
        Some("win.show-syntax"),
    );
    menu.append_section(None, &windows);
    let note = gio::Menu::new();
    note.append(Some(&gettext("Rename Note…")), Some("win.rename-note"));
    menu.append_section(None, &note);
    let app = gio::Menu::new();
    app.append(Some(&gettext("About Burrow")), Some("app.about"));
    menu.append_section(None, &app);
    menu
}

impl Component for NoteWindow {
    type Init = WinInit;
    type Input = WinMsg;
    type Output = ();
    type CommandOutput = ();
    type Root = adw::ApplicationWindow;
    type Widgets = ();

    fn init_root() -> Self::Root {
        adw::ApplicationWindow::builder()
            .title(gettext("Burrow"))
            .build()
    }

    fn init(
        init: WinInit,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let (width, height) = restored_size(&init.state);
        root.set_default_size(width, height);
        let vault_name = init.vault.name();

        // The sidebar page (A1): the toggle, the vault name (the switcher,
        // Task 8, takes its place), and the notes.
        let s = sender.clone();
        let sidebar = StubSidebar::new(&init.vault.notes(), move |ev| {
            s.input_sender().send(WinMsg::Sidebar(ev)).ok();
        });
        let toggle = gtk::Button::builder()
            .icon_name("sidebar-show-symbolic")
            .tooltip_text(gettext("Hide Sidebar"))
            .action_name("win.toggle-sidebar")
            .build();
        let side_header = adw::HeaderBar::new();
        side_header.pack_start(&toggle);
        side_header.set_title_widget(Some(
            &gtk::Label::builder()
                .label(&vault_name)
                .css_classes(["heading"])
                .build(),
        ));
        let side_toolbar = adw::ToolbarView::new();
        side_toolbar.add_top_bar(&side_header);
        side_toolbar.set_content(Some(sidebar.widget()));
        let side_page = adw::NavigationPage::builder()
            .title(&vault_name)
            .tag("sidebar")
            .child(&side_toolbar)
            .build();

        // The note page (WIN-02): the breadcrumb at the start, the menu at
        // the end.
        let breadcrumb = gtk::Label::builder()
            .css_classes(["dim-label"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let sidebar_button = gtk::Button::builder()
            .icon_name("sidebar-show-symbolic")
            .tooltip_text(gettext("Show Sidebar"))
            .action_name("win.toggle-sidebar")
            .visible(false)
            .build();
        // A1 and E5 draw the note page's header on the page's own white.
        let content_header = adw::HeaderBar::builder()
            .show_title(false)
            .css_classes(["flat"])
            .build();
        content_header.pack_start(&sidebar_button);
        content_header.pack_start(&breadcrumb);
        content_header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .menu_model(&main_menu())
                .tooltip_text(gettext("Main Menu"))
                .primary(true)
                .build(),
        );
        let content_toolbar = adw::ToolbarView::new();
        content_toolbar.add_css_class("view");
        content_toolbar.add_top_bar(&content_header);
        // AdwNavigationPage wants a title; the note's replaces this.
        let content_page = adw::NavigationPage::builder()
            .title(gettext("Burrow"))
            .tag("content")
            .child(&content_toolbar)
            .build();
        let split = adw::NavigationSplitView::builder()
            .sidebar(&side_page)
            .content(&content_page)
            .min_sidebar_width(SIDEBAR_WIDTH)
            .max_sidebar_width(SIDEBAR_WIDTH)
            .show_content(true)
            .build();
        root.set_content(Some(&split));

        // Window actions. Their accelerators are set once, app-wide
        // (`app::run`).
        let action = |name: &str, msg: fn() -> WinMsg| {
            let act = gio::SimpleAction::new(name, None);
            let s = sender.clone();
            act.connect_activate(move |_, _| {
                s.input_sender().send(msg()).ok();
            });
            root.add_action(&act);
            act
        };
        action("toggle-sidebar", || WinMsg::ToggleSidebar);
        action("back", || WinMsg::Back);
        action("forward", || WinMsg::Forward);
        action("new-note", || WinMsg::NewNote);
        // Task 10 builds rename; until then the menu item is greyed out.
        action("rename-note", || WinMsg::RenameNote).set_enabled(false);
        let new_window = gio::SimpleAction::new("new-window", None);
        let v = init.vault.clone();
        new_window.connect_activate(move |_, _| {
            v.new_window_on_recent();
        });
        root.add_action(&new_window);
        // Ctrl+M is per window; the setting only says what a window starts
        // with (Ben, 2026-11-11).
        let raw = gio::SimpleAction::new_stateful(
            "show-syntax",
            None,
            &init
                .vault
                .app_settings()
                .boolean("show-markdown-syntax")
                .to_variant(),
        );
        let s = sender.clone();
        raw.connect_activate(move |a, _| {
            let on = !a.state().and_then(|v| v.get::<bool>()).unwrap_or(false);
            a.set_state(&on.to_variant());
            s.input_sender().send(WinMsg::SetRaw(on)).ok();
        });
        root.add_action(&raw);
        let s = sender.clone();
        root.connect_close_request(move |_| {
            s.input_sender().send(WinMsg::Close).ok();
            glib::Propagation::Stop
        });

        let mut model = NoteWindow {
            id: init.id,
            vault: init.vault,
            shown: None,
            sidebar,
            split,
            content_page,
            content_toolbar,
            content_header,
            breadcrumb,
            sidebar_button,
            sidebar_shown: true,
            raw,
            back: Vec::new(),
            forward: Vec::new(),
            closed: false,
        };
        if !init.state.sidebar_shown {
            model.set_sidebar_shown(false);
        }
        match init.note {
            Some(rel) if model.show(rel.clone()) => {}
            _ => model.show_empty(),
        }
        ComponentParts { model, widgets: () }
    }

    fn update(&mut self, msg: WinMsg, _sender: ComponentSender<Self>, root: &Self::Root) {
        if self.closed {
            return;
        }
        match msg {
            WinMsg::Open(rel) | WinMsg::Sidebar(SidebarEvent::Open(rel)) => self.open(rel),
            WinMsg::OpenInNewWindow(rel) | WinMsg::Sidebar(SidebarEvent::OpenInNewWindow(rel)) => {
                self.vault.new_window(Some(rel));
            }
            WinMsg::SetRaw(on) => {
                if let Some(s) = &self.shown {
                    s._editor.set_raw(on);
                }
            }
            WinMsg::Renamed(new) => {
                if let Some(s) = &mut self.shown {
                    s.rel = new.clone();
                    s._header.title().set_text(&stem(&new));
                    self.show_names(Some(&new));
                    // The vault's claim table follows the note.
                    self.vault.claim(self.id, &new).ok();
                }
            }
            WinMsg::Back => {
                // Pop only once the note shows: if another window has it,
                // the entry stays.
                if let Some(prev) = self.back.last().cloned() {
                    let cur = self.shown.as_ref().map(|s| s.rel.clone());
                    if self.show(prev) {
                        self.back.pop();
                        self.forward.extend(cur);
                    }
                }
            }
            WinMsg::Forward => {
                if let Some(next) = self.forward.last().cloned() {
                    let cur = self.shown.as_ref().map(|s| s.rel.clone());
                    if self.show(next) {
                        self.forward.pop();
                        self.back.extend(cur);
                    }
                }
            }
            WinMsg::ToggleSidebar => self.set_sidebar_shown(!self.sidebar_shown),
            WinMsg::Close => {
                // Task 9 saves the note here (FILE-02), and a failed save
                // keeps the window open (FILE-04).
                self.closed = true;
                self.vault
                    .set_window_geometry(self.id, root.default_size(), self.sidebar_shown);
                root.destroy();
                self.vault.window_closed(self.id);
            }
            // Handled by the tasks that send them.
            WinMsg::NewNote
            | WinMsg::RenameNote
            | WinMsg::ChangedOnDisk
            | WinMsg::DeletedOnDisk
            | WinMsg::Autosave
            | WinMsg::TreeChanged
            | WinMsg::Sidebar(SidebarEvent::Rename(_) | SidebarEvent::ExpandedChanged) => {}
        }
    }
}

impl NoteWindow {
    /// Open `rel` in this window, as a step in its history (NAV-07).
    fn open(&mut self, rel: PathBuf) {
        if self.shown.as_ref().is_some_and(|s| s.rel == rel) {
            return;
        }
        let cur = self.shown.as_ref().map(|s| s.rel.clone());
        if self.show(rel) {
            self.back.extend(cur);
            self.forward.clear();
        }
    }

    /// Show `rel` in a fresh editor. False if another window has the note
    /// (WIN-01): that window comes to the front and this one stays as it was.
    fn show(&mut self, rel: PathBuf) -> bool {
        if let Err(owner) = self.vault.claim(self.id, &rel) {
            self.vault.present(owner);
            self.sidebar
                .select(self.shown.as_ref().map(|s| s.rel.as_path()));
            return false;
        }
        // Dev editor: load-only. Invalid UTF-8 is Task 9's (read-only).
        let full = self.vault.root().join(&rel);
        let text = match std::fs::read(&full) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) => {
                eprintln!("burrow: can't read {}: {e}", full.display());
                String::new()
            }
        };
        let editor = LiveEditor::new(full.parent().map(PathBuf::from).unwrap_or_default());
        editor.load(&text);
        let on = self
            .raw
            .state()
            .and_then(|v| v.get::<bool>())
            .unwrap_or(false);
        if on {
            editor.set_raw(true);
        }
        let view = editor.view().clone();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .child(&view)
            .build();
        let header = NoteHeader::new(&scroller, &view);
        header.title().set_text(&stem(&rel));
        self.content_toolbar.set_content(Some(header.widget()));
        self.vault.note_viewed(&rel);
        self.show_names(Some(&rel));
        self.sidebar.select(Some(&rel));
        view.grab_focus();
        // The previous note's editor drops here.
        self.shown = Some(Shown {
            rel,
            _editor: editor,
            _header: header,
        });
        true
    }

    /// WIN-05: no note, so the empty state.
    fn show_empty(&mut self) {
        self.vault.release(self.id);
        self.shown = None;
        self.content_toolbar.set_content(Some(&empty_page(
            &self.vault.root(),
            self.vault.has_notes(),
        )));
        self.show_names(None);
        self.sidebar.select(None);
    }

    /// The breadcrumb (WIN-02), the page title and the window title.
    fn show_names(&self, rel: Option<&Path>) {
        self.breadcrumb
            .set_label(&breadcrumb_for(rel, &self.vault.name()));
        let title = rel.map(stem).unwrap_or_else(|| gettext("Burrow"));
        self.content_page.set_title(&title);
        if let Some(w) = self.split.root().and_downcast::<gtk::Window>() {
            w.set_title(Some(&title));
        }
    }

    /// F9. NavigationSplitView can't hide its sidebar while it is expanded;
    /// collapsing it and showing the content page does. A back button would
    /// open the sidebar full-width (the narrow layout, WIN-04), so the toggle
    /// stands in for it.
    fn set_sidebar_shown(&mut self, shown: bool) {
        self.sidebar_shown = shown;
        self.split.set_collapsed(!shown);
        self.split.set_show_content(true);
        self.content_header.set_show_back_button(shown);
        self.sidebar_button.set_visible(!shown);
        if let Some(w) = self.split.root().and_downcast::<gtk::Window>() {
            self.vault
                .set_window_geometry(self.id, w.default_size(), shown);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breadcrumb_is_the_folder_or_the_vault() {
        assert_eq!(breadcrumb_for(Some(Path::new("a.md")), "Notes"), "Notes");
        assert_eq!(
            breadcrumb_for(Some(Path::new("Homelab/NAS.md")), "Notes"),
            "Homelab"
        );
        assert_eq!(
            breadcrumb_for(Some(Path::new("Work/2026/q1.md")), "Notes"),
            "2026"
        );
        assert_eq!(breadcrumb_for(None, "Notes"), "Notes");
    }

    #[test]
    fn stems_drop_the_extension() {
        assert_eq!(
            stem(Path::new("Homelab/Home server setup.md")),
            "Home server setup"
        );
        assert_eq!(stem(Path::new("v1.2 plan.MD")), "v1.2 plan");
    }

    #[test]
    fn home_becomes_a_tilde() {
        let home = Path::new("/home/ben");
        assert_eq!(
            tilde(Path::new("/home/ben/Documents/Notes"), home),
            "~/Documents/Notes"
        );
        assert_eq!(tilde(Path::new("/home/ben"), home), "~");
        assert_eq!(tilde(Path::new("/home/bennett/x"), home), "/home/bennett/x");
        assert_eq!(tilde(Path::new("/srv/notes"), home), "/srv/notes");
    }
}
```

- [x] **Step 5: `tools/xvfb/app.sh`**

`tools/xvfb/app.sh`:
```sh
#!/bin/sh
# Run the real app (no arguments, so no developer flag) in the container, drive
# it with xdotool, and screenshot it. Everything it touches is throwaway: a
# fresh HOME and XDG_CONFIG_HOME under /tmp in the container, GSettings on the
# keyfile backend there, and a copy of the vault you name. Never Ben's.
#
# Usage: tools/xvfb/app.sh NAME "ACTION; ACTION; ..." [VAULT-DIR]
#   VAULT-DIR  a folder in the repository checkout to copy as the vault (its
#              .burrow/state.json, if any, is restored). Without it there is
#              no last vault, so the welcome window shows (VLT-03).
# Actions (as drive.sh, plus several windows):
#   click X,Y | rclick X,Y | move X,Y | key KEYS... | type TEXT | wait SECONDS
#   size W,H      resize the current window
#   win N         make window N (1 = oldest) the current one; the others keep
#                 running. Keys and clicks go to the current window.
#   list          print the visible windows (id, title, geometry)
#   shot NAME     whole screen to shots/NAME.png
#   wshot NAME    the current window to shots/NAME.png
#   state         print the vault's .burrow/state.json
#   alive         print how many burrow processes are running
# The app's own output goes to shots/NAME.log. The app keeps running unless
# the actions quit it (key ctrl+q); it is stopped at the end.
. "$(dirname "$0")/common.sh"
NAME=$1; ACTIONS=$2; SRC=${3:-}
up
build
podman exec "$C" sh -c 'pkill -x burrow || true'
H=/tmp/app-$NAME
podman exec -e H="$H" -e SRC="$SRC" "$C" sh -c '
set -e
rm -rf "$H"; mkdir -p "$H/config/glib-2.0/settings" "$H/config/gtk-4.0"
printf "[Settings]\ngtk-decoration-layout=:close\n" > "$H/config/gtk-4.0/settings.ini"
if [ -n "$SRC" ]; then
  # The vault keeps its folder name: it is the name on screen.
  V="$H/$(basename "$SRC")"
  cp -r "/src/$SRC" "$V"
  printf "[tech/benpaulsen/Burrow]\nlast-vault=%s\n" "'"'"'$V'"'"'" > "$H/config/glib-2.0/settings/keyfile"
fi'
podman exec -d "$C" sh -c "cd /src && $RUN_ENV HOME=$H XDG_CONFIG_HOME=$H/config XDG_DATA_HOME=$H/data GSETTINGS_BACKEND=keyfile dbus-run-session -- ./target-container/debug/burrow > /src/shots/$NAME.log 2>&1"
podman exec -e ACTIONS="$ACTIONS" -e NAME="$NAME" -e H="$H" "$C" sh -c '
export DISPLAY=:99
timeout 40 sh -c "until xdotool search --onlyvisible --pid \$(pgrep -xo burrow) >/dev/null 2>&1; do sleep 0.2; done" || { echo "no window" >&2; cat /src/shots/$NAME.log >&2; exit 1; }
timeout 1.5 tail -f /dev/null || true
wins() { xdotool search --onlyvisible --pid "$(pgrep -xo burrow)" 2>/dev/null | sort -n; }
W=$(wins | head -1)
echo "$ACTIONS" | tr ";" "\n" | while read -r verb rest; do
  case "$verb" in
    click) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 1 ;;
    rclick) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 3 ;;
    move) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" ;;
    type) xdotool windowfocus --sync "$W"; xdotool type --delay 40 "$rest" ;;
    key) xdotool windowfocus --sync "$W"; xdotool key --delay 40 $rest ;;
    size) xdotool windowsize "$W" "${rest%,*}" "${rest#*,}" ;;
    win) W=$(wins | sed -n "${rest}p"); [ -n "$W" ] || { echo "no window $rest" >&2; exit 1; } ;;
    list) for w in $(wins); do echo "window $w: $(xdotool getwindowname $w) $(xdotool getwindowgeometry $w | tr "\n" " ")"; done ;;
    shot) timeout 10 import -window root "/src/shots/$rest.png" ;;
    wshot) timeout 10 import -window "$W" "/src/shots/$rest.png" ;;
    state) cat "$H"/*/.burrow/state.json ;;
    alive) echo "burrow processes: $(pgrep -xc burrow || true)" ;;
    wait) timeout "$rest" tail -f /dev/null || true ;;
    "") ;;
    *) echo "unknown action $verb" >&2; exit 1 ;;
  esac
  timeout 0.5 tail -f /dev/null || true
done'
podman exec "$C" sh -c 'pkill -x burrow || true'
echo "log: shots/$NAME.log"
```

Make it executable: `chmod +x tools/xvfb/app.sh`.

- [x] **Step 6: `app.rs`**

Apply to `crates/burrow/src/app/app.rs`:
```diff
diff --git a/crates/burrow/src/app/app.rs b/crates/burrow/src/app/app.rs
index 4b60073..d243394 100644
--- a/crates/burrow/src/app/app.rs
+++ b/crates/burrow/src/app/app.rs
@@ -68,6 +68,11 @@ impl App {
     /// go. The new window appears first, so the app never has no window (it
     /// would quit).
     pub fn open_vault(&mut self, root: PathBuf) {
+        // Already open: reopening would replace its live state with a stale
+        // scan and close its windows.
+        if self.vault.as_ref().is_some_and(|v| v.root() == root) {
+            return;
+        }
         let vault = match Vault::open(root.clone(), self.settings.clone()) {
             Ok(v) => v,
             Err(e) => {
@@ -159,7 +164,8 @@ pub fn run() -> gtk::glib::ExitCode {
     // activate: the first launch, and every later `burrow` while this one
     // runs (GApplication forwards it over D-Bus; there is one instance).
     app.connect_activate(|app| {
-        if let Some(w) = app.active_window() {
+        // The first window, not the active one: none may be active yet.
+        if let Some(w) = app.windows().first() {
             w.present();
         } else {
             with_app(|a| a.start());
```

- [x] **Step 7: Checks and container runs**

`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `bash tools/i18n/update-pot.sh` (expect 22 entries). Then, with the vaults made by:
```
cargo run -q -p burrow-core --example test_vault -- target/vaults/test
mkdir -p target/vaults/Notes/Homelab target/vaults/Notes_empty
cp docs/spike/home-server.md "target/vaults/Notes/Homelab/Home server setup.md"
echo "# NAS" > target/vaults/Notes/Homelab/NAS.md; echo Shopping > "target/vaults/Notes/Shopping list.md"
```
- `tools/xvfb/app.sh a1 "wshot a1; key F9; wshot a1-hidden; key F9; click 60,112; wait 1; wshot a1-nas; key ctrl+q; wait 2; alive" target/vaults/Notes`: the sidebar (272 px) lists the notes, "Home server setup" selected, breadcrumb "Homelab"; F9 hides the sidebar and shows the toggle at the header's start; clicking NAS opens it; `alive` prints 0 after Ctrl+Q. Compare A1.
- `tools/xvfb/app.sh e5 "wshot e5; click 932,28; wait 1; shot e5-menu; key Escape" target/vaults/Notes_empty`: E5 (icon, "No Notes Yet", path with `~`, New Note pill, "or press Ctrl + N" key caps, sidebar "No notes yet"); the menu lists New Window, Show Markdown Syntax, Rename Note… (greyed), About Burrow (D4's M3 subset).
- Multi-window: seed `target/vaults/Multi/.burrow/state.json` with `{"recent":["Shopping list.md","Homelab/NAS.md","Homelab/Home server setup.md"]}` and run `tools/xvfb/app.sh multi "list; key ctrl+shift+n; wait 1; key ctrl+shift+n; wait 1; key ctrl+shift+n; wait 1; list" target/vaults/Multi`: windows titled Shopping list, NAS, Home server setup, then Burrow (empty state: every recent note is open).
- Restore: seed `target/vaults/Restore/.burrow/state.json` with four windows (NAS at 10x20 with `"sidebar-shown": false`, Shopping list 700x500, Shopping list again, a missing note) and run `tools/xvfb/app.sh restore "list; size 900,650; wait 1; key ctrl+q; wait 2; state" target/vaults/Restore`: the first window is 393x360 (clamped; 393 is the content's minimum width) with the sidebar hidden, the duplicate and missing notes open empty, and `state` shows the new size 900x650.
- `tools/xvfb/run.sh --fidelity target/fixtures/r1.md`: 0 FAIL.

- [x] **Step 8: Spec**

Add to spec §20 under "Decided while planning milestone 3": a window with no note in a vault that has notes shows "No Note Open" / "Choose a note in the sidebar, or create a new one." with the New Note button and no Ctrl+N hint; E5 is only for a vault with no notes. Verify both pages (shots `nno.png`, `e5b.png`); closing the welcome window alone exits the app.

- [x] **Step 9: Commit** `feat(app): vault service and note windows (WIN-01, WIN-02, WIN-03, WIN-05, VLT-02, VLT-04)`.

---

### Task 8: The sidebar tree and the vault switcher (NAV-01, NAV-03, VLT-05)

**Files:** Modify `crates/burrow/src/app/sidebar.rs` (Task 7's stub becomes the tree), `crates/burrow/src/app/mod.rs`, `crates/burrow/src/app/vault.rs`, `crates/burrow/src/app/window/mod.rs`, `crates/burrow/src/app/app.rs`, `crates/burrow/src/app/welcome.rs`, `crates/burrow/src/settings.rs`, `crates/burrow/src/style.css`, `tools/xvfb/app.sh`, `po/POTFILES`, `po/burrow.pot` (regenerate), spec §20. Create `crates/burrow/src/app/switcher.rs`.

**Interfaces:**
```rust
// crate::app::sidebar
pub struct TreeStore(Rc<..>);            // Clone; main thread only
impl TreeStore {
    pub fn new(entries: &[Entry]) -> TreeStore;                 // folders and notes only
    pub fn root(&self) -> &gio::ListStore;
    pub fn contains(&self, rel: &Path) -> bool;
    pub fn insert(&self, root: &Path, rel: &Path, is_dir: bool); // sorted; a folder is scanned
    pub fn remove(&self, rel: &Path);                            // and its subtree
    pub fn rename(&self, from: &Path, to: &Path);                // same objects, subtree re-prefixed
}
glib::wrapper! { pub struct SidebarItem(...); }  // properties name, path (display strings), is-folder; rel() -> PathBuf
pub enum SidebarEvent { Open(PathBuf), OpenInNewWindow(PathBuf), Rename(PathBuf), ExpandedChanged }
pub struct Sidebar { .. }
impl Sidebar {
    pub fn new(store: &TreeStore, expanded: &BTreeSet<PathBuf>, on_event: impl Fn(SidebarEvent) + 'static) -> Sidebar;
    pub fn widget(&self) -> &gtk::Widget;
    pub fn select(&self, note: Option<&Path>);
    pub fn expanded(&self) -> BTreeSet<PathBuf>;
    pub fn reapply_expanded(&self);                              // G15
    pub fn remap_expanded(&self, from: &Path, to: &Path);        // NEW: call before TreeStore::rename
    pub fn selected_folder(&self) -> Option<PathBuf>;            // NOTE-02
}
// crate::app::switcher
pub fn switcher_button(vault_name: &str, current: &Path, recent: &[PathBuf]) -> gtk::MenuButton;
// crate::app::welcome
pub fn pick_folder(create: bool, on_chosen: impl FnOnce(PathBuf) + 'static, on_error: impl FnOnce(String) + 'static);
// Vault
pub fn tree(&self) -> TreeStore;  pub fn expanded(&self) -> BTreeSet<PathBuf>;  pub fn set_expanded(&self, BTreeSet<PathBuf>);
// App actions: app.switch-vault (s), app.open-folder, app.new-vault, app.show-in-files
// NoteWindow: WinMsg::TreeChanged re-applies expansion and re-selects the open note; WinMsg::RenameNote and SidebarEvent::Rename focus the title.
```

**Verification:** container-verified (shots `s1`, `n1-nested`, `n3-reopened`, `seeded`, `d3b`, `d3c`, `sw-after`, `e5`, `k5-f2-nas-or-whatever`, `k6-w2`, `f2-editor`, `f3-tree-other`; real keys with `tools/xvfb/app.sh`; unit tests, one of them in the container).

**Rulings made here** (also in spec §20): switching vaults closes every old window and opens the new vault's restored windows (the allowed simplification); the vault-wide expanded set is replaced by the window that changed it; F2 and Rename Note… are live (focus the title) from this task.

- [x] **Step 1: Shared folder chooser**

Apply to `crates/burrow/src/app/welcome.rs` (the chooser becomes `pick_folder`, which the switcher also uses):
```diff
diff --git a/crates/burrow/src/app/welcome.rs b/crates/burrow/src/app/welcome.rs
index caf6870..9cd03ec 100644
--- a/crates/burrow/src/app/welcome.rs
+++ b/crates/burrow/src/app/welcome.rs
@@ -40,14 +40,18 @@ fn documents_dir() -> PathBuf {
         .unwrap_or_else(gtk::glib::home_dir)
 }
 
-/// Ask for a folder, then send `Chosen`. A dismissed dialog stays silent;
-/// any other failure says so in the banner.
+/// Ask for a folder and hand it to `on_chosen`. A dismissed dialog stays
+/// silent; any other failure goes to `on_error` with the text to show.
 ///
 /// `create` is the "Create a Vault" flavour: a save dialog that starts in
 /// `~/Documents` suggesting a new `Notes` folder (a folder chooser can't offer
 /// one, and would let Create turn `~/Documents` itself into the vault). The
-/// chosen name is made as a folder.
-fn choose_folder(sender: &ComponentSender<Welcome>, create: bool) {
+/// chosen name is made as a folder. The vault switcher (VLT-05) uses it too.
+pub fn pick_folder(
+    create: bool,
+    on_chosen: impl FnOnce(PathBuf) + 'static,
+    on_error: impl FnOnce(String) + 'static,
+) {
     let dialog = gtk::FileDialog::builder().modal(true).build();
     if create {
         dialog.set_title(&gettext("Create a Vault"));
@@ -58,29 +62,26 @@ fn choose_folder(sender: &ComponentSender<Welcome>, create: bool) {
         dialog.set_title(&gettext("Open Existing Folder…"));
     }
     let window = relm4::main_application().active_window();
-    let s = sender.clone();
     let done = move |r: Result<gtk::gio::File, gtk::glib::Error>| {
         let file = match r {
             Ok(f) => f,
             Err(e) if e.matches(gtk::DialogError::Dismissed) => return,
             Err(e) => {
                 eprintln!("burrow: folder chooser failed: {e}");
-                s.input(WelcomeMsg::Error(gettext(
-                    "Couldn't open the folder chooser.",
-                )));
+                on_error(gettext("Couldn't open the folder chooser."));
                 return;
             }
         };
         let Some(path) = file.path() else { return };
         if create && let Err(e) = std::fs::create_dir_all(&path) {
             eprintln!("burrow: can't create {}: {e}", path.display());
-            s.input(WelcomeMsg::Error(gettext_f(
+            on_error(gettext_f(
                 "Couldn't create the folder at {path}.",
                 &[("path", &path.to_string_lossy())],
-            )));
+            ));
             return;
         }
-        s.input(WelcomeMsg::Chosen(path));
+        on_chosen(path);
     };
     if create {
         dialog.save(window.as_ref(), None::<&gtk::gio::Cancellable>, done);
@@ -89,6 +90,16 @@ fn choose_folder(sender: &ComponentSender<Welcome>, create: bool) {
     }
 }
 
+/// Ask for a folder, then send `Chosen`; failures show in the banner.
+fn choose_folder(sender: &ComponentSender<Welcome>, create: bool) {
+    let (s, e) = (sender.clone(), sender.clone());
+    pick_folder(
+        create,
+        move |p| s.input(WelcomeMsg::Chosen(p)),
+        move |text| e.input(WelcomeMsg::Error(text)),
+    );
+}
+
 impl SimpleComponent for Welcome {
     /// The vault folder that couldn't be found, if the app launched because
     /// of that.
```

- [x] **Step 2: The tree: `sidebar.rs` (replaces the stub)**

Replace `crates/burrow/src/app/sidebar.rs` with:
```rust
//! The sidebar tree (NAV-01, NAV-03).
//!
//! - [`TreeStore`] is the vault's folder tree as nested `gio::ListStore`s of
//!   [`SidebarItem`]s, one store per folder, each kept sorted (folders first,
//!   then natural order). One store is shared by every window of the vault,
//!   so a file that appears is inserted once and every window shows it.
//! - [`Sidebar`] is one window's view of it: a `gtk::ListView` over its own
//!   `gtk::TreeListModel`, so expansion and selection are per window.

use crate::i18n::gettext;
use burrow_core::vault::{self, Entry, EntryKind};
use relm4::gtk::glib::subclass::prelude::*;
use relm4::gtk::prelude::*;
use relm4::gtk::{self, gio, glib};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

mod imp {
    use super::*;

    #[derive(Default, glib::Properties)]
    #[properties(wrapper_type = super::SidebarItem)]
    pub struct SidebarItem {
        /// What the row shows: a note's stem, a folder's name.
        #[property(get, set)]
        pub name: RefCell<String>,
        /// The vault-relative path, for display and bindings. `rel` is the
        /// real one (a file name need not be UTF-8).
        #[property(get, set)]
        pub path: RefCell<String>,
        #[property(get, set, construct_only, name = "is-folder")]
        pub is_folder: std::cell::Cell<bool>,
        pub rel: RefCell<PathBuf>,
        /// A folder's children.
        pub children: RefCell<Option<gio::ListStore>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SidebarItem {
        const NAME: &'static str = "BurrowSidebarItem";
        type Type = super::SidebarItem;
    }

    #[glib::derived_properties]
    impl ObjectImpl for SidebarItem {}
}

glib::wrapper! {
    /// One row of the tree: a folder or a note.
    pub struct SidebarItem(ObjectSubclass<imp::SidebarItem>);
}

/// What a row shows for `rel`: notes drop their `.md`.
fn display_name(rel: &Path, is_dir: bool) -> String {
    let name = if is_dir {
        rel.file_name()
    } else {
        rel.file_stem()
    };
    name.map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl SidebarItem {
    fn new(rel: &Path, is_dir: bool) -> SidebarItem {
        let item: SidebarItem = glib::Object::builder()
            .property("is-folder", is_dir)
            .build();
        item.set_rel(rel);
        if is_dir {
            *item.imp().children.borrow_mut() = Some(gio::ListStore::new::<SidebarItem>());
        }
        item
    }

    /// The vault-relative path.
    pub fn rel(&self) -> PathBuf {
        self.imp().rel.borrow().clone()
    }

    fn set_rel(&self, rel: &Path) {
        *self.imp().rel.borrow_mut() = rel.to_path_buf();
        self.set_name(display_name(rel, self.is_folder()));
        self.set_path(rel.to_string_lossy().into_owned());
    }

    fn children(&self) -> Option<gio::ListStore> {
        self.imp().children.borrow().clone()
    }
}

/// Folders first, then natural order by what the row shows (NAV-01).
fn item_cmp(a: &glib::Object, b: &glib::Object) -> Ordering {
    let (a, b) = (
        a.downcast_ref::<SidebarItem>().expect("sidebar item"),
        b.downcast_ref::<SidebarItem>().expect("sidebar item"),
    );
    b.is_folder()
        .cmp(&a.is_folder())
        .then_with(|| vault::natural_cmp(&a.name(), &b.name()))
        .then_with(|| a.rel().cmp(&b.rel()))
}

struct TreeInner {
    root: gio::ListStore,
    /// Every row by its path, so lookups don't walk the tree.
    index: RefCell<HashMap<PathBuf, SidebarItem>>,
}

/// The vault's tree, shared by every window of the vault (main thread only).
#[derive(Clone)]
pub struct TreeStore(Rc<TreeInner>);

impl TreeStore {
    /// From the vault scan: folders and notes only, whatever their size or
    /// readability (NAV-01).
    pub fn new(entries: &[Entry]) -> TreeStore {
        let tree = TreeStore(Rc::new(TreeInner {
            root: gio::ListStore::new::<SidebarItem>(),
            index: RefCell::new(HashMap::new()),
        }));
        // The scan lists a folder before what is in it.
        for e in entries {
            tree.add_entry(e);
        }
        tree
    }

    fn add_entry(&self, e: &Entry) {
        match e.kind {
            EntryKind::Folder => self.add(&e.path, true),
            EntryKind::Note { .. } => self.add(&e.path, false),
            EntryKind::Image | EntryKind::Other => false,
        };
    }

    /// The root folder's children.
    pub fn root(&self) -> &gio::ListStore {
        &self.0.root
    }

    pub fn contains(&self, rel: &Path) -> bool {
        self.0.index.borrow().contains_key(rel)
    }

    fn item(&self, rel: &Path) -> Option<SidebarItem> {
        self.0.index.borrow().get(rel).cloned()
    }

    /// The store that lists `rel`'s siblings.
    fn store_for(&self, rel: &Path) -> Option<gio::ListStore> {
        match rel.parent().filter(|p| !p.as_os_str().is_empty()) {
            None => Some(self.0.root.clone()),
            Some(dir) => self.item(dir).and_then(|i| i.children()),
        }
    }

    /// Put one row in its folder's store. False if it is there already or
    /// its folder is not.
    fn add(&self, rel: &Path, is_dir: bool) -> bool {
        if self.contains(rel) {
            return false;
        }
        let Some(store) = self.store_for(rel) else {
            return false;
        };
        let item = SidebarItem::new(rel, is_dir);
        self.0
            .index
            .borrow_mut()
            .insert(rel.to_path_buf(), item.clone());
        store.insert_sorted(&item, item_cmp);
        true
    }

    /// A path appeared (the watcher, or Burrow made it). A folder is scanned,
    /// which also picks up files made in it before its watch existed
    /// (watcher gotcha 1). Hidden names and other file types stay out.
    #[allow(dead_code)] // Task 11's watcher
    pub fn insert(&self, root: &Path, rel: &Path, is_dir: bool) {
        let hidden = rel
            .components()
            .any(|c| vault::is_hidden_name(c.as_os_str()));
        if hidden || (!is_dir && !vault::is_note_path(rel)) || !self.add(rel, is_dir) {
            return;
        }
        if is_dir && let Ok(entries) = vault::scan_folder(root, rel) {
            for e in &entries {
                self.add_entry(e);
            }
        }
    }

    /// Forget `rel` and, for a folder, everything in it.
    #[allow(dead_code)] // Task 11's watcher
    pub fn remove(&self, rel: &Path) {
        let Some(item) = self.item(rel) else { return };
        if let Some(store) = self.store_for(rel)
            && let Some(pos) = store.find(&item)
        {
            store.remove(pos);
        }
        self.0.index.borrow_mut().retain(|p, _| !p.starts_with(rel));
    }

    /// `from` is now `to` (a rename or a move). The row keeps its object, and
    /// a folder its children; their paths are rewritten under the new prefix.
    /// The row leaves the model for a moment, so every window's folders under
    /// it collapse (G15): the caller re-applies each sidebar's expansion.
    #[allow(dead_code)] // Tasks 10 and 11
    pub fn rename(&self, from: &Path, to: &Path) {
        if from == to {
            return;
        }
        let Some(item) = self.item(from) else { return };
        // Whatever is at `to` is overwritten.
        self.remove(to);
        if let Some(store) = self.store_for(from)
            && let Some(pos) = store.find(&item)
        {
            store.remove(pos);
        }
        let moved: Vec<(PathBuf, SidebarItem)> = {
            let mut index = self.0.index.borrow_mut();
            let keys: Vec<PathBuf> = index
                .keys()
                .filter(|p| p.starts_with(from))
                .cloned()
                .collect();
            keys.into_iter()
                .filter_map(|k| index.remove(&k).map(|i| (k, i)))
                .collect()
        };
        let Some(store) = self.store_for(to) else {
            return; // the new folder is unknown: the row is gone
        };
        for (old, i) in moved {
            let new = match old.strip_prefix(from) {
                Ok(rest) if rest.as_os_str().is_empty() => to.to_path_buf(),
                Ok(rest) => to.join(rest),
                Err(_) => continue,
            };
            i.set_rel(&new);
            self.0.index.borrow_mut().insert(new, i);
        }
        store.insert_sorted(&item, item_cmp);
    }
}

/// What the tree asks its window to do (NAV-03). Raised only by keys that
/// arrive while the tree has focus, by clicks, and by activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarEvent {
    Open(PathBuf),
    OpenInNewWindow(PathBuf),
    /// F2 with the tree focused: the window opens the note and focuses its
    /// title (Task 10 renames).
    Rename(PathBuf),
    /// A folder opened or closed: the window writes the set through to the
    /// vault.
    ExpandedChanged,
}

type Handler = Rc<dyn Fn(SidebarEvent)>;

fn new_model(store: &TreeStore) -> gtk::TreeListModel {
    gtk::TreeListModel::new(store.root().clone(), false, false, |item| {
        item.downcast_ref::<SidebarItem>()
            .and_then(SidebarItem::children)
            .map(|c| c.upcast::<gio::ListModel>())
    })
}

/// Re-expand every folder in `expanded` that is showing and collapsed, going
/// down into the folders it opens (G15: GTK drops a row's expansion when the
/// row leaves the model, and when its parent collapses).
fn apply_expanded(model: &gtk::TreeListModel, expanded: &BTreeSet<PathBuf>) {
    let mut i = 0;
    while i < model.n_items() {
        if let Some(row) = model.row(i)
            && !row.is_expanded()
            && row.is_expandable()
            && let Some(item) = row_item(&row)
            && expanded.contains(&item.rel())
        {
            row.set_expanded(true);
        }
        i += 1;
    }
}

/// The row showing `rel`, if every folder above it is open.
fn find_row(model: &gtk::TreeListModel, rel: &Path) -> Option<gtk::TreeListRow> {
    (0..model.n_items())
        .filter_map(|i| model.row(i))
        .find(|r| row_item(r).is_some_and(|it| it.rel() == rel))
}

fn row_item(row: &gtk::TreeListRow) -> Option<SidebarItem> {
    row.item().and_downcast::<SidebarItem>()
}

/// What a bound list item holds on to until it is unbound.
struct Bound {
    name: glib::Binding,
    row: glib::WeakRef<gtk::TreeListRow>,
    handler: glib::SignalHandlerId,
}

/// One window's tree.
pub struct Sidebar {
    overlay: gtk::Overlay,
    list: gtk::ListView,
    model: gtk::TreeListModel,
    selection: gtk::SingleSelection,
    store: TreeStore,
    expanded: Rc<RefCell<BTreeSet<PathBuf>>>,
}

impl Sidebar {
    /// A tree over `store`, with `expanded` open. `on_event` is called from
    /// the main loop.
    pub fn new(
        store: &TreeStore,
        expanded: &BTreeSet<PathBuf>,
        on_event: impl Fn(SidebarEvent) + 'static,
    ) -> Sidebar {
        let on_event: Handler = Rc::new(on_event);
        let expanded = Rc::new(RefCell::new(expanded.clone()));
        let model = new_model(store);
        let selection = gtk::SingleSelection::new(Some(model.clone()));
        selection.set_autoselect(false);
        selection.set_can_unselect(true);
        // Built over a full model it starts on the first row.
        selection.set_selected(gtk::INVALID_LIST_POSITION);

        // Folders the user opens or closes go into `expanded`; opening one
        // also re-opens what was open under it. Closing a folder makes GTK
        // close the folders under it too (and tell us), but those stay in
        // the set so they come back with it: a close counts only if the
        // folder is still showing once things have settled.
        let record: Rc<dyn Fn(&gtk::TreeListRow)> = {
            let (model, expanded, on_event) = (model.clone(), expanded.clone(), on_event.clone());
            Rc::new(move |row| {
                let Some(item) = row_item(row) else { return };
                let rel = item.rel();
                if row.is_expanded() {
                    let changed = expanded.borrow_mut().insert(rel);
                    let set = expanded.borrow().clone();
                    apply_expanded(&model, &set);
                    if changed {
                        on_event(SidebarEvent::ExpandedChanged);
                    }
                    return;
                }
                let (model, expanded, on_event) =
                    (model.clone(), expanded.clone(), on_event.clone());
                glib::idle_add_local_once(move || {
                    let showing_closed = find_row(&model, &rel).is_some_and(|r| !r.is_expanded());
                    if showing_closed && expanded.borrow_mut().remove(&rel) {
                        on_event(SidebarEvent::ExpandedChanged);
                    }
                });
            })
        };

        let bound: Rc<RefCell<HashMap<usize, Bound>>> = Rc::default();
        let factory = gtk::SignalListItemFactory::new();
        let on = on_event.clone();
        factory.connect_setup(move |_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().expect("list item");
            let icon = gtk::Image::new();
            let label = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.append(&icon);
            row.append(&label);
            let ex = gtk::TreeExpander::new();
            ex.set_child(Some(&row));
            // Ctrl+click on a note opens it in a new window (WIN-01). The
            // claim keeps the list from selecting and activating it too.
            let click = gtk::GestureClick::new();
            click.set_button(1);
            let (weak, on) = (ex.downgrade(), on.clone());
            click.connect_pressed(move |g, _, _, _| {
                let ctrl = g
                    .current_event_state()
                    .contains(gtk::gdk::ModifierType::CONTROL_MASK);
                let item = weak
                    .upgrade()
                    .and_then(|ex| ex.list_row())
                    .as_ref()
                    .and_then(row_item);
                if ctrl && let Some(item) = item.filter(|i| !i.is_folder()) {
                    g.set_state(gtk::EventSequenceState::Claimed);
                    on(SidebarEvent::OpenInNewWindow(item.rel()));
                }
            });
            ex.add_controller(click);
            li.set_child(Some(&ex));
        });
        let (bound_b, record_b) = (bound.clone(), record.clone());
        factory.connect_bind(move |_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().expect("list item");
            let Some(row) = li.item().and_downcast::<gtk::TreeListRow>() else {
                return;
            };
            let Some(item) = row_item(&row) else { return };
            let ex = li
                .child()
                .and_downcast::<gtk::TreeExpander>()
                .expect("expander");
            ex.set_list_row(Some(&row));
            let content = ex.child().and_downcast::<gtk::Box>().expect("row box");
            let icon = content
                .first_child()
                .and_downcast::<gtk::Image>()
                .expect("icon");
            let label = icon
                .next_sibling()
                .and_downcast::<gtk::Label>()
                .expect("label");
            icon.set_icon_name(Some(if item.is_folder() {
                "folder-symbolic"
            } else {
                "text-x-generic-symbolic"
            }));
            // A rename of the row relabels it in place.
            let name = item
                .bind_property("name", &label, "label")
                .sync_create()
                .build();
            let record = record_b.clone();
            let handler = row.connect_expanded_notify(move |r| record(r));
            bound_b.borrow_mut().insert(
                li.as_ptr() as usize,
                Bound {
                    name,
                    row: row.downgrade(),
                    handler,
                },
            );
        });
        let bound_u = bound.clone();
        factory.connect_unbind(move |_, li| {
            let li = li.downcast_ref::<gtk::ListItem>().expect("list item");
            if let Some(b) = bound_u.borrow_mut().remove(&(li.as_ptr() as usize)) {
                b.name.unbind();
                if let Some(row) = b.row.upgrade() {
                    row.disconnect(b.handler);
                }
            }
            if let Some(ex) = li.child().and_downcast::<gtk::TreeExpander>() {
                ex.set_list_row(None);
            }
        });

        let list = gtk::ListView::new(Some(selection.clone()), Some(factory));
        list.add_css_class("navigation-sidebar");
        list.set_single_click_activate(true);
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&list)
            .build();

        // Enter and a click: GTK's "activate". A folder toggles, a note opens.
        let (m, on) = (model.clone(), on_event.clone());
        list.connect_activate(move |_, pos| {
            let Some(row) = m.row(pos) else { return };
            let Some(item) = row_item(&row) else { return };
            if item.is_folder() {
                row.set_expanded(!row.is_expanded());
            } else {
                on(SidebarEvent::Open(item.rel()));
            }
        });

        // Shift+Enter and F2 go through a key controller on the list, so they
        // only count while the tree has focus (NAV-03). It runs in the
        // capture phase: the list's own Enter binding (activate) would see
        // Shift+Enter first otherwise. Delete is M4's and stays unbound.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let (m, sel, on) = (model.clone(), selection.clone(), on_event.clone());
        keys.connect_key_pressed(move |_, key, _, mods| {
            use gtk::gdk::{Key, ModifierType};
            let mods = mods & gtk::accelerator_get_default_mod_mask();
            let item = m
                .row(sel.selected())
                .as_ref()
                .and_then(row_item)
                .filter(|i| !i.is_folder());
            let Some(rel) = item.map(|i| i.rel()) else {
                return glib::Propagation::Proceed;
            };
            let ev = match (key, mods) {
                (Key::Return | Key::KP_Enter | Key::ISO_Enter, ModifierType::SHIFT_MASK) => {
                    SidebarEvent::OpenInNewWindow(rel)
                }
                (Key::F2, m) if m.is_empty() => SidebarEvent::Rename(rel),
                _ => return glib::Propagation::Proceed,
            };
            on(ev);
            glib::Propagation::Stop
        });
        list.add_controller(keys);

        // E5: an empty tree says so.
        let empty = gtk::Label::builder()
            .label(gettext("No notes yet"))
            .css_classes(["dim-label"])
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .margin_top(23)
            .can_target(false)
            .visible(store.root().n_items() == 0)
            .build();
        let overlay = gtk::Overlay::builder().child(&scroller).build();
        overlay.add_overlay(&empty);
        let weak = empty.downgrade();
        let root = store.root().clone();
        let id = root.connect_items_changed(move |s, _, _, _| {
            if let Some(l) = weak.upgrade() {
                l.set_visible(s.n_items() == 0);
            }
        });
        // The store outlives the window: leave it alone once this goes.
        let id = RefCell::new(Some(id));
        overlay.connect_destroy(move |_| {
            if let Some(id) = id.take() {
                root.disconnect(id);
            }
        });

        let sidebar = Sidebar {
            overlay,
            list,
            model,
            selection,
            store: store.clone(),
            expanded,
        };
        sidebar.reapply_expanded();
        sidebar
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.overlay.upcast_ref()
    }

    /// Open `dir` and the folders above it.
    fn expand_to(&self, dir: &Path) {
        let mut acc = PathBuf::new();
        for comp in dir.components() {
            acc.push(comp);
            let Some(row) = find_row(&self.model, &acc) else {
                return;
            };
            if !row.is_expanded() {
                row.set_expanded(true);
            }
        }
    }

    /// Select `note` (expanding its folders and scrolling to it), or clear
    /// the selection. Selecting never opens anything.
    pub fn select(&self, note: Option<&Path>) {
        let Some(note) = note else {
            self.selection.set_selected(gtk::INVALID_LIST_POSITION);
            return;
        };
        if let Some(dir) = note.parent() {
            self.expand_to(dir);
        }
        let Some(pos) = find_row(&self.model, note).map(|r| r.position()) else {
            self.selection.set_selected(gtk::INVALID_LIST_POSITION);
            return;
        };
        self.selection.set_selected(pos);
        self.list
            .scroll_to(pos, gtk::ListScrollFlags::NONE, None::<gtk::ScrollInfo>);
    }

    /// The open folders, for `state.json` (folders that are gone left out).
    pub fn expanded(&self) -> BTreeSet<PathBuf> {
        self.expanded
            .borrow()
            .iter()
            .filter(|p| self.store.contains(p))
            .cloned()
            .collect()
    }

    /// After a structural change (a rename, a move, a folder that appeared):
    /// open the folders that should be open again (G15).
    pub fn reapply_expanded(&self) {
        let set = self.expanded.borrow().clone();
        apply_expanded(&self.model, &set);
    }

    /// `from` is being renamed to `to`: its open folders follow. Call before
    /// `TreeStore::rename`, then `reapply_expanded` after it.
    #[allow(dead_code)] // Task 10 and 11 rename and move
    pub fn remap_expanded(&self, from: &Path, to: &Path) {
        let mut set = self.expanded.borrow_mut();
        let moved: Vec<PathBuf> = set
            .iter()
            .filter(|p| p.starts_with(from))
            .cloned()
            .collect();
        for p in moved {
            set.remove(&p);
            if let Ok(rest) = p.strip_prefix(from) {
                set.insert(to.join(rest));
            }
        }
    }

    /// NOTE-02: the folder new notes go in: the selected folder, or the
    /// selected note's folder. None at the vault root or with no selection.
    #[allow(dead_code)] // Task 10's New Note
    pub fn selected_folder(&self) -> Option<PathBuf> {
        let item = self
            .model
            .row(self.selection.selected())
            .as_ref()
            .and_then(row_item)?;
        let rel = item.rel();
        if item.is_folder() {
            Some(rel)
        } else {
            rel.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_path_buf)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, kind: EntryKind) -> Entry {
        Entry {
            path: PathBuf::from(path),
            kind,
            symlink: false,
        }
    }

    fn note(path: &str) -> Entry {
        entry(path, EntryKind::Note { large: false })
    }

    fn dir(path: &str) -> Entry {
        entry(path, EntryKind::Folder)
    }

    /// The names of a store's rows, in order.
    fn names(store: &gio::ListStore) -> Vec<String> {
        (0..store.n_items())
            .map(|i| store.item(i).and_downcast::<SidebarItem>().unwrap().name())
            .collect()
    }

    fn children_of(t: &TreeStore, rel: &str) -> gio::ListStore {
        t.item(Path::new(rel)).unwrap().children().unwrap()
    }

    fn sample() -> TreeStore {
        TreeStore::new(&[
            dir("Journal"),
            note("Journal/Day 10.md"),
            note("Journal/Day 2.md"),
            dir("Homelab"),
            note("Homelab/NAS.md"),
            note("Zed.md"),
            note("apple.md"),
            entry("pic.png", EntryKind::Image),
            entry("data.bin", EntryKind::Other),
            note("Big.md"),
        ])
    }

    #[test]
    fn folders_first_then_notes_naturally_by_stem() {
        let t = sample();
        assert_eq!(
            names(t.root()),
            ["Homelab", "Journal", "apple", "Big", "Zed"]
        );
        assert_eq!(names(&children_of(&t, "Journal")), ["Day 2", "Day 10"]);
        assert!(!t.contains(Path::new("pic.png")));
        assert!(t.contains(Path::new("Homelab/NAS.md")));
    }

    #[test]
    fn a_large_note_is_listed() {
        let t = TreeStore::new(&[entry("huge.md", EntryKind::Note { large: true })]);
        assert_eq!(names(t.root()), ["huge"]);
    }

    #[test]
    fn insert_sorts_in_and_a_folder_is_scanned() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir_all(root.join("New/Deep")).unwrap();
        std::fs::write(root.join("New/a.md"), "").unwrap();
        std::fs::write(root.join("New/Deep/b.md"), "").unwrap();
        std::fs::write(root.join("New/pic.png"), "").unwrap();
        std::fs::write(root.join("New/.hidden.md"), "").unwrap();
        let t = sample();
        t.insert(root, Path::new("New"), true);
        assert_eq!(names(t.root())[..3], ["Homelab", "Journal", "New"]);
        assert!(t.contains(Path::new("New/Deep/b.md")));
        assert_eq!(names(&children_of(&t, "New")), ["Deep", "a"]);
        // Again: nothing doubles. Hidden and non-notes stay out.
        t.insert(root, Path::new("New"), true);
        t.insert(root, Path::new("Zed.md"), false);
        t.insert(root, Path::new("x.png"), false);
        t.insert(root, Path::new(".trash/x.md"), false);
        assert_eq!(t.root().n_items(), 6);
        assert!(!t.contains(Path::new("New/pic.png")));
        assert!(!t.contains(Path::new("New/.hidden.md")));
        // A note whose folder is unknown is dropped.
        t.insert(root, Path::new("Nowhere/x.md"), false);
        assert!(!t.contains(Path::new("Nowhere/x.md")));
    }

    #[test]
    fn remove_takes_a_folders_subtree() {
        let t = sample();
        t.remove(Path::new("Journal"));
        assert_eq!(names(t.root()), ["Homelab", "apple", "Big", "Zed"]);
        assert!(!t.contains(Path::new("Journal/Day 2.md")));
        t.remove(Path::new("nothing.md")); // fine
        t.remove(Path::new("Zed.md"));
        assert_eq!(t.root().n_items(), 3);
    }

    #[test]
    fn rename_moves_a_row_and_its_subtree() {
        let t = sample();
        let journal = t.item(Path::new("Journal")).unwrap();
        t.rename(Path::new("Journal"), Path::new("Homelab/Diary"));
        // Same object, new place, children re-prefixed.
        assert_eq!(t.item(Path::new("Homelab/Diary")), Some(journal.clone()));
        assert_eq!(journal.name(), "Diary");
        assert_eq!(journal.path(), "Homelab/Diary");
        assert!(!t.contains(Path::new("Journal")));
        assert!(t.contains(Path::new("Homelab/Diary/Day 2.md")));
        assert_eq!(names(&children_of(&t, "Homelab")), ["Diary", "NAS"]);
        // A note renamed in place re-sorts and relabels.
        t.rename(Path::new("Zed.md"), Path::new("Aardvark.md"));
        assert_eq!(names(t.root()), ["Homelab", "Aardvark", "apple", "Big"]);
        // Onto an existing name: the old row goes.
        t.rename(Path::new("Big.md"), Path::new("apple.md"));
        assert_eq!(names(t.root()), ["Homelab", "Aardvark", "apple"]);
        // An unknown source changes nothing.
        t.rename(Path::new("nope.md"), Path::new("x.md"));
        assert!(!t.contains(Path::new("x.md")));
    }

    /// `TreeListModel` needs GTK initialised, so these run only where there
    /// is a display (the Xvfb container, `tools/xvfb/`); both in one test,
    /// since GTK can be initialised on one thread only.
    #[test]
    fn expansion_survives_moves_and_collapses() {
        if gtk::init().is_err() {
            eprintln!("no display: skipped");
            return;
        }
        reapply_restores_expansion_lost_to_a_move();
        nested_folders_reopen_with_their_parent();
    }

    fn reapply_restores_expansion_lost_to_a_move() {
        let t = sample();
        let model = new_model(&t);
        let open: BTreeSet<PathBuf> = ["Journal".into(), "Homelab".into()].into();
        apply_expanded(&model, &open);
        // Homelab, NAS, Journal, Day 2, Day 10, apple, Big, Zed
        assert_eq!(model.n_items(), 8);
        // Moving Journal collapses it (G15)...
        t.rename(Path::new("Journal"), Path::new("Log"));
        assert_eq!(model.n_items(), 6);
        // ...and the window's set, remapped, opens it again.
        let open: BTreeSet<PathBuf> = ["Log".into(), "Homelab".into()].into();
        apply_expanded(&model, &open);
        assert_eq!(model.n_items(), 8);
    }

    fn nested_folders_reopen_with_their_parent() {
        let t = TreeStore::new(&[dir("A"), dir("A/B"), note("A/B/n.md"), note("A/m.md")]);
        let model = new_model(&t);
        let open: BTreeSet<PathBuf> = ["A".into(), "A/B".into()].into();
        apply_expanded(&model, &open);
        assert_eq!(model.n_items(), 4); // A, B, n, m
        model.row(0).unwrap().set_expanded(false);
        assert_eq!(model.n_items(), 1);
        model.row(0).unwrap().set_expanded(true);
        // GTK forgot B's expansion; the set brings it back.
        assert_eq!(model.n_items(), 3);
        apply_expanded(&model, &open);
        assert_eq!(model.n_items(), 4);
    }
}
```
The tests run with `cargo test -p burrow sidebar`; `expansion_survives_moves_and_collapses` needs a display, so on a host without one it prints "no display: skipped". Run it in the container (any `tools/xvfb/` script brings it up; use your own `BURROW_XVFB_CONTAINER`): `podman exec $BURROW_XVFB_CONTAINER sh -c 'cd /src && DISPLAY=:99 GDK_BACKEND=x11 cargo test -q -p burrow expansion_survives'` prints `1 passed`.

- [x] **Step 3: The switcher: `switcher.rs`**

Create `crates/burrow/src/app/switcher.rs`:
```rust
//! The vault switcher (VLT-05, board D3): the vault's name in the sidebar
//! header, opening a popover of recent vaults and the vault actions.
//!
//! The rows activate app actions (`app::run` defines them):
//! `app.switch-vault` (the path as a string), `app.open-folder`,
//! `app.new-vault` and `app.show-in-files`.

use super::window::tilde;
use crate::i18n::gettext;
use relm4::gtk;
use relm4::gtk::glib;
use relm4::gtk::prelude::*;
use std::path::{Path, PathBuf};

/// A vault's name: its folder's.
fn vault_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// The vaults the popover lists: the recent ones that still exist, in
/// order, each once, and the current one even if it is not among them.
fn listed(current: &Path, recent: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in recent {
        if (p == current || p.is_dir()) && !out.contains(p) {
            out.push(p.clone());
        }
    }
    if !out.iter().any(|o| o == current) {
        out.insert(0, current.to_path_buf());
    }
    out
}

fn menu_row(action: &str, target: Option<&str>) -> gtk::Button {
    let b = gtk::Button::builder()
        .action_name(action)
        .css_classes(["flat"])
        .build();
    if let Some(t) = target {
        b.set_action_target_value(Some(&t.to_variant()));
    }
    b
}

/// A plain action row ("Open Folder as Vault…").
fn action_row(label: &str, action: &str, popover: &gtk::Popover) -> gtk::Button {
    let b = menu_row(action, None);
    b.set_child(Some(
        &gtk::Label::builder()
            .label(label)
            .xalign(0.0)
            .css_classes(["vault-action"])
            .build(),
    ));
    let p = popover.clone();
    b.connect_clicked(move |_| p.popdown());
    b
}

/// A vault row: name over path, with a check on the current one.
fn vault_row(path: &Path, current: bool, home: &Path, popover: &gtk::Popover) -> gtk::Button {
    let b = menu_row("app.switch-vault", Some(&path.to_string_lossy()));
    let text = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .hexpand(true)
        .build();
    text.append(
        &gtk::Label::builder()
            .label(vault_name(path))
            .xalign(0.0)
            .css_classes(["heading"])
            .build(),
    );
    text.append(
        &gtk::Label::builder()
            .label(tilde(path, home))
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .css_classes(["caption", "dim-label"])
            .build(),
    );
    let row = gtk::Box::builder().spacing(12).build();
    row.append(&text);
    row.append(
        &gtk::Image::builder()
            .icon_name("object-select-symbolic")
            .valign(gtk::Align::Center)
            .opacity(if current { 1.0 } else { 0.0 })
            .build(),
    );
    b.set_child(Some(&row));
    let p = popover.clone();
    b.connect_clicked(move |_| p.popdown());
    b
}

/// The button that sits where the sidebar header's title would (D3).
pub fn switcher_button(vault_name_: &str, current: &Path, recent: &[PathBuf]) -> gtk::MenuButton {
    let popover = gtk::Popover::builder().css_classes(["menu"]).build();
    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .width_request(300)
        .margin_start(6)
        .margin_end(6)
        .margin_top(6)
        .margin_bottom(6)
        .build();
    body.append(
        &gtk::Label::builder()
            .label(gettext("Vaults"))
            .xalign(0.0)
            .margin_start(12)
            .margin_top(6)
            .margin_bottom(4)
            .css_classes(["caption-heading", "dim-label"])
            .build(),
    );
    let home = glib::home_dir();
    for p in listed(current, recent) {
        body.append(&vault_row(&p, p == current, &home, &popover));
    }
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    body.append(&action_row(
        &gettext("Open Folder as Vault…"),
        "app.open-folder",
        &popover,
    ));
    body.append(&action_row(
        &gettext("New Vault…"),
        "app.new-vault",
        &popover,
    ));
    body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    body.append(&action_row(
        &gettext("Show in Files"),
        "app.show-in-files",
        &popover,
    ));
    popover.set_child(Some(&body));

    let label = gtk::Box::builder().spacing(6).build();
    label.append(
        &gtk::Label::builder()
            .label(vault_name_)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["heading"])
            .build(),
    );
    label.append(&gtk::Image::from_icon_name("pan-down-symbolic"));
    gtk::MenuButton::builder()
        .child(&label)
        .popover(&popover)
        .tooltip_text(gettext("Switch Vault"))
        .css_classes(["flat"])
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_from_the_folder() {
        assert_eq!(vault_name(Path::new("/home/ben/Documents/Notes")), "Notes");
        assert_eq!(vault_name(Path::new("/")), "/");
    }

    #[test]
    fn the_list_is_recent_vaults_that_exist_plus_the_current_one() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let gone = tmp.path().join("gone");
        let recent = [b.clone(), gone.clone(), a.clone(), b.clone()];
        assert_eq!(listed(&a, &recent), [b.clone(), a.clone()]);
        // Not (yet) in the recent list: still shown.
        let other = tmp.path().join("other");
        assert!(listed(&other, &recent).contains(&other));
    }
}
```
Add `pub mod switcher;` after `pub mod sidebar;` in `crates/burrow/src/app/mod.rs`:
```diff
diff --git a/crates/burrow/src/app/mod.rs b/crates/burrow/src/app/mod.rs
index 1ab1cd6..255cae6 100644
--- a/crates/burrow/src/app/mod.rs
+++ b/crates/burrow/src/app/mod.rs
@@ -4,6 +4,7 @@
 #[allow(clippy::module_inception)] // the brief's layout: app/app.rs holds App
 mod app;
 pub mod sidebar;
+pub mod switcher;
 pub mod vault;
 pub mod welcome;
 pub mod window;
```
And drop `#[allow(dead_code)]` from `recent_vaults` in `settings.rs`:
```diff
diff --git a/crates/burrow/src/settings.rs b/crates/burrow/src/settings.rs
index e67755b..370d4a9 100644
--- a/crates/burrow/src/settings.rs
+++ b/crates/burrow/src/settings.rs
@@ -45,7 +45,6 @@ pub fn last_vault(s: &gio::Settings) -> Option<PathBuf> {
 }
 
 /// Vaults, most recently opened first.
-#[allow(dead_code)] // the vault switcher (VLT-05) reads it
 pub fn recent_vaults(s: &gio::Settings) -> Vec<PathBuf> {
     s.strv("recent-vaults")
         .iter()
```
Append to `crates/burrow/src/style.css`:
```diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index b205ffb..ca03904 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -66,3 +66,6 @@ label.keycap {
   font-size: 12px;
   font-weight: 600;
 }
+
+/* The vault switcher's action rows (D3) are plain text, not headings. */
+button.flat > label.vault-action { font-weight: normal; }
```

- [x] **Step 4: The vault owns the tree**

Apply to `crates/burrow/src/app/vault.rs`:
```diff
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index 210e4b5..5d3008d 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -11,6 +11,7 @@
 //! queued, so sending is always safe, and always `.send(..).ok()`: `emit`
 //! panics once the window has shut down.
 
+use super::sidebar::TreeStore;
 use super::window::{NoteWindow, WinInit, WinMsg};
 use burrow_core::vault::state::{self, VaultSettings, VaultState, WindowState};
 use burrow_core::vault::{self, Entry, EntryKind};
@@ -18,7 +19,7 @@ use relm4::adw;
 use relm4::gtk::{gio, glib, prelude::*};
 use relm4::prelude::*;
 use std::cell::RefCell;
-use std::collections::{BTreeMap, HashMap};
+use std::collections::{BTreeMap, BTreeSet, HashMap};
 use std::io;
 use std::path::{Path, PathBuf};
 use std::rc::Rc;
@@ -71,8 +72,10 @@ struct Inner {
     app_settings: gio::Settings,
     settings: VaultSettings,
     state: VaultState,
-    /// The scan at open. The sidebar tree (Task 8) is built from it.
+    /// The scan at open, kept current by the tasks that watch the vault.
     entries: Vec<Entry>,
+    /// The sidebar tree, shared by every window (NAV-01).
+    tree: TreeStore,
     windows: BTreeMap<WinId, WinEntry>,
     claims: Claims,
     next_id: u32,
@@ -103,12 +106,14 @@ impl Vault {
     /// watcher (Task 11).
     pub fn open(root: PathBuf, settings: gio::Settings) -> io::Result<Vault> {
         let entries = vault::scan(&root)?;
+        let tree = TreeStore::new(&entries);
         Ok(Vault(Rc::new(RefCell::new(Inner {
             settings: state::load_settings(&root),
             state: state::load_state(&root),
             root,
             app_settings: settings,
             entries,
+            tree,
             windows: BTreeMap::new(),
             claims: Claims::default(),
             next_id: 1,
@@ -163,6 +168,24 @@ impl Vault {
             .any(|e| matches!(e.kind, EntryKind::Note { .. }))
     }
 
+    /// The sidebar tree, one for the vault: every window's sidebar is a view
+    /// of it.
+    pub fn tree(&self) -> TreeStore {
+        self.0.borrow().tree.clone()
+    }
+
+    /// The folders open in the sidebar (NAV-01): what a new window starts
+    /// with.
+    pub fn expanded(&self) -> BTreeSet<PathBuf> {
+        self.0.borrow().state.expanded.clone()
+    }
+
+    /// A window's sidebar opened or closed a folder: its set is now the
+    /// vault's, and goes to `state.json` with the next save.
+    pub fn set_expanded(&self, expanded: BTreeSet<PathBuf>) {
+        self.0.borrow_mut().state.expanded = expanded;
+    }
+
     fn note_exists(&self, rel: &Path) -> bool {
         self.0.borrow().root.join(rel).is_file()
     }
```

- [x] **Step 5: The window**

Apply to `crates/burrow/src/app/window/mod.rs` (the real sidebar and header, the bubble-phase F2 shortcut (G16), `focus_title`, `TreeChanged`, `ExpandedChanged`, `tilde` made `pub(crate)`):
```diff
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index 8340a5e..e4a133b 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -2,10 +2,11 @@
 //! bar with its folder breadcrumb and the main menu, and one note, or the
 //! empty state.
 //!
-//! Until Task 8 the sidebar is a flat stand-in, and until Task 9 the note is
-//! the developer editor: it loads the file and never saves.
+//! Until Task 9 the note is the developer editor: it loads the file and
+//! never saves.
 
-use super::sidebar::{SidebarEvent, StubSidebar};
+use super::sidebar::{Sidebar, SidebarEvent};
+use super::switcher::switcher_button;
 use super::vault::{Vault, WinId, restored_size};
 use crate::editor::LiveEditor;
 use crate::i18n::{gettext, gettext_f};
@@ -50,13 +51,14 @@ pub enum WinMsg {
     ToggleSidebar,
     /// Ctrl+M (ED-06), for this window only.
     SetRaw(bool),
-    /// Task 10: Rename Note… (F2).
+    /// Rename Note… and F2: the title field takes focus (Task 10 renames).
     RenameNote,
     /// Task 9: the autosave timer.
     Autosave,
     /// close-request, Ctrl+W, or the vault closing every window.
     Close,
-    /// Task 8: the vault's tree changed.
+    /// The vault's tree changed (renamed, moved, a folder appeared): the
+    /// sidebar re-opens its folders and finds the open note again.
     TreeChanged,
 }
 
@@ -73,7 +75,8 @@ pub struct NoteWindow {
     id: WinId,
     vault: Vault,
     shown: Option<Shown>,
-    sidebar: StubSidebar,
+    sidebar: Sidebar,
+    rename: gio::SimpleAction,
     split: adw::NavigationSplitView,
     content_page: adw::NavigationPage,
     content_toolbar: adw::ToolbarView,
@@ -103,7 +106,7 @@ fn breadcrumb_for(rel: Option<&Path>, vault_name: &str) -> String {
 }
 
 /// A path for display, with the home folder as `~`.
-fn tilde(path: &Path, home: &Path) -> String {
+pub(crate) fn tilde(path: &Path, home: &Path) -> String {
     match path.strip_prefix(home) {
         Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
         Ok(rest) => format!("~/{}", rest.display()),
@@ -186,7 +189,9 @@ fn main_menu() -> gio::Menu {
     );
     menu.append_section(None, &windows);
     let note = gio::Menu::new();
-    note.append(Some(&gettext("Rename Note…")), Some("win.rename-note"));
+    let rename = gio::MenuItem::new(Some(&gettext("Rename Note…")), Some("win.rename-note"));
+    rename.set_attribute_value("accel", Some(&"F2".to_variant()));
+    note.append_item(&rename);
     menu.append_section(None, &note);
     let app = gio::Menu::new();
     app.append(Some(&gettext("About Burrow")), Some("app.about"));
@@ -217,10 +222,10 @@ impl Component for NoteWindow {
         root.set_default_size(width, height);
         let vault_name = init.vault.name();
 
-        // The sidebar page (A1): the toggle, the vault name (the switcher,
-        // Task 8, takes its place), and the notes.
+        // The sidebar page (A1): the toggle, the vault switcher (D3) and New
+        // Note, then the tree. The search toggle is M6's.
         let s = sender.clone();
-        let sidebar = StubSidebar::new(&init.vault.notes(), move |ev| {
+        let sidebar = Sidebar::new(&init.vault.tree(), &init.vault.expanded(), move |ev| {
             s.input_sender().send(WinMsg::Sidebar(ev)).ok();
         });
         let toggle = gtk::Button::builder()
@@ -228,14 +233,19 @@ impl Component for NoteWindow {
             .tooltip_text(gettext("Hide Sidebar"))
             .action_name("win.toggle-sidebar")
             .build();
+        let new_note = gtk::Button::builder()
+            .icon_name("document-edit-symbolic")
+            .tooltip_text(gettext("New Note"))
+            .action_name("win.new-note")
+            .build();
         let side_header = adw::HeaderBar::new();
         side_header.pack_start(&toggle);
-        side_header.set_title_widget(Some(
-            &gtk::Label::builder()
-                .label(&vault_name)
-                .css_classes(["heading"])
-                .build(),
-        ));
+        side_header.pack_end(&new_note);
+        side_header.set_title_widget(Some(&switcher_button(
+            &vault_name,
+            &init.vault.root(),
+            &crate::settings::recent_vaults(&init.vault.app_settings()),
+        )));
         let side_toolbar = adw::ToolbarView::new();
         side_toolbar.add_top_bar(&side_header);
         side_toolbar.set_content(Some(sidebar.widget()));
@@ -305,8 +315,20 @@ impl Component for NoteWindow {
         action("back", || WinMsg::Back);
         action("forward", || WinMsg::Forward);
         action("new-note", || WinMsg::NewNote);
-        // Task 10 builds rename; until then the menu item is greyed out.
-        action("rename-note", || WinMsg::RenameNote).set_enabled(false);
+        // On while a note shows.
+        let rename = action("rename-note", || WinMsg::RenameNote);
+        rename.set_enabled(false);
+        // F2 is window-wide, and also the tree's own key (NAV-03), so it is
+        // a bubble-phase shortcut: the focused tree sees it first and
+        // handles it, where an application accelerator would run before it
+        // (§6.1 G16).
+        let f2 = gtk::ShortcutController::new();
+        f2.set_propagation_phase(gtk::PropagationPhase::Bubble);
+        f2.add_shortcut(gtk::Shortcut::new(
+            gtk::ShortcutTrigger::parse_string("F2"),
+            Some(gtk::NamedAction::new("win.rename-note")),
+        ));
+        root.add_controller(f2);
         let new_window = gio::SimpleAction::new("new-window", None);
         let v = init.vault.clone();
         new_window.connect_activate(move |_, _| {
@@ -342,6 +364,7 @@ impl Component for NoteWindow {
             vault: init.vault,
             shown: None,
             sidebar,
+            rename,
             split,
             content_page,
             content_toolbar,
@@ -370,6 +393,21 @@ impl Component for NoteWindow {
         }
         match msg {
             WinMsg::Open(rel) | WinMsg::Sidebar(SidebarEvent::Open(rel)) => self.open(rel),
+            // F2 on a note in the tree: open it (unless it is open), then
+            // the title.
+            WinMsg::Sidebar(SidebarEvent::Rename(rel)) => {
+                self.open(rel);
+                self.focus_title();
+            }
+            WinMsg::RenameNote => self.focus_title(),
+            WinMsg::Sidebar(SidebarEvent::ExpandedChanged) => {
+                self.vault.set_expanded(self.sidebar.expanded());
+            }
+            WinMsg::TreeChanged => {
+                self.sidebar.reapply_expanded();
+                self.sidebar
+                    .select(self.shown.as_ref().map(|s| s.rel.as_path()));
+            }
             WinMsg::OpenInNewWindow(rel) | WinMsg::Sidebar(SidebarEvent::OpenInNewWindow(rel)) => {
                 self.vault.new_window(Some(rel));
             }
@@ -418,13 +456,7 @@ impl Component for NoteWindow {
                 self.vault.window_closed(self.id);
             }
             // Handled by the tasks that send them.
-            WinMsg::NewNote
-            | WinMsg::RenameNote
-            | WinMsg::ChangedOnDisk
-            | WinMsg::DeletedOnDisk
-            | WinMsg::Autosave
-            | WinMsg::TreeChanged
-            | WinMsg::Sidebar(SidebarEvent::Rename(_) | SidebarEvent::ExpandedChanged) => {}
+            WinMsg::NewNote | WinMsg::ChangedOnDisk | WinMsg::DeletedOnDisk | WinMsg::Autosave => {}
         }
     }
 }
@@ -481,6 +513,7 @@ impl NoteWindow {
         self.vault.note_viewed(&rel);
         self.show_names(Some(&rel));
         self.sidebar.select(Some(&rel));
+        self.rename.set_enabled(true);
         view.grab_focus();
         // The previous note's editor drops here.
         self.shown = Some(Shown {
@@ -491,6 +524,15 @@ impl NoteWindow {
         true
     }
 
+    /// F2 and Rename Note…: the note's title field takes focus with its text
+    /// selected.
+    fn focus_title(&self) {
+        if let Some(s) = &self.shown {
+            s._header.title().grab_focus();
+            s._header.title().select_region(0, -1);
+        }
+    }
+
     /// WIN-05: no note, so the empty state.
     fn show_empty(&mut self) {
         self.vault.release(self.id);
@@ -501,6 +543,7 @@ impl NoteWindow {
         )));
         self.show_names(None);
         self.sidebar.select(None);
+        self.rename.set_enabled(false);
     }
 
     /// The breadcrumb (WIN-02), the page title and the window title.
```

- [x] **Step 6: App actions**

Apply to `crates/burrow/src/app/app.rs` (`switch-vault`, `open-folder`, `new-vault`, `show-in-files`; `vault_root`):
```diff
diff --git a/crates/burrow/src/app/app.rs b/crates/burrow/src/app/app.rs
index d243394..0b8066d 100644
--- a/crates/burrow/src/app/app.rs
+++ b/crates/burrow/src/app/app.rs
@@ -2,10 +2,10 @@
 //! which window shows when.
 
 use super::vault::Vault;
-use super::welcome::{Welcome, WelcomeMsg};
+use super::welcome::{Welcome, WelcomeMsg, pick_folder};
 use crate::i18n::gettext;
 use relm4::adw::prelude::*;
-use relm4::gtk::gio;
+use relm4::gtk::{gio, glib};
 use relm4::prelude::*;
 use relm4::{adw, gtk};
 use std::cell::RefCell;
@@ -91,6 +91,11 @@ impl App {
         }
     }
 
+    /// The open vault's folder, if one is open.
+    pub fn vault_root(&self) -> Option<PathBuf> {
+        self.vault.as_ref().map(Vault::root)
+    }
+
     /// The welcome window with the "couldn't be found" banner.
     fn show_missing(&mut self, root: PathBuf) {
         match &self.welcome {
@@ -113,6 +118,51 @@ impl App {
     }
 }
 
+/// VLT-05: the vault switcher's actions. `open_vault` opens the new vault's
+/// windows and then closes the old vault's (each saves first), so the switch
+/// is "close everything, open the new vault's restored windows" (ruling,
+/// Task 8). It runs from an idle: it closes the window that asked.
+fn switch_to(path: PathBuf) {
+    glib::idle_add_local_once(move || with_app(|a| a.open_vault(path)));
+}
+
+fn vault_actions(app: &adw::Application) {
+    let switch = gio::SimpleAction::new("switch-vault", Some(glib::VariantTy::STRING));
+    switch.connect_activate(|_, target| {
+        if let Some(p) = target.and_then(|t| t.get::<String>()) {
+            switch_to(PathBuf::from(p));
+        }
+    });
+    app.add_action(&switch);
+    for (name, create) in [("open-folder", false), ("new-vault", true)] {
+        let act = gio::SimpleAction::new(name, None);
+        act.connect_activate(move |_, _| pick_folder(create, switch_to, |text| alert(&text)));
+        app.add_action(&act);
+    }
+    let files = gio::SimpleAction::new("show-in-files", None);
+    files.connect_activate(|_, _| {
+        if let Some(root) = with_app(|a| a.vault_root()) {
+            gtk::FileLauncher::new(Some(&gio::File::for_path(root))).launch(
+                relm4::main_application().active_window().as_ref(),
+                None::<&gio::Cancellable>,
+                |r| {
+                    if let Err(e) = r {
+                        eprintln!("burrow: can't show the vault in Files: {e}");
+                    }
+                },
+            );
+        }
+    });
+    app.add_action(&files);
+}
+
+/// An error with nowhere else to show: a small dialog over the active window.
+fn alert(text: &str) {
+    let dialog = adw::AlertDialog::builder().heading(text).build();
+    dialog.add_response("close", &gettext("Close"));
+    dialog.present(relm4::main_application().active_window().as_ref());
+}
+
 /// The About dialog (spec §15), over the active window.
 fn show_about() {
     let dialog = adw::AboutDialog::builder()
@@ -147,6 +197,7 @@ pub fn run() -> gtk::glib::ExitCode {
         let about = gio::SimpleAction::new("about", None);
         about.connect_activate(|_, _| show_about());
         app.add_action(&about);
+        vault_actions(app);
         // Window actions (spec §14); each window defines them.
         for (action, accels) in [
             ("app.quit", &["<Control>q"][..]),
```

- [x] **Step 7: `tools/xvfb/app.sh`: `ctrlclick` and other vaults**

Apply:
```diff
diff --git a/tools/xvfb/app.sh b/tools/xvfb/app.sh
index c423caf..9181cb6 100755
--- a/tools/xvfb/app.sh
+++ b/tools/xvfb/app.sh
@@ -4,12 +4,14 @@
 # fresh HOME and XDG_CONFIG_HOME under /tmp in the container, GSettings on the
 # keyfile backend there, and a copy of the vault you name. Never Ben's.
 #
-# Usage: tools/xvfb/app.sh NAME "ACTION; ACTION; ..." [VAULT-DIR]
+# Usage: tools/xvfb/app.sh NAME "ACTION; ACTION; ..." [VAULT-DIR [OTHER-VAULT-DIR...]]
 #   VAULT-DIR  a folder in the repository checkout to copy as the vault (its
 #              .burrow/state.json, if any, is restored). Without it there is
 #              no last vault, so the welcome window shows (VLT-03).
+#   OTHER-VAULT-DIR  more folders, copied the same way and listed after it in
+#              the recent vaults (the vault switcher, VLT-05).
 # Actions (as drive.sh, plus several windows):
-#   click X,Y | rclick X,Y | move X,Y | key KEYS... | type TEXT | wait SECONDS
+#   click X,Y | ctrlclick X,Y | rclick X,Y | move X,Y | key KEYS... | type TEXT | wait SECONDS
 #   size W,H      resize the current window
 #   win N         make window N (1 = oldest) the current one; the others keep
 #                 running. Keys and clicks go to the current window.
@@ -21,12 +23,12 @@
 # The app's own output goes to shots/NAME.log. The app keeps running unless
 # the actions quit it (key ctrl+q); it is stopped at the end.
 . "$(dirname "$0")/common.sh"
-NAME=$1; ACTIONS=$2; SRC=${3:-}
+NAME=$1; ACTIONS=$2; SRC=${3:-}; if [ $# -ge 3 ]; then shift 3; else shift $#; fi; OTHERS="$*"
 up
 build
 podman exec "$C" sh -c 'pkill -x burrow || true'
 H=/tmp/app-$NAME
-podman exec -e H="$H" -e SRC="$SRC" "$C" sh -c '
+podman exec -e H="$H" -e SRC="$SRC" -e OTHERS="$OTHERS" "$C" sh -c '
 set -e
 rm -rf "$H"; mkdir -p "$H/config/glib-2.0/settings" "$H/config/gtk-4.0"
 printf "[Settings]\ngtk-decoration-layout=:close\n" > "$H/config/gtk-4.0/settings.ini"
@@ -34,7 +36,9 @@ if [ -n "$SRC" ]; then
   # The vault keeps its folder name: it is the name on screen.
   V="$H/$(basename "$SRC")"
   cp -r "/src/$SRC" "$V"
-  printf "[tech/benpaulsen/Burrow]\nlast-vault=%s\n" "'"'"'$V'"'"'" > "$H/config/glib-2.0/settings/keyfile"
+  RECENT="'"'"'$V'"'"'"
+  for o in $OTHERS; do cp -r "/src/$o" "$H/$(basename "$o")"; RECENT="$RECENT, '"'"'$H/$(basename "$o")'"'"'"; done
+  printf "[tech/benpaulsen/Burrow]\nlast-vault=%s\nrecent-vaults=[%s]\n" "'"'"'$V'"'"'" "$RECENT" > "$H/config/glib-2.0/settings/keyfile"
 fi'
 podman exec -d "$C" sh -c "cd /src && $RUN_ENV HOME=$H XDG_CONFIG_HOME=$H/config XDG_DATA_HOME=$H/data GSETTINGS_BACKEND=keyfile dbus-run-session -- ./target-container/debug/burrow > /src/shots/$NAME.log 2>&1"
 podman exec -e ACTIONS="$ACTIONS" -e NAME="$NAME" -e H="$H" "$C" sh -c '
@@ -46,6 +50,7 @@ W=$(wins | head -1)
 echo "$ACTIONS" | tr ";" "\n" | while read -r verb rest; do
   case "$verb" in
     click) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 1 ;;
+    ctrlclick) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" keydown ctrl click 1 keyup ctrl ;;
     rclick) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" click 3 ;;
     move) xdotool mousemove --window "$W" "${rest%,*}" "${rest#*,}" ;;
     type) xdotool windowfocus --sync "$W"; xdotool type --delay 40 "$rest" ;;
```

- [x] **Step 8: Spec and catalogue**

Add the three bullets to spec §20 (after the "No Note Open" bullet):
```diff
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 6702f42..43da9f2 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -1305,6 +1305,16 @@ with rabbit ears, in `design/icon/`).
   "Choose a note in the sidebar, or create a new one." with the **New Note**
   button and no Ctrl+N hint. E5 ("No Notes Yet") is only for a vault with no
   notes (Ben, 2026-11-12).
+- **The sidebar tree:** a note shows by its stem, and rows sort by what they
+  show (folders first, then natural order). A folder remembers what was open
+  under it when it closes. The vault-wide expanded set is replaced by the
+  window that changed it (last change wins), saved with `state.json`.
+- **Switching vaults** opens the chosen vault's own restored windows and
+  closes every window of the old vault (each saves first), rather than
+  re-using the current window. The switcher lists recent vaults whose folder
+  still exists, and the open one.
+- **F2 and Rename Note…** are live from milestone 3 (they focus the title
+  field); renaming itself arrives with Task 10. The menu item shows "F2".
 
 ## 21. Revision history
```
Add `crates/burrow/src/app/switcher.rs` to `po/POTFILES` (after sidebar.rs) and run `bash tools/i18n/update-pot.sh` (expect 33 entries including the header).

- [x] **Step 9: Checks and container runs**

`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` all pass. Make the vaults (Task 7's `Notes`, richer here) and run, with `export BURROW_XVFB_CONTAINER=burrow-m3-draft`:
```
V=target/vaults; mkdir -p $V/Notes/Homelab $V/Notes/Journal/2026 $V/Notes/Recipes $V/Notes/Work $V/Notes_empty
cp docs/spike/home-server.md "$V/Notes/Homelab/Home server setup.md"
echo "# NAS" > $V/Notes/Homelab/NAS.md; echo "# Network notes" > "$V/Notes/Homelab/Network notes.md"
echo x > "$V/Notes/Journal/Day 2.md"; echo x > "$V/Notes/Journal/Day 10.md"; echo x > "$V/Notes/Journal/2026/Q1.md"
echo x > $V/Notes/Recipes/Soup.md; echo x > $V/Notes/Work/Plan.md
for n in "Book recommendations" "Gift ideas" "Shopping list"; do echo "# $n" > "$V/Notes/$n.md"; done
mkdir -p $V/Work_wiki/Specs; echo "# Spec" > $V/Work_wiki/Specs/Spec.md; echo "# Home" > $V/Work_wiki/Home.md
cp -r $V/Notes $V/Seeded; mkdir -p $V/Seeded/.burrow
echo '{"expanded":["Journal","Journal/2026"],"recent":["Journal/2026/Q1.md"]}' > $V/Seeded/.burrow/state.json
```
- **A1, tree:** `tools/xvfb/app.sh s1 "wshot s1" $V/Notes`: 272 px sidebar; header has the toggle, "Notes ⌄" and New Note (no search toggle, M6); Homelab open with "Home server setup" selected; folders first (Homelab, Journal, Recipes, Work), then Book recommendations, Gift ideas, Shopping list, by stem without `.md`. Compare `A1-Main-light.png`.
- **Keys with the tree focused:** `tools/xvfb/app.sh k2 "click 60,227; key Down Down; key Return; wait 1; click 60,417; key Up Up; key shift+Return; wait 1; list; key Up; key F2; wshot k5" $V/Notes`: click on Journal opens it and focuses the tree; Down Down selects Day 2 and Return opens it here; clicking Work focuses the tree; Up Up selects Day 10 and Shift+Return opens it in a second window (`list` shows "Day 2" and "Day 10"); F2 on a tree row opens that note (here already open) and selects its title text (`k5`).
- **Delete is unbound:** `tools/xvfb/app.sh f3 "click 60,265; key Down; key Delete; key F2; wshot f3" $V/Notes`: Soup is still listed after Delete; F2 opened Soup and selected its title.
- **Window-wide F2 (G16):** `tools/xvfb/app.sh f2 "key F2; wshot f2-editor" $V/Notes`: with the editor focused F2 selects the title.
- **Ctrl+click and nested expansion:** `tools/xvfb/app.sh n1 "click 60,227; click 100,265; wshot n1; click 60,227; wshot n2; click 60,227; wshot n3; ctrlclick 100,151; wait 1; list; key ctrl+q; wait 2; alive; state" $V/Notes`: n1 shows Journal, 2026 and Q1 open; n2 collapsed; n3 shows Journal reopened with 2026 and Q1 still open; `list` shows "Home server setup" and "NAS" (Ctrl+click opened NAS in a new window and left the first window alone); `alive` prints 0; `state` has `"expanded": ["Homelab","Journal","Journal/2026"]`.
- **Seeded expansion:** `tools/xvfb/app.sh seeded "wshot seeded" $V/Seeded`: Journal and 2026 open, Q1 selected, breadcrumb "2026".
- **D3 and switching:** `tools/xvfb/app.sh sw "click 130,28; wait 1; shot d3b; click 130,160; wait 2; win 1; list; wshot sw-after; click 130,28; wait 1; shot d3c" $V/Notes $V/Work_wiki`: `d3b` shows the popover (Vaults, Notes with a check and "~/Notes", Work_wiki, a rule, Open Folder as Vault…, New Vault…, a rule, Show in Files); the click on Work_wiki closes the Notes window and opens Work_wiki's (`list` shows "Spec"; `sw-after` shows Specs open, Spec selected, header "Work_wiki"); `d3c` shows the check on Work_wiki, which is now first. Compare `D3-Vault-switcher.png` (rows are flat rather than rounded because Xvfb has no compositor).
- **E5 sidebar:** `tools/xvfb/app.sh e5 "wshot e5" $V/Notes_empty`: "No notes yet" centred under the header. Compare `E5-Empty-vault.png`.
- **Developer modes:** `cargo run -q -p burrow-core --example fixtures -- target/fixtures; tools/xvfb/run.sh --fidelity target/fixtures/r1.md | grep -c FAIL` prints 0.

Not verifiable in Xvfb: the Open Folder / New Vault dialogs (no portal) and Show in Files (no handler).

- [x] **Step 10: Commit**

`feat(app): sidebar tree and vault switcher (NAV-01, NAV-03, VLT-05)`.

---

### Task 9: Notes in windows: open, autosave, read-only and failed saves (FILE-01 to FILE-04, VLT-01, WIN-01, PERF-03)

**Files:** Create `crates/burrow/src/app/window/pane.rs`, `crates/burrow/src/app/dialogs.rs`, `crates/burrow/src/app/probe.rs`. Modify `crates/burrow/src/app/window/mod.rs`, `crates/burrow/src/app/vault.rs`, `crates/burrow/src/app/app.rs`, `crates/burrow/src/app/mod.rs`, `crates/burrow/src/editor/mod.rs`, `crates/burrow/src/note_header.rs`, `crates/burrow/src/dev/fidelity.rs`, `crates/burrow/src/style.css`, `po/POTFILES`, `po/burrow.pot` (regenerate), `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§20), `tools/xvfb/app.sh`, `tools/xvfb/common.sh`.

**Interfaces (produces):**
```rust
// crate::app::window::pane
pub type PaneSlot = Rc<RefCell<Option<Pane>>>;   // shared by the window and the vault
pub enum SaveOutcome { Saved, Clean, Failed, Conflict, Deleted }
impl Pane {
    pub fn open(vault: &Vault, rel: &Path, raw: bool, on_edit: impl Fn() + 'static) -> io::Result<Pane>; // deferred load (G17)
    pub fn widget(&self) -> &gtk::Widget;
    pub fn rel(&self) -> &Path;
    pub fn name(&self) -> String;
    pub fn header(&self) -> &NoteHeader;
    pub fn banner(&self) -> &adw::Banner;              // Task 11 shows E1 here
    pub fn grab_focus(&self);
    pub fn set_rel(&mut self, vault: &Vault, rel: &Path);
    pub fn set_raw(&self, raw: bool);
    pub fn save(&mut self, vault: &Vault) -> SaveOutcome;        // FILE-02
    pub fn save_forced(&mut self, vault: &Vault) -> SaveOutcome; // Task 11: Keep Mine and re-create (prepare_forced_save)
    pub fn needs_decision(&self) -> bool;               // failed write, or Conflict/Deleted not yet decided
    pub fn discard(&mut self);                          // FILE-04 Discard
}
// crate::app::dialogs
pub async fn unsaved_changes(parent: &impl IsA<gtk::Widget>, name: &str) -> UnsavedChoice;
pub enum UnsavedChoice { Cancel, Discard, TryAgain }
// crate::editor
impl LiveEditor { pub fn set_newline(&self, nl: &'static str); pub fn downgrade(&self) -> WeakEditor; }
pub struct WeakEditor; impl WeakEditor { pub fn upgrade(&self) -> Option<LiveEditor>; }
// Vault
impl Vault {
    pub fn note_written(&self, rel: &Path, hash: ContentHash);
    pub fn last_written(&self, rel: &Path) -> Option<ContentHash>;
    pub async fn confirm_leave(&self, wins: Option<&[WinId]>) -> bool; // FILE-04: save, ask, true = go ahead
}
// WinInit gains `slot: PaneSlot`. WinMsg gains `Edited` and `RetrySave`.
```
Differences from the brief: `Pane::open` returns `io::Result<Pane>` (a read failure is an error the window handles); `Pane` holds a plain read-only `GtkTextView` for notes over 10 MB, so there is no single `editor: LiveEditor` field; `PaneSlot` and `Vault::confirm_leave` are new (the vault saves and asks without going through a window's message queue); `Pane::save_forced`, `needs_decision` and `discard` are new.

**Verification:** unit tests (`cargo test --workspace`; new: `written_hashes_are_remembered_per_note`, `disk_hash_tells_changed_from_gone`, `names_are_stems`, `responses_map_to_choices`); fidelity (three new checks, seen RED with the converter disabled); container-verified (shots `open1.png`, `bad2.png`, `huge2.png`, `fail-toast.png`, `fail-dialog.png`, `fail1-cancel.png`, `fail2-again.png`, `nav-cancel.png`, `nav-discard.png`, `sw2-dialog.png`, `sw2-cancelled.png`, `sw2-switched.png`, `perf-big.png`; runs below). Run with `export BURROW_XVFB_CONTAINER=burrow-m3-draft`.

Test vaults for the runs (under `target/`, which is untracked), made once:
```sh
cargo run -q -p burrow-core --example fixtures -- target/fixtures
V=target/t9vault; mkdir -p $V
printf '# Alpha\n\nfirst note\n' > $V/Alpha.md
printf 'Beta\r\nline two\r\n' > $V/Beta.md
printf 'bad \xff bytes\n' > $V/Bad.md
python3 -c "print(('x'*79+'\n')*140000,end='')" > $V/Huge.md     # 11.2 MB
cp target/fixtures/big-1mb.md $V/Big.md
printf 'a\r\nb\nc\r\n' > $V/Mixed.md                              # mixed endings
mkdir -p target/t9vault2 && printf '# Other vault\n' > target/t9vault2/Other.md
```
The sidebar rows of `t9vault` sit at x=100 and y=75 (Alpha), 113 (Bad), 151 (Beta), 189 (Big), 227 (Huge), 265 (Mixed).

- [x] **Step 1: The editor: newline conversion, handler cleanup, a weak handle (FILE-01, spike findings §6)**

Apply to `crates/burrow/src/editor/mod.rs`:
```diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index fa79c5e..369941b 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -10,6 +10,7 @@ mod restyle;
 pub mod tags;
 pub mod view;
 
+use burrow_core::fs::{LineEnding, normalize_line_endings};
 use burrow_core::markdown::{
     BlockKind, Caret, Cursor, Deco, Edit, ElementKind, LineSpan, Model, PillKind, Pos, Range,
     Style, Widget, active_elements,
@@ -99,6 +100,47 @@ struct Inner {
     /// Overlays moved or newly placed so far (bench: PERF-02).
     moved: Cell<usize>,
     me: RefCell<Weak<Inner>>,
+    /// Handlers on the app-wide `adw::StyleManager`, which outlives every
+    /// editor: disconnected on drop, or each note switch leaks two (spike
+    /// findings §6).
+    style_handlers: RefCell<Vec<glib::SignalHandlerId>>,
+    /// The `value-changed` and `changed` handlers on the scroller's
+    /// vertical adjustment, which the editor does not own: disconnected on
+    /// drop and when the adjustment is replaced (spike findings §6).
+    adj_handlers: RefCell<Vec<(glib::WeakRef<gtk::Adjustment>, glib::SignalHandlerId)>>,
+    /// FILE-01: the line ending that typed and pasted text is converted to.
+    /// `None` leaves text as it comes (a load, and the developer modes).
+    ending: Cell<Option<LineEnding>>,
+}
+
+impl Inner {
+    fn disconnect_adjustment(&self) {
+        for (adj, id) in self.adj_handlers.take() {
+            if let Some(adj) = adj.upgrade() {
+                adj.disconnect(id);
+            }
+        }
+    }
+}
+
+impl Drop for Inner {
+    fn drop(&mut self) {
+        let sm = adw::StyleManager::default();
+        for h in self.style_handlers.take() {
+            sm.disconnect(h);
+        }
+        self.disconnect_adjustment();
+    }
+}
+
+/// A non-owning handle on an editor, for callbacks that outlive it.
+#[derive(Clone)]
+pub struct WeakEditor(Weak<Inner>);
+
+impl WeakEditor {
+    pub fn upgrade(&self) -> Option<LiveEditor> {
+        self.0.upgrade().map(|inner| LiveEditor { inner })
+    }
 }
 
 /// The editor controller. Cheap to clone; clones share one editor.
@@ -135,6 +177,9 @@ impl LiveEditor {
             chunks_pending: Cell::new(false),
             moved: Cell::new(0),
             me: RefCell::default(),
+            style_handlers: RefCell::default(),
+            adj_handlers: RefCell::default(),
+            ending: Cell::new(None),
         });
         *inner.me.borrow_mut() = Rc::downgrade(&inner);
         inner.apply_palette();
@@ -214,21 +259,29 @@ impl LiveEditor {
             .view
             .connect_notify_local(Some("vadjustment"), move |v, _| {
                 let Some(adj) = v.vadjustment() else { return };
+                if let Some(i) = w.upgrade() {
+                    i.disconnect_adjustment();
+                }
                 // value-changed: scrolling. changed: the text's height
                 // changed, which is how GTK's lazy line validation (or a
                 // restyle) shows that lines above may have moved.
                 let w2 = w.clone();
-                adj.connect_value_changed(move |_| {
+                let a = adj.connect_value_changed(move |_| {
                     if let Some(i) = w2.upgrade() {
                         i.schedule_position();
                     }
                 });
                 let w2 = w.clone();
-                adj.connect_changed(move |_| {
+                let b = adj.connect_changed(move |_| {
                     if let Some(i) = w2.upgrade() {
                         i.schedule_position();
                     }
                 });
+                if let Some(i) = w.upgrade() {
+                    let mut hs = i.adj_handlers.borrow_mut();
+                    hs.push((adj.downgrade(), a));
+                    hs.push((adj.downgrade(), b));
+                }
             });
 
         let w = Rc::downgrade(&inner);
@@ -340,6 +393,20 @@ impl LiveEditor {
                 i.note_edit(Edit::delete(a, b));
             }
         });
+        // FILE-01: typed and pasted line breaks take the file's ending. This
+        // is connected before the edit recorder below, so the original
+        // insertion (stopped here) is never recorded, only the converted one.
+        // The converted text goes in as one insertion inside the user's
+        // action, so undo stays a single step.
+        let w = Rc::downgrade(&inner);
+        inner.buffer.connect_insert_text(move |b, at, text| {
+            let Some(i) = w.upgrade() else { return };
+            let Some(ending) = i.ending.get() else { return };
+            if let std::borrow::Cow::Owned(converted) = normalize_line_endings(text, ending) {
+                b.insert(at, &converted);
+                b.stop_signal_emission_by_name("insert-text");
+            }
+        });
         let w = Rc::downgrade(&inner);
         inner.buffer.connect_insert_text(move |_, at, text| {
             if let Some(i) = w.upgrade() {
@@ -356,15 +423,32 @@ impl LiveEditor {
         let sm = adw::StyleManager::default();
         for prop in ["dark", "accent-color"] {
             let w = Rc::downgrade(&inner);
-            sm.connect_notify_local(Some(prop), move |_, _| {
+            let h = sm.connect_notify_local(Some(prop), move |_, _| {
                 if let Some(i) = w.upgrade() {
                     i.apply_palette();
                 }
             });
+            inner.style_handlers.borrow_mut().push(h);
         }
         Self { inner }
     }
 
+    pub fn downgrade(&self) -> WeakEditor {
+        WeakEditor(Rc::downgrade(&self.inner))
+    }
+
+    /// FILE-01: from now on typed and pasted line breaks become `nl` (`"\n"`
+    /// or `"\r\n"`), as one undo step with the text they come with. Call it
+    /// after `load`, with the note's own ending.
+    pub fn set_newline(&self, nl: &'static str) {
+        let ending = if nl == "\r\n" {
+            LineEnding::CrLf
+        } else {
+            LineEnding::Lf
+        };
+        self.inner.ending.set(Some(ending));
+    }
+
     pub fn view(&self) -> &LiveView {
         &self.inner.view
     }
```

Apply to `crates/burrow/src/note_header.rs` (the spike's leak fix):
```diff
diff --git a/crates/burrow/src/note_header.rs b/crates/burrow/src/note_header.rs
index 1a36342..f8f9169 100644
--- a/crates/burrow/src/note_header.rs
+++ b/crates/burrow/src/note_header.rs
@@ -102,8 +102,10 @@ impl NoteHeader {
         // or the unfocused GtkText draws it as a grey box. Shift+Tab into
         // the title selects all of it, so this is easy to hit (ED-24).
         let focus = gtk::EventControllerFocus::new();
-        let t = title.clone();
+        // Weak: the controller belongs to the title (M3 spike findings §6).
+        let t = title.downgrade();
         focus.connect_leave(move |_| {
+            let Some(t) = t.upgrade() else { return };
             let pos = t.position();
             t.select_region(pos, pos);
         });
@@ -130,8 +132,15 @@ impl NoteHeader {
             let y = HEADER_TOP - a.value().round() as i32;
             Some(gtk::gdk::Rectangle::new(x, y, width, height))
         });
-        let o = overlay.clone();
-        adj.connect_value_changed(move |_| o.queue_allocate());
+        // Weak: the adjustment belongs to the scroller inside the overlay,
+        // so a strong capture is a cycle GTK never breaks, and every note
+        // switched away from would stay alive (M3 spike findings §6).
+        let o = overlay.downgrade();
+        adj.connect_value_changed(move |_| {
+            if let Some(o) = o.upgrade() {
+                o.queue_allocate();
+            }
+        });
         Self {
             overlay,
             header,
```

The converter is connected before the editor's edit recorder so the original insertion, which it stops, is never recorded (PERF-01); the converted one is, once, and runs inside the user's undo action, so undo is a single step. The `ending` is `None` until `set_newline`, so `load` keeps the file's text exactly.

- [x] **Step 2: Fidelity checks for line endings (FILE-01)**

Apply to `crates/burrow/src/dev/fidelity.rs`:
```diff
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index 5bee8e6..81b1e7d 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -39,6 +39,7 @@ pub fn run(ed: &LiveEditor, original: &str) -> Report {
         ed.text() == original,
         || "the buffer differs from the file".into(),
     );
+    file_line_endings(&mut r);
     pointer_sweep(ed, &mut r);
     ed.load(original);
     reveal_sweep(ed, original, &mut r);
@@ -1205,6 +1206,51 @@ fn type_then_undo(ed: &LiveEditor, original: &str, r: &mut Report) {
     );
 }
 
+/// FILE-01: in a CRLF file typed and pasted line breaks are inserted as
+/// `\r\n`, in an LF file pasted `\r\n` becomes `\n`, and each is one undo
+/// step. Uses an editor of its own, so the one under test keeps loading text
+/// verbatim.
+fn file_line_endings(r: &mut Report) {
+    let run = |text: &str, nl: &'static str, insert: &dyn Fn(&LiveEditor)| -> (String, String) {
+        let ed = LiveEditor::new(std::path::PathBuf::new());
+        ed.load(text);
+        ed.set_newline(nl);
+        let b = ed.buffer().clone();
+        b.set_enable_undo(true);
+        b.place_cursor(&b.end_iter());
+        insert(&ed);
+        let after = ed.text();
+        b.undo();
+        (after, ed.text())
+    };
+    // Enter: GtkTextView inserts "\n" at the cursor.
+    let (after, undone) = run("one\r\ntwo\r\n", "\r\n", &|ed| {
+        ed.view().emit_by_name::<()>("insert-at-cursor", &[&"\n"]);
+    });
+    r.check(
+        "Enter in a CRLF file inserts \\r\\n, as one undo step",
+        after == "one\r\ntwo\r\n\r\n" && undone == "one\r\ntwo\r\n",
+        || format!("after {after:?}, undone {undone:?}"),
+    );
+    // A paste: several lines at once, some already CRLF.
+    let (after, undone) = run("one\r\n", "\r\n", &|ed| {
+        ed.buffer().insert_interactive_at_cursor("a\nb\r\nc", true);
+    });
+    r.check(
+        "pasted line breaks in a CRLF file become \\r\\n, as one undo step",
+        after == "one\r\na\r\nb\r\nc" && undone == "one\r\n",
+        || format!("after {after:?}, undone {undone:?}"),
+    );
+    let (after, undone) = run("one\ntwo\n", "\n", &|ed| {
+        ed.buffer().insert_interactive_at_cursor("a\r\nb\nc", true);
+    });
+    r.check(
+        "pasted CRLF in an LF file becomes \\n, as one undo step",
+        after == "one\ntwo\na\nb\nc" && undone == "one\ntwo\n",
+        || format!("after {after:?}, undone {undone:?}"),
+    );
+}
+
 /// Line `line` of `original`, without its delimiter.
 fn original_line(original: &str, line: i32) -> String {
     let l = original.split('\n').nth(line as usize).unwrap_or("");
```

Run (the three new checks print `PASS`; with the early `return` in the converter they print `FAIL`, which is how they were seen RED):
```sh
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md | grep -E 'FAIL|CRLF'
```
Expected: no `FAIL`; 75 `PASS` lines in all.

- [x] **Step 3: The Unsaved Changes dialog (FILE-04)**

`crates/burrow/src/app/dialogs.rs`:
```rust
//! Dialogs that more than one place asks (spec §11).

use crate::i18n::{gettext, gettext_f};
use relm4::adw;
use relm4::adw::prelude::*;
use relm4::gtk;

/// What the user chose in the Unsaved Changes dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnsavedChoice {
    /// Stay where you are.
    Cancel,
    /// Leave, and lose the changes that couldn't be saved.
    Discard,
    /// Save again, and ask again if that fails too.
    TryAgain,
}

fn choice_for(response: &str) -> UnsavedChoice {
    match response {
        "discard" => UnsavedChoice::Discard,
        "retry" => UnsavedChoice::TryAgain,
        // "cancel", and Escape (the close response).
        _ => UnsavedChoice::Cancel,
    }
}

/// FILE-04: leaving (closing a window, switching vault, quitting, or opening
/// another note) with a note that couldn't be saved asks first.
pub async fn unsaved_changes(parent: &impl IsA<gtk::Widget>, name: &str) -> UnsavedChoice {
    let dialog = adw::AlertDialog::builder()
        .heading(gettext("Unsaved Changes"))
        .body(gettext_f("“{name}” couldn't be saved.", &[("name", name)]))
        .close_response("cancel")
        .default_response("retry")
        .build();
    dialog.add_response("cancel", &gettext("Cancel"));
    dialog.add_response("discard", &gettext("Discard"));
    dialog.add_response("retry", &gettext("Try Again"));
    dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
    dialog.set_response_appearance("retry", adw::ResponseAppearance::Suggested);
    choice_for(dialog.choose_future(Some(parent)).await.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn responses_map_to_choices() {
        assert_eq!(choice_for("retry"), UnsavedChoice::TryAgain);
        assert_eq!(choice_for("discard"), UnsavedChoice::Discard);
        assert_eq!(choice_for("cancel"), UnsavedChoice::Cancel);
        // Escape or closing the dialog by other means is Cancel, never Discard.
        assert_eq!(choice_for(""), UnsavedChoice::Cancel);
    }
}
```

Apply to `crates/burrow/src/app/mod.rs`:
```diff
diff --git a/crates/burrow/src/app/mod.rs b/crates/burrow/src/app/mod.rs
index 255cae6..b6070ff 100644
--- a/crates/burrow/src/app/mod.rs
+++ b/crates/burrow/src/app/mod.rs
@@ -3,6 +3,8 @@
 
 #[allow(clippy::module_inception)] // the brief's layout: app/app.rs holds App
 mod app;
+pub mod dialogs;
+pub mod probe;
 pub mod sidebar;
 pub mod switcher;
 pub mod vault;
```

- [x] **Step 4: `Pane` (FILE-01 to FILE-04, VLT-01, G17)**

`crates/burrow/src/app/window/pane.rs`:
```rust
//! One note in a window (FILE-01 to FILE-04, VLT-01): its document state, a
//! fresh editor, the title header and the banner above them. A window makes a
//! new `Pane` for every note it shows and drops the old one, which gives a
//! clean undo history (ED-17) and frees everything (spike findings §6).
//!
//! The note's text is loaded after the pane's first frame has painted
//! (§6.1 G17): a fresh `GtkTextView` that already holds a long text takes
//! about 200 ms to lay out for 1 MB, and an empty one that is then filled
//! takes a few. Until the load, the pane is "not loaded": it holds no text
//! of the note's, so it never saves.

use crate::app::probe;
use crate::app::vault::Vault;
use crate::editor::LiveEditor;
use crate::i18n::gettext;
use crate::note_header::NoteHeader;
use burrow_core::doc::{NoteDoc, Opened, ReadOnly, SaveStep, open_note};
use burrow_core::fs::{ContentHash, LineEnding, content_hash, write_note};
use relm4::adw;
use relm4::gtk::{self, gdk, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;

/// What a save did (FILE-02).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    /// Written to disk.
    Saved,
    /// Nothing to write: unchanged, read-only, or not loaded yet (FILE-03).
    Clean,
    /// The write failed; the note stays dirty (FILE-04).
    Failed,
    /// The file changed on disk: not written. Task 11 shows the banner (E1).
    Conflict,
    /// The file is gone from disk: not written. Task 11 shows the banner.
    Deleted,
}

/// The pane a window shows, shared with the vault so it can save every
/// window before a quit or a vault switch (FILE-04) without going through
/// the window's message queue.
pub type PaneSlot = Rc<RefCell<Option<Pane>>>;

/// The note's text area: the live editor, or for a note over 10 MB (VLT-01)
/// a plain, read-only text view.
enum Body {
    Live(LiveEditor),
    Plain(gtk::TextView),
}

/// The frame-clock and map handlers that start the deferred load. They are
/// disconnected when the pane drops, so a pane replaced before its first
/// frame leaves nothing behind.
#[derive(Default)]
struct LoadHooks {
    map: Option<(glib::WeakRef<gtk::Widget>, glib::SignalHandlerId)>,
    clock: Option<(glib::WeakRef<gdk::FrameClock>, glib::SignalHandlerId)>,
}

impl LoadHooks {
    fn disconnect(&mut self) {
        if let Some((w, id)) = self.map.take()
            && let Some(w) = w.upgrade()
        {
            w.disconnect(id);
        }
        if let Some((c, id)) = self.clock.take()
            && let Some(c) = c.upgrade()
        {
            c.disconnect(id);
        }
    }
}

pub struct Pane {
    rel: PathBuf,
    full: PathBuf,
    doc: Rc<RefCell<NoteDoc>>,
    body: Body,
    header: NoteHeader,
    banner: adw::Banner,
    root: gtk::Box,
    loaded: Rc<Cell<bool>>,
    /// Show Markdown Syntax for this window (ED-06), applied at the load.
    raw: Rc<Cell<bool>>,
    /// The last save was a `Conflict` or `Deleted`: the edits aren't on disk
    /// and nothing has decided what to do about it yet (Task 11).
    stuck: bool,
    hooks: Rc<RefCell<LoadHooks>>,
}

impl Drop for Pane {
    fn drop(&mut self) {
        self.hooks.borrow_mut().disconnect();
    }
}

/// The pane's start, for the developer trace (`BURROW_TRACE_OPEN=1`).
fn trace_open() -> bool {
    std::env::var_os("BURROW_TRACE_OPEN").is_some()
}

/// The hash of the file as it is now: `None` if it is gone, an error for any
/// other failure to read it.
fn disk_hash(path: &Path) -> io::Result<Option<ContentHash>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(content_hash(&bytes))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl Pane {
    /// Read the note and build its pane, without loading the text yet (G17).
    /// `Err` if the file can't be read; the caller keeps what it had.
    /// `on_edit` runs after every edit the user makes (the autosave timer).
    pub fn open(
        vault: &Vault,
        rel: &Path,
        raw: bool,
        on_edit: impl Fn() + 'static,
    ) -> io::Result<Pane> {
        let t0 = Instant::now();
        let full = vault.root().join(rel);
        let opened = open_note(&full)?;
        let doc = Rc::new(RefCell::new(NoteDoc::new(full.clone(), &opened)));
        let loaded = Rc::new(Cell::new(false));
        let raw = Rc::new(Cell::new(raw));

        // The text area. A fresh editor, empty until the first paint.
        let (body, view): (Body, gtk::TextView) = match opened.read_only {
            Some(ReadOnly::TooLarge) => {
                let view = gtk::TextView::builder()
                    .editable(false)
                    .cursor_visible(false)
                    .monospace(true)
                    .wrap_mode(gtk::WrapMode::WordChar)
                    .left_margin(24)
                    .right_margin(24)
                    .build();
                (Body::Plain(view.clone()), view)
            }
            read_only => {
                let editor = LiveEditor::new(full.parent().map(PathBuf::from).unwrap_or_default());
                let view: gtk::TextView = editor.view().clone().upcast();
                if read_only.is_some() {
                    view.set_editable(false);
                }
                let (d, l) = (doc.clone(), loaded.clone());
                editor.buffer().connect_changed(move |_| {
                    // The load's own `set_text` is not an edit.
                    if l.get() {
                        if let Ok(mut d) = d.try_borrow_mut() {
                            d.edited();
                        }
                        on_edit();
                    }
                });
                (Body::Live(editor), view)
            }
        };
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&view)
            .build();
        let header = NoteHeader::new(&scroller, &view);
        header.title().set_text(&stem(rel));
        if probe::requested().is_some() {
            // The leak probe (BURROW_LEAK_PROBE): weak handles on what must die.
            let (b, v, s, h) = (
                view.buffer().downgrade(),
                view.downgrade(),
                scroller.downgrade(),
                header.widget().downgrade(),
            );
            let mut items: Vec<probe::Tracked> = vec![
                ("buffer", Box::new(move || b.upgrade().is_some())),
                ("view", Box::new(move || v.upgrade().is_some())),
                ("scroller", Box::new(move || s.upgrade().is_some())),
                ("header", Box::new(move || h.upgrade().is_some())),
            ];
            if let Body::Live(e) = &body {
                let w = e.downgrade();
                items.push(("editor", Box::new(move || w.upgrade().is_some())));
            }
            probe::track(items);
        }

        let banner = adw::Banner::builder().revealed(false).build();
        match opened.read_only {
            Some(ReadOnly::NotUtf8) => {
                banner.set_title(&gettext(
                    "This note isn't valid UTF-8 text, so Burrow won't edit it.",
                ));
                banner.add_css_class("error");
                banner.set_revealed(true);
            }
            Some(ReadOnly::TooLarge) => {
                banner.set_title(&gettext("This note is too large to edit in Burrow."));
                banner.set_revealed(true);
            }
            None => {}
        }
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .build();
        root.append(&banner);
        root.append(header.widget());

        let pane = Pane {
            rel: rel.to_path_buf(),
            full,
            doc,
            body,
            header,
            banner,
            root,
            loaded,
            raw,
            stuck: false,
            hooks: Rc::new(RefCell::new(LoadHooks::default())),
        };
        pane.defer_load(opened, t0);
        Ok(pane)
    }

    /// G17: load once the empty view has been laid out and painted. The pane
    /// isn't in a window yet, so this waits for it to be mapped, then for the
    /// frame clock's next paint.
    fn defer_load(&self, opened: Opened, t0: Instant) {
        let job = Rc::new(RefCell::new(Some(LoadJob {
            text: opened.text,
            ending: opened.ending,
            body: match &self.body {
                Body::Live(e) => WeakBody::Live(e.downgrade()),
                Body::Plain(v) => WeakBody::Plain(v.downgrade()),
            },
            loaded: self.loaded.clone(),
            raw: self.raw.clone(),
            rel: self.rel.clone(),
            t0,
        })));
        let hooks = self.hooks.clone();
        let arm = {
            let hooks = hooks.clone();
            move |w: &gtk::Widget| {
                let Some(clock) = w.frame_clock() else { return };
                let (job, hooks2) = (job.clone(), hooks.clone());
                let id = clock.connect_after_paint(move |c| {
                    // Once: the first frame with the empty pane in it.
                    hooks2.borrow_mut().disconnect();
                    if let Some(job) = job.borrow_mut().take() {
                        job.run(c);
                    }
                });
                hooks.borrow_mut().clock = Some((clock.downgrade(), id));
            }
        };
        if self.root.is_mapped() {
            arm(self.root.upcast_ref());
        } else {
            let hooks2 = hooks.clone();
            let id = self.root.connect_map(move |w| {
                if let Some((mw, id)) = hooks2.borrow_mut().map.take()
                    && let Some(mw) = mw.upgrade()
                {
                    mw.disconnect(id);
                }
                arm(w.upcast_ref());
            });
            hooks.borrow_mut().map = Some((self.root.upcast_ref::<gtk::Widget>().downgrade(), id));
        }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.root.upcast_ref()
    }

    pub fn rel(&self) -> &Path {
        &self.rel
    }

    /// The note's name: its file name without `.md`.
    pub fn name(&self) -> String {
        stem(&self.rel)
    }

    pub fn header(&self) -> &NoteHeader {
        &self.header
    }

    /// The banner above the note. Task 11 shows the conflict and deleted
    /// banners (E1) here.
    #[allow(dead_code)] // Task 11
    pub fn banner(&self) -> &adw::Banner {
        &self.banner
    }

    pub fn grab_focus(&self) {
        match &self.body {
            Body::Live(e) => {
                e.view().grab_focus();
            }
            Body::Plain(v) => {
                v.grab_focus();
            }
        }
    }

    /// The note was renamed or moved (Task 10, Task 11).
    pub fn set_rel(&mut self, vault: &Vault, rel: &Path) {
        self.rel = rel.to_path_buf();
        self.full = vault.root().join(rel);
        self.doc.borrow_mut().set_path(self.full.clone());
        self.header.title().set_text(&stem(rel));
    }

    /// ED-06 for this window.
    pub fn set_raw(&self, raw: bool) {
        self.raw.set(raw);
        if self.loaded.get()
            && let Body::Live(e) = &self.body
        {
            e.set_raw(raw);
        }
    }

    /// Whether leaving needs the user to decide: a write failed (FILE-04), or
    /// the note can't be written because the file changed or went (Task 11
    /// replaces that with the banners).
    pub fn needs_decision(&self) -> bool {
        let d = self.doc.borrow();
        d.is_dirty() && (d.save_failed() || self.stuck)
    }

    /// The user gave up the unsaved changes (FILE-04 Discard).
    pub fn discard(&mut self) {
        self.doc.borrow_mut().mark_clean();
        self.stuck = false;
    }

    /// FILE-02: save if the note changed. Checks the file against the last
    /// version this pane read or wrote immediately before writing, and never
    /// writes an unchanged note (FILE-03).
    pub fn save(&mut self, vault: &Vault) -> SaveOutcome {
        let Some(text) = self.text_to_save() else {
            return SaveOutcome::Clean;
        };
        let disk = match disk_hash(&self.full) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("burrow: can't read {}: {e}", self.full.display());
                self.doc.borrow_mut().write_failed();
                return SaveOutcome::Failed;
            }
        };
        let step = self.doc.borrow().prepare_save(&text, disk);
        match step {
            SaveStep::Clean | SaveStep::ReadOnly => {
                // An edit that was undone: nothing is unsaved.
                self.doc.borrow_mut().mark_clean();
                self.stuck = false;
                SaveOutcome::Clean
            }
            SaveStep::Write { text, hash } => self.write(vault, &text, hash),
            SaveStep::Conflict => {
                eprintln!(
                    "burrow: {} changed on disk; not saved (Task 11 shows the banner)",
                    self.rel.display()
                );
                self.stuck = true;
                SaveOutcome::Conflict
            }
            SaveStep::Deleted => {
                eprintln!(
                    "burrow: {} is gone from disk; not saved (Task 11 shows the banner)",
                    self.rel.display()
                );
                self.stuck = true;
                SaveOutcome::Deleted
            }
        }
    }

    /// Keep Mine (E1) and re-creating a deleted note: write the buffer
    /// without the disk checks. Task 11 calls this from the banners' buttons,
    /// after `save` returned `Conflict` or `Deleted`.
    #[allow(dead_code)] // Task 11
    pub fn save_forced(&mut self, vault: &Vault) -> SaveOutcome {
        let Some(text) = self.text_to_save() else {
            return SaveOutcome::Clean;
        };
        let step = self.doc.borrow().prepare_forced_save(&text);
        match step {
            SaveStep::Write { text, hash } => self.write(vault, &text, hash),
            _ => SaveOutcome::Clean,
        }
    }

    /// The buffer's text if there is something that may need saving.
    fn text_to_save(&self) -> Option<String> {
        if !self.loaded.get() || !self.doc.borrow().is_dirty() {
            return None;
        }
        match &self.body {
            Body::Live(e) => Some(e.text()),
            Body::Plain(_) => None,
        }
    }

    fn write(&mut self, vault: &Vault, text: &str, hash: ContentHash) -> SaveOutcome {
        match write_note(&self.full, text) {
            Ok(()) => {
                self.doc.borrow_mut().wrote(hash);
                // Before the watcher can see the write (VLT-08).
                vault.note_written(&self.rel, hash);
                self.stuck = false;
                SaveOutcome::Saved
            }
            Err(e) => {
                eprintln!("burrow: can't save {}: {e}", self.full.display());
                self.doc.borrow_mut().write_failed();
                SaveOutcome::Failed
            }
        }
    }
}

/// The note's name: its file name without `.md`.
fn stem(rel: &Path) -> String {
    rel.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

enum WeakBody {
    Live(crate::editor::WeakEditor),
    Plain(glib::WeakRef<gtk::TextView>),
}

/// What the first paint does: load the text.
struct LoadJob {
    text: String,
    ending: LineEnding,
    body: WeakBody,
    loaded: Rc<Cell<bool>>,
    raw: Rc<Cell<bool>>,
    rel: PathBuf,
    t0: Instant,
}

impl LoadJob {
    fn run(self, clock: &gdk::FrameClock) {
        let t_load = Instant::now();
        match &self.body {
            WeakBody::Live(e) => {
                let Some(e) = e.upgrade() else { return };
                e.load(&self.text);
                // After the load, which must keep the file's text exactly
                // (FILE-01).
                e.set_newline(self.ending.newline());
                if self.raw.get() {
                    e.set_raw(true);
                }
            }
            WeakBody::Plain(v) => {
                let Some(v) = v.upgrade() else { return };
                v.buffer().set_text(&self.text);
            }
        }
        self.loaded.set(true);
        if trace_open() {
            // PERF-03: the text is on screen at the next frame's paint.
            let (t0, rel) = (self.t0, self.rel);
            let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;
            let id = Rc::new(Cell::new(None::<glib::SignalHandlerId>));
            let id2 = id.clone();
            let h = clock.connect_after_paint(move |c| {
                if let Some(h) = id2.take() {
                    c.disconnect(h);
                }
                eprintln!(
                    "burrow: open {}: load {load_ms:.1} ms, content frame {:.1} ms after the pane was built",
                    rel.display(),
                    t0.elapsed().as_secs_f64() * 1000.0
                );
            });
            id.set(Some(h));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_hash_tells_changed_from_gone() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("n.md");
        assert_eq!(disk_hash(&f).unwrap(), None);
        std::fs::write(&f, "a").unwrap();
        let a = disk_hash(&f).unwrap();
        assert_eq!(a, Some(content_hash(b"a")));
        std::fs::write(&f, "b").unwrap();
        assert_ne!(disk_hash(&f).unwrap(), a);
        // A folder where a file should be is an error, not "gone".
        assert!(disk_hash(dir.path()).is_err());
    }

    #[test]
    fn names_are_stems() {
        assert_eq!(stem(Path::new("Sub/My note.md")), "My note");
    }
}
```

The load waits for the pane to be mapped and then for the next `after-paint` of its frame clock. `LoadHooks` disconnects both handlers when the pane drops, so a pane replaced before its first frame leaves nothing behind. `BURROW_TRACE_OPEN=1` prints the load time and the time to the content frame.

- [x] **Step 5: The vault: written hashes, the shared slot, `confirm_leave`**

Apply to `crates/burrow/src/app/vault.rs`:
```diff
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index 5d3008d..079497f 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -11,8 +11,11 @@
 //! queued, so sending is always safe, and always `.send(..).ok()`: `emit`
 //! panics once the window has shut down.
 
+use super::dialogs::{UnsavedChoice, unsaved_changes};
 use super::sidebar::TreeStore;
+use super::window::pane::{Pane, PaneSlot};
 use super::window::{NoteWindow, WinInit, WinMsg};
+use burrow_core::fs::ContentHash;
 use burrow_core::vault::state::{self, VaultSettings, VaultState, WindowState};
 use burrow_core::vault::{self, Entry, EntryKind};
 use relm4::adw;
@@ -60,6 +63,8 @@ impl Claims {
 
 struct WinEntry {
     ctl: Controller<NoteWindow>,
+    /// The window's note, shared so `confirm_leave` can save it (FILE-04).
+    slot: PaneSlot,
     /// Kept up to date by the window (`set_window_geometry`): read when the
     /// window has gone, and for the sidebar flag, which only the window knows.
     size: (i32, i32),
@@ -85,6 +90,11 @@ struct Inner {
     /// Windows that closed while quitting, or the last one to close: their
     /// state goes into `state.json` with the windows still open.
     departed: Vec<(WinId, WindowState)>,
+    /// What each note's file held when Burrow last wrote it (VLT-08: the
+    /// watcher ignores events that match).
+    written: HashMap<PathBuf, ContentHash>,
+    /// A leave confirmation (`confirm_leave`) is running.
+    confirming: bool,
 }
 
 #[derive(Clone)]
@@ -119,6 +129,8 @@ impl Vault {
             next_id: 1,
             quitting: false,
             departed: Vec::new(),
+            written: HashMap::new(),
+            confirming: false,
         }))))
     }
 
@@ -249,9 +261,11 @@ impl Vault {
             id
         };
         let state = WindowState { note, ..ws.clone() };
+        let slot: PaneSlot = Rc::default();
         let init = WinInit {
             vault: self.clone(),
             id,
+            slot: slot.clone(),
             note: state.note.clone(),
             state,
         };
@@ -263,6 +277,7 @@ impl Vault {
             id,
             WinEntry {
                 ctl,
+                slot,
                 size: restored_size(&ws),
                 sidebar_shown: ws.sidebar_shown,
             },
@@ -340,8 +355,9 @@ impl Vault {
         glib::idle_add_local_once(move || drop(entry));
     }
 
-    /// Quit or switch vault: every window saves and closes itself (Task 9
-    /// adds the save). The state of the whole session goes to `state.json`
+    /// Quit or switch vault: every window saves and closes itself. Call
+    /// `confirm_leave(None)` first, so a failed save is asked about while
+    /// the window can still stay. The state of the whole session goes to `state.json`
     /// when the last one has gone.
     pub fn close_all(&self) {
         let ids: Vec<WinId> = {
@@ -354,6 +370,73 @@ impl Vault {
         }
     }
 
+    /// Burrow wrote `rel` and the file now hashes to `hash` (VLT-08).
+    pub fn note_written(&self, rel: &Path, hash: ContentHash) {
+        self.0.borrow_mut().written.insert(rel.to_path_buf(), hash);
+    }
+
+    /// The hash of what Burrow last wrote to `rel`, if it has.
+    #[allow(dead_code)] // Task 11's watcher
+    pub fn last_written(&self, rel: &Path) -> Option<ContentHash> {
+        self.0.borrow().written.get(rel).copied()
+    }
+
+    /// FILE-04: save the notes of `wins` (every window if `None`) and, for any
+    /// that can't be saved, ask whether to leave anyway. `true` means go
+    /// ahead: everything is saved, or the user discarded what couldn't be.
+    /// `false` means stay: the user cancelled, or another confirmation is
+    /// already open. Nothing is discarded unless every question was answered
+    /// without a Cancel.
+    pub async fn confirm_leave(&self, wins: Option<&[WinId]>) -> bool {
+        if std::mem::replace(&mut self.0.borrow_mut().confirming, true) {
+            return false;
+        }
+        let ok = self.confirm_leave_inner(wins).await;
+        self.0.borrow_mut().confirming = false;
+        ok
+    }
+
+    async fn confirm_leave_inner(&self, wins: Option<&[WinId]>) -> bool {
+        let targets: Vec<(WinId, PaneSlot, adw::ApplicationWindow)> = self
+            .0
+            .borrow()
+            .windows
+            .iter()
+            .filter(|(id, _)| wins.is_none_or(|w| w.contains(id)))
+            .map(|(id, e)| (*id, e.slot.clone(), e.ctl.widget().clone()))
+            .collect();
+        let mut discards: Vec<PaneSlot> = Vec::new();
+        for (win, slot, window) in targets {
+            loop {
+                // No borrow across the await.
+                let name = {
+                    let mut s = slot.borrow_mut();
+                    let Some(pane) = s.as_mut() else { break };
+                    pane.save(self);
+                    if !pane.needs_decision() {
+                        break;
+                    }
+                    pane.name()
+                };
+                self.present(win);
+                match unsaved_changes(&window, &name).await {
+                    UnsavedChoice::Cancel => return false,
+                    UnsavedChoice::Discard => {
+                        discards.push(slot.clone());
+                        break;
+                    }
+                    UnsavedChoice::TryAgain => {}
+                }
+            }
+        }
+        for slot in discards {
+            if let Some(pane) = slot.borrow_mut().as_mut() {
+                Pane::discard(pane);
+            }
+        }
+        true
+    }
+
     /// A note was shown in a window (the recent list, VLT-04's "most recent
     /// note").
     pub fn note_viewed(&self, note: &Path) {
@@ -479,6 +562,20 @@ mod tests {
         assert_eq!(v.recent_unopened(), Some(PathBuf::from("c.md")));
     }
 
+    #[test]
+    fn written_hashes_are_remembered_per_note() {
+        let dir = tempfile::tempdir().unwrap();
+        let v = vault_in(dir.path());
+        let h = burrow_core::fs::content_hash(b"x");
+        assert_eq!(v.last_written(Path::new("a.md")), None);
+        v.note_written(Path::new("a.md"), h);
+        assert_eq!(v.last_written(Path::new("a.md")), Some(h));
+        assert_eq!(v.last_written(Path::new("b.md")), None);
+        let h2 = burrow_core::fs::content_hash(b"y");
+        v.note_written(Path::new("a.md"), h2);
+        assert_eq!(v.last_written(Path::new("a.md")), Some(h2));
+    }
+
     #[test]
     fn state_json_holds_open_and_departed_windows_in_order() {
         let dir = tempfile::tempdir().unwrap();
```

- [x] **Step 6: The window: pane, autosave, toast, guarded switching, close**

Apply to `crates/burrow/src/app/window/mod.rs`:
```diff
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index e4a133b..ee942ad 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -2,21 +2,25 @@
 //! bar with its folder breadcrumb and the main menu, and one note, or the
 //! empty state.
 //!
-//! Until Task 9 the note is the developer editor: it loads the file and
-//! never saves.
+//! The note is a `pane::Pane`: it loads after its first frame, autosaves
+//! (FILE-02) and is saved before the window or the note goes (FILE-04).
+
+pub mod pane;
 
 use super::sidebar::{Sidebar, SidebarEvent};
 use super::switcher::switcher_button;
 use super::vault::{Vault, WinId, restored_size};
-use crate::editor::LiveEditor;
 use crate::i18n::{gettext, gettext_f};
-use crate::note_header::NoteHeader;
 use burrow_core::vault::state::WindowState;
+use pane::{Pane, PaneSlot, SaveOutcome};
 use relm4::adw::prelude::*;
 use relm4::gtk::{gio, glib};
 use relm4::prelude::*;
 use relm4::{adw, gtk};
+use std::cell::{Cell, RefCell};
 use std::path::{Path, PathBuf};
+use std::rc::Rc;
+use std::time::Duration;
 
 /// NAV-01: the sidebar is 272 px wide.
 const SIDEBAR_WIDTH: f64 = 272.0;
@@ -24,6 +28,8 @@ const SIDEBAR_WIDTH: f64 = 272.0;
 pub struct WinInit {
     pub vault: Vault,
     pub id: WinId,
+    /// The vault also holds this, to save the note without a message.
+    pub slot: PaneSlot,
     pub note: Option<PathBuf>,
     pub state: WindowState,
 }
@@ -53,8 +59,12 @@ pub enum WinMsg {
     SetRaw(bool),
     /// Rename Note… and F2: the title field takes focus (Task 10 renames).
     RenameNote,
-    /// Task 9: the autosave timer.
+    /// FILE-02: the autosave timer ran out.
     Autosave,
+    /// The note was edited: the autosave timer restarts.
+    Edited,
+    /// FILE-04: the failed-save toast's Retry.
+    RetrySave,
     /// close-request, Ctrl+W, or the vault closing every window.
     Close,
     /// The vault's tree changed (renamed, moved, a folder appeared): the
@@ -62,19 +72,16 @@ pub enum WinMsg {
     TreeChanged,
 }
 
-/// The note on show: a fresh editor and header per note (M2: reloading a
-/// shown editor is slow). Task 9 replaces this with `pane::Pane`.
-struct Shown {
-    rel: PathBuf,
-    // Held so the view and buffer live as long as the note is shown.
-    _editor: LiveEditor,
-    _header: NoteHeader,
-}
-
 pub struct NoteWindow {
     id: WinId,
     vault: Vault,
-    shown: Option<Shown>,
+    shown: PaneSlot,
+    toasts: adw::ToastOverlay,
+    /// FILE-04: the persistent "Couldn't save" toast while it is showing.
+    save_toast: Rc<RefCell<Option<adw::Toast>>>,
+    /// FILE-02: the pending autosave timeout. The timeout clears this itself
+    /// when it runs, so a stale id is never removed.
+    autosave: Rc<Cell<Option<glib::SourceId>>>,
     sidebar: Sidebar,
     rename: gio::SimpleAction,
     split: adw::NavigationSplitView,
@@ -298,7 +305,9 @@ impl Component for NoteWindow {
             .max_sidebar_width(SIDEBAR_WIDTH)
             .show_content(true)
             .build();
-        root.set_content(Some(&split));
+        let toasts = adw::ToastOverlay::new();
+        toasts.set_child(Some(&split));
+        root.set_content(Some(&toasts));
 
         // Window actions. Their accelerators are set once, app-wide
         // (`app::run`).
@@ -315,6 +324,7 @@ impl Component for NoteWindow {
         action("back", || WinMsg::Back);
         action("forward", || WinMsg::Forward);
         action("new-note", || WinMsg::NewNote);
+        action("retry-save", || WinMsg::RetrySave);
         // On while a note shows.
         let rename = action("rename-note", || WinMsg::RenameNote);
         rename.set_enabled(false);
@@ -354,15 +364,26 @@ impl Component for NoteWindow {
         });
         root.add_action(&raw);
         let s = sender.clone();
+        let (v, id) = (init.vault.clone(), init.id);
         root.connect_close_request(move |_| {
-            s.input_sender().send(WinMsg::Close).ok();
+            // FILE-04: save first, and ask if that fails. The window closes
+            // from `Close` once that is settled.
+            let (s, v) = (s.clone(), v.clone());
+            glib::spawn_future_local(async move {
+                if v.confirm_leave(Some(&[id])).await {
+                    s.input_sender().send(WinMsg::Close).ok();
+                }
+            });
             glib::Propagation::Stop
         });
 
         let mut model = NoteWindow {
             id: init.id,
             vault: init.vault,
-            shown: None,
+            shown: init.slot,
+            toasts,
+            save_toast: Rc::default(),
+            autosave: Rc::default(),
             sidebar,
             rename,
             split,
@@ -381,23 +402,26 @@ impl Component for NoteWindow {
             model.set_sidebar_shown(false);
         }
         match init.note {
-            Some(rel) if model.show(rel.clone()) => {}
+            Some(rel) if model.show(rel.clone(), &sender) => {}
             _ => model.show_empty(),
         }
         ComponentParts { model, widgets: () }
     }
 
-    fn update(&mut self, msg: WinMsg, _sender: ComponentSender<Self>, root: &Self::Root) {
+    fn update(&mut self, msg: WinMsg, sender: ComponentSender<Self>, root: &Self::Root) {
         if self.closed {
             return;
         }
         match msg {
-            WinMsg::Open(rel) | WinMsg::Sidebar(SidebarEvent::Open(rel)) => self.open(rel),
+            WinMsg::Open(rel) | WinMsg::Sidebar(SidebarEvent::Open(rel)) => {
+                self.open(rel, &sender);
+            }
             // F2 on a note in the tree: open it (unless it is open), then
             // the title.
             WinMsg::Sidebar(SidebarEvent::Rename(rel)) => {
-                self.open(rel);
-                self.focus_title();
+                if self.open(rel, &sender) {
+                    self.focus_title();
+                }
             }
             WinMsg::RenameNote => self.focus_title(),
             WinMsg::Sidebar(SidebarEvent::ExpandedChanged) => {
@@ -405,138 +429,258 @@ impl Component for NoteWindow {
             }
             WinMsg::TreeChanged => {
                 self.sidebar.reapply_expanded();
-                self.sidebar
-                    .select(self.shown.as_ref().map(|s| s.rel.as_path()));
+                self.sidebar.select(self.shown_rel().as_deref());
             }
             WinMsg::OpenInNewWindow(rel) | WinMsg::Sidebar(SidebarEvent::OpenInNewWindow(rel)) => {
                 self.vault.new_window(Some(rel));
             }
             WinMsg::SetRaw(on) => {
-                if let Some(s) = &self.shown {
-                    s._editor.set_raw(on);
+                if let Some(p) = self.shown.borrow().as_ref() {
+                    p.set_raw(on);
                 }
             }
             WinMsg::Renamed(new) => {
-                if let Some(s) = &mut self.shown {
-                    s.rel = new.clone();
-                    s._header.title().set_text(&stem(&new));
-                    self.show_names(Some(&new));
-                    // The vault's claim table follows the note.
-                    self.vault.claim(self.id, &new).ok();
+                if let Some(p) = self.shown.borrow_mut().as_mut() {
+                    p.set_rel(&self.vault, &new);
                 }
+                self.show_names(Some(&new));
+                // The vault's claim table follows the note.
+                self.vault.claim(self.id, &new).ok();
             }
             WinMsg::Back => {
                 // Pop only once the note shows: if another window has it,
                 // the entry stays.
-                if let Some(prev) = self.back.last().cloned() {
-                    let cur = self.shown.as_ref().map(|s| s.rel.clone());
-                    if self.show(prev) {
+                if let Some(prev) = self.back.last().cloned()
+                    && self.leave_ok(&sender, || WinMsg::Back)
+                {
+                    let cur = self.shown_rel();
+                    if self.show(prev, &sender) {
                         self.back.pop();
                         self.forward.extend(cur);
                     }
                 }
             }
             WinMsg::Forward => {
-                if let Some(next) = self.forward.last().cloned() {
-                    let cur = self.shown.as_ref().map(|s| s.rel.clone());
-                    if self.show(next) {
+                if let Some(next) = self.forward.last().cloned()
+                    && self.leave_ok(&sender, || WinMsg::Forward)
+                {
+                    let cur = self.shown_rel();
+                    if self.show(next, &sender) {
                         self.forward.pop();
                         self.back.extend(cur);
                     }
                 }
             }
             WinMsg::ToggleSidebar => self.set_sidebar_shown(!self.sidebar_shown),
+            WinMsg::Edited => self.restart_autosave(&sender),
+            WinMsg::Autosave => self.save_current(),
+            WinMsg::RetrySave => self.save_current(),
             WinMsg::Close => {
-                // Task 9 saves the note here (FILE-02), and a failed save
-                // keeps the window open (FILE-04).
+                // Everything was settled before this message (the close
+                // request and `Vault::confirm_leave` ask about failed
+                // saves), so this save is the last, quiet one.
                 self.closed = true;
+                if let Some(id) = self.autosave.take() {
+                    id.remove();
+                }
+                if let Some(p) = self.shown.borrow_mut().as_mut()
+                    && p.save(&self.vault) != SaveOutcome::Saved
+                    && p.needs_decision()
+                {
+                    eprintln!("burrow: closing {} with unsaved changes", p.rel().display());
+                }
+                *self.shown.borrow_mut() = None;
                 self.vault
                     .set_window_geometry(self.id, root.default_size(), self.sidebar_shown);
                 root.destroy();
                 self.vault.window_closed(self.id);
             }
             // Handled by the tasks that send them.
-            WinMsg::NewNote | WinMsg::ChangedOnDisk | WinMsg::DeletedOnDisk | WinMsg::Autosave => {}
+            WinMsg::NewNote | WinMsg::ChangedOnDisk | WinMsg::DeletedOnDisk => {}
         }
     }
 }
 
 impl NoteWindow {
-    /// Open `rel` in this window, as a step in its history (NAV-07).
-    fn open(&mut self, rel: PathBuf) {
-        if self.shown.as_ref().is_some_and(|s| s.rel == rel) {
-            return;
+    fn shown_rel(&self) -> Option<PathBuf> {
+        self.shown.borrow().as_ref().map(|p| p.rel().to_path_buf())
+    }
+
+    /// Open `rel` in this window, as a step in its history (NAV-07). False if
+    /// it didn't open (already shown, blocked, or open in another window).
+    fn open(&mut self, rel: PathBuf, sender: &ComponentSender<Self>) -> bool {
+        let cur = self.shown_rel();
+        if cur.as_ref() == Some(&rel) {
+            return false;
+        }
+        let again = rel.clone();
+        if !self.leave_ok(sender, move || WinMsg::Open(again)) {
+            // The sidebar already moved its selection to the row clicked.
+            self.sidebar.select(cur.as_deref());
+            return false;
         }
-        let cur = self.shown.as_ref().map(|s| s.rel.clone());
-        if self.show(rel) {
+        if self.show(rel, sender) {
             self.back.extend(cur);
             self.forward.clear();
+            return true;
+        }
+        false
+    }
+
+    /// FILE-02: opening another note saves this one first. True when the
+    /// pane can be replaced: it's saved, clean, or absent. False when it has
+    /// changes that couldn't be written (a failed save, FILE-04): the
+    /// Unsaved Changes dialog is then up, and `redo()` is sent when the user
+    /// has settled it with Discard or a successful Try Again.
+    fn leave_ok(&mut self, sender: &ComponentSender<Self>, redo: impl FnOnce() -> WinMsg) -> bool {
+        self.save_current();
+        let stuck = self
+            .shown
+            .borrow()
+            .as_ref()
+            .is_some_and(Pane::needs_decision);
+        if !stuck {
+            return true;
         }
+        let (vault, id, msg) = (self.vault.clone(), self.id, redo());
+        let s = sender.input_sender().clone();
+        glib::spawn_future_local(async move {
+            if vault.confirm_leave(Some(&[id])).await {
+                s.send(msg).ok();
+            }
+        });
+        false
     }
 
-    /// Show `rel` in a fresh editor. False if another window has the note
-    /// (WIN-01): that window comes to the front and this one stays as it was.
-    fn show(&mut self, rel: PathBuf) -> bool {
+    /// FILE-02: save the shown note now, and show or clear the failed-save
+    /// toast (FILE-04).
+    fn save_current(&mut self) {
+        // The timer is spent or no longer needed.
+        if let Some(id) = self.autosave.take() {
+            id.remove();
+        }
+        let outcome = self
+            .shown
+            .borrow_mut()
+            .as_mut()
+            .map(|p| (p.name(), p.save(&self.vault)));
+        match outcome {
+            Some((name, SaveOutcome::Failed)) => self.show_save_failed(&name),
+            Some((_, SaveOutcome::Saved | SaveOutcome::Clean)) => {
+                // Taken first: `dismiss` runs the toast's own handler, which
+                // borrows the slot too.
+                let toast = self.save_toast.borrow_mut().take();
+                if let Some(t) = toast {
+                    t.dismiss();
+                }
+            }
+            // Task 11 shows the banners for these.
+            _ => {}
+        }
+    }
+
+    /// FILE-04: a persistent toast with Retry. One at a time.
+    fn show_save_failed(&self, name: &str) {
+        if self.save_toast.borrow().is_some() {
+            return;
+        }
+        let toast = adw::Toast::builder()
+            .title(gettext_f("Couldn't save “{name}”", &[("name", name)]))
+            .use_markup(false)
+            .button_label(gettext("Retry"))
+            .action_name("win.retry-save")
+            .timeout(0)
+            .build();
+        let slot = self.save_toast.clone();
+        toast.connect_dismissed(move |_| {
+            slot.borrow_mut().take();
+        });
+        self.toasts.add_toast(toast.clone());
+        *self.save_toast.borrow_mut() = Some(toast);
+    }
+
+    /// FILE-02: one second after the last edit.
+    fn restart_autosave(&mut self, sender: &ComponentSender<Self>) {
+        if let Some(id) = self.autosave.take() {
+            id.remove();
+        }
+        let (slot, s) = (self.autosave.clone(), sender.input_sender().clone());
+        let id = glib::timeout_add_local_once(Duration::from_secs(1), move || {
+            // Gone from the slot before the message is handled, so no later
+            // restart removes a source that has already run.
+            slot.take();
+            s.send(WinMsg::Autosave).ok();
+        });
+        self.autosave.set(Some(id));
+    }
+
+    /// Show `rel` in a fresh pane (the caller saved the old one). False if
+    /// another window has the note (WIN-01), or the file can't be read: the
+    /// window then stays as it was.
+    fn show(&mut self, rel: PathBuf, sender: &ComponentSender<Self>) -> bool {
+        let before = self.shown_rel();
         if let Err(owner) = self.vault.claim(self.id, &rel) {
             self.vault.present(owner);
-            self.sidebar
-                .select(self.shown.as_ref().map(|s| s.rel.as_path()));
+            self.sidebar.select(before.as_deref());
             return false;
         }
-        // Dev editor: load-only. Invalid UTF-8 is Task 9's (read-only).
-        let full = self.vault.root().join(&rel);
-        let text = match std::fs::read(&full) {
-            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
-            Err(e) => {
-                eprintln!("burrow: can't read {}: {e}", full.display());
-                String::new()
-            }
-        };
-        let editor = LiveEditor::new(full.parent().map(PathBuf::from).unwrap_or_default());
-        editor.load(&text);
         let on = self
             .raw
             .state()
             .and_then(|v| v.get::<bool>())
             .unwrap_or(false);
-        if on {
-            editor.set_raw(true);
-        }
-        let view = editor.view().clone();
-        let scroller = gtk::ScrolledWindow::builder()
-            .hscrollbar_policy(gtk::PolicyType::Never)
-            .child(&view)
-            .build();
-        let header = NoteHeader::new(&scroller, &view);
-        header.title().set_text(&stem(&rel));
-        self.content_toolbar.set_content(Some(header.widget()));
+        let s = sender.input_sender().clone();
+        let pane = match Pane::open(&self.vault, &rel, on, move || {
+            s.send(WinMsg::Edited).ok();
+        }) {
+            Ok(p) => p,
+            Err(e) => {
+                eprintln!("burrow: can't read {}: {e}", rel.display());
+                // The claim was taken for a note that never showed: give
+                // the window back the one it still has.
+                match &before {
+                    Some(b) => {
+                        self.vault.claim(self.id, b).ok();
+                    }
+                    None => self.vault.release(self.id),
+                }
+                self.sidebar.select(before.as_deref());
+                self.toasts.add_toast(
+                    adw::Toast::builder()
+                        .title(gettext_f(
+                            "Couldn't open “{name}”",
+                            &[("name", &stem(&rel))],
+                        ))
+                        .use_markup(false)
+                        .build(),
+                );
+                return false;
+            }
+        };
+        self.content_toolbar.set_content(Some(pane.widget()));
         self.vault.note_viewed(&rel);
         self.show_names(Some(&rel));
         self.sidebar.select(Some(&rel));
         self.rename.set_enabled(true);
-        view.grab_focus();
-        // The previous note's editor drops here.
-        self.shown = Some(Shown {
-            rel,
-            _editor: editor,
-            _header: header,
-        });
+        pane.grab_focus();
+        // The previous note's pane drops here, with its editor.
+        *self.shown.borrow_mut() = Some(pane);
         true
     }
 
     /// F2 and Rename Note…: the note's title field takes focus with its text
     /// selected.
     fn focus_title(&self) {
-        if let Some(s) = &self.shown {
-            s._header.title().grab_focus();
-            s._header.title().select_region(0, -1);
+        if let Some(p) = self.shown.borrow().as_ref() {
+            p.header().title().grab_focus();
+            p.header().title().select_region(0, -1);
         }
     }
 
     /// WIN-05: no note, so the empty state.
     fn show_empty(&mut self) {
         self.vault.release(self.id);
-        self.shown = None;
+        *self.shown.borrow_mut() = None;
         self.content_toolbar.set_content(Some(&empty_page(
             &self.vault.root(),
             self.vault.has_notes(),
```

The toast's `dismiss` runs its own `dismissed` handler, which borrows the same slot: take the toast out of the slot first (a `RefCell already borrowed` panic otherwise, found in the container).

- [x] **Step 7: App: confirm before a vault switch or quit (FILE-04, VLT-05), and the leak probe**

Apply to `crates/burrow/src/app/app.rs`:
```diff
diff --git a/crates/burrow/src/app/app.rs b/crates/burrow/src/app/app.rs
index 0b8066d..a598924 100644
--- a/crates/burrow/src/app/app.rs
+++ b/crates/burrow/src/app/app.rs
@@ -67,6 +67,13 @@ impl App {
     /// restore, and then the welcome window, or the previous vault's windows,
     /// go. The new window appears first, so the app never has no window (it
     /// would quit).
+    ///
+    /// Leaving a vault saves every note first and asks about any that can't
+    /// be saved (VLT-05, FILE-04), before the new vault opens: on Cancel the
+    /// old vault stays as it was. That question is async, so a switch
+    /// finishes later, from `switch_vault`. The new vault is scanned before
+    /// the question, so a folder that can't be opened never costs the user
+    /// an answer.
     pub fn open_vault(&mut self, root: PathBuf) {
         // Already open: reopening would replace its live state with a stale
         // scan and close its windows.
@@ -81,8 +88,24 @@ impl App {
                 return;
             }
         };
-        crate::settings::remember_vault(&self.settings, &root);
+        let Some(old) = self.vault.clone() else {
+            self.switch_vault(vault);
+            return;
+        };
+        glib::spawn_future_local(async move {
+            if old.confirm_leave(None).await {
+                with_app(|a| a.switch_vault(vault));
+            }
+        });
+    }
+
+    /// The switch itself, once the old vault (if any) has been settled.
+    fn switch_vault(&mut self, vault: Vault) {
+        crate::settings::remember_vault(&self.settings, &vault.root());
         vault.restore_windows();
+        if let Some(n) = super::probe::requested() {
+            super::probe::run(&vault, n);
+        }
         if let Some(old) = self.vault.replace(vault) {
             old.close_all();
         }
@@ -107,8 +130,22 @@ impl App {
     }
 
     /// Every window saves and closes; the application exits with the last
-    /// one (so each window's save and `state.json` come first, VLT-04).
+    /// one (so each window's save and `state.json` come first, VLT-04). A
+    /// failed save is asked about first (FILE-04): Cancel keeps everything
+    /// open.
     pub fn quit(&mut self) {
+        let Some(vault) = self.vault.clone() else {
+            self.finish_quit();
+            return;
+        };
+        glib::spawn_future_local(async move {
+            if vault.confirm_leave(None).await {
+                with_app(|a| a.finish_quit());
+            }
+        });
+    }
+
+    fn finish_quit(&mut self) {
         if let Some(ctl) = self.welcome.take() {
             ctl.widget().destroy();
         }
```

`crates/burrow/src/app/probe.rs`:
```rust
//! A leak probe for the per-note panes (developer check, not a user feature).
//! `BURROW_LEAK_PROBE=N burrow` switches notes N times in the first window,
//! keeps a weak reference to each pane's editor, buffer, view and header, and
//! prints whether every pane but the one on show was freed (spike findings
//! §6: a leaked pane is a whole editor per note switch).

use super::vault::{Vault, WinId};
use super::window::WinMsg;
use relm4::gtk::glib;
use std::cell::RefCell;
use std::time::Duration;

type Alive = Box<dyn Fn() -> bool>;

/// One tracked object: its kind, and whether it is still alive.
pub type Tracked = (&'static str, Alive);

thread_local! {
    static PANES: RefCell<Vec<Vec<Tracked>>> = const { RefCell::new(Vec::new()) };
}

/// The number of switches to make, if the probe is on.
pub fn requested() -> Option<u32> {
    std::env::var("BURROW_LEAK_PROBE").ok()?.parse().ok()
}

/// Remember one pane's objects.
pub fn track(items: Vec<Tracked>) {
    PANES.with(|p| p.borrow_mut().push(items));
}

/// Objects of every pane but the newest that are still alive, by kind.
fn alive_in_old_panes() -> (usize, Vec<(&'static str, usize)>) {
    PANES.with(|p| {
        let p = p.borrow();
        let old = p.len().saturating_sub(1);
        let mut counts: Vec<(&'static str, usize)> = Vec::new();
        for pane in &p[..old] {
            for (name, alive) in pane {
                let n = usize::from(alive());
                match counts.iter_mut().find(|(k, _)| k == name) {
                    Some(c) => c.1 += n,
                    None => counts.push((name, n)),
                }
            }
        }
        (old, counts)
    })
}

/// Switch notes `switches` times in window 1, then report.
pub fn run(vault: &Vault, switches: u32) {
    let notes = vault.notes();
    if notes.len() < 2 {
        eprintln!("LEAK PROBE: needs at least two notes in the vault");
        return;
    }
    let vault = vault.clone();
    let mut i = 0u32;
    glib::timeout_add_local(Duration::from_millis(60), move || {
        if i < switches {
            // The first note is already open; each step opens the next.
            let note = notes[(i as usize + 1) % notes.len()].clone();
            vault.send(WinId(1), WinMsg::Open(note));
            i += 1;
            return glib::ControlFlow::Continue;
        }
        // Let the last switches settle (idle drops, deferred loads).
        let vault = vault.clone();
        glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            let (old, counts) = alive_in_old_panes();
            let leaked: usize = counts.iter().map(|(_, n)| n).sum();
            eprintln!(
                "LEAK PROBE: {switches} switches, {old} old panes, alive: {counts:?} -> {}",
                if leaked == 0 { "PASS" } else { "FAIL" }
            );
            vault.close_all();
        });
        glib::ControlFlow::Break
    });
}
```

- [x] **Step 8: CSS, i18n, spec decision log, container scripts**

Apply to `crates/burrow/src/style.css` (the error banner is E1's pale tint):
```diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index ca03904..7d22c65 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -43,13 +43,17 @@ textview.burrow-editor > text > selection {
 .md-table label.cell { border-top: 1px solid alpha(@view_fg_color, 0.09); }
 
 /* AdwBanner has no error style in libadwaita 1.10: the welcome window's
-   missing-vault banner (VLT-04) and later error banners use this. */
+   missing-vault banner (VLT-04) and the note banners (FILE-01, VLT-08) use
+   this, drawn as in board E1: a pale error tint with error-coloured text. */
 banner.error > revealer > widget {
-  background-color: @error_bg_color;
-  color: @error_fg_color;
+  background-color: alpha(@error_bg_color, 0.14);
+  color: @error_color;
+}
+banner.error > revealer > widget label.title {
+  color: @error_color;
 }
 banner.error > revealer > widget button {
-  color: @error_fg_color;
+  color: @error_color;
 }
 
 /* The welcome window's description (F3). */
```

Apply to `po/POTFILES`, then run `sh tools/i18n/update-pot.sh` (it regenerates `po/burrow.pot`):
```diff
diff --git a/po/POTFILES b/po/POTFILES
index e74fc0f..51b3300 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -3,6 +3,8 @@ crates/burrow/src/main.rs
 crates/burrow/src/app/mod.rs
 crates/burrow/src/app/app.rs
 crates/burrow/src/app/welcome.rs
+crates/burrow/src/app/dialogs.rs
 crates/burrow/src/app/window/mod.rs
+crates/burrow/src/app/window/pane.rs
 crates/burrow/src/app/sidebar.rs
 crates/burrow/src/app/switcher.rs
```

Apply to `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§20):
```diff
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 43da9f2..99543f5 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -1315,6 +1315,22 @@ with rabbit ears, in `design/icon/`).
   still exists, and the open one.
 - **F2 and Rename Note…** are live from milestone 3 (they focus the title
   field); renaming itself arrives with Task 10. The menu item shows "F2".
+- **Notes in windows (Task 9, milestone 3).** Choices where §5 and §11 are
+  silent:
+  - **Leaving a note whose save failed.** Opening another note in the same
+    window (the tree, Back or Forward) counts as leaving: it saves first,
+    and if that fails it asks the same Unsaved Changes question as closing
+    (FILE-04), so a failed save never loses text by a plain click.
+  - **Conflict or deleted before Task 11's banners.** A save that finds the
+    file changed or gone doesn't write and logs. Leaving then asks the
+    Unsaved Changes question too, since the edits aren't on disk.
+  - **A note over 10 MB** (VLT-01) opens in a plain monospace read-only text
+    view under the info banner. It is never parsed or styled.
+  - **Switching vault or quitting asks per note,** each note that couldn't be
+    saved in turn. Nothing is discarded unless every question was answered
+    without Cancel. Cancel keeps the old vault and all its windows.
+  - **New copy:** a note that can't be read shows a toast "Couldn't open
+    “Name”", and the window keeps its current note.
 
 ## 21. Revision history
```

Apply to `tools/xvfb/common.sh` and `tools/xvfb/app.sh` (`BURROW_PROFILE=release`, `BURROW_APP_ENV`, `BURROW_APP_UID`, and the `sh` and `mtime` actions):
```diff
diff --git a/tools/xvfb/app.sh b/tools/xvfb/app.sh
index 9181cb6..129da4b 100755
--- a/tools/xvfb/app.sh
+++ b/tools/xvfb/app.sh
@@ -19,7 +19,13 @@
 #   shot NAME     whole screen to shots/NAME.png
 #   wshot NAME    the current window to shots/NAME.png
 #   state         print the vault's .burrow/state.json
+#   sh COMMAND    run a shell command in the vault's folder (no ";" in it)
+#   mtime FILE    print FILE's (vault-relative) modification time in ns
 #   alive         print how many burrow processes are running
+# BURROW_APP_UID=65534 runs the app as that user instead of root, which the
+# failed-save checks need: root writes into a chmod 0555 folder regardless.
+# BURROW_APP_ENV="A=1 B=2" adds environment variables for the app
+# (BURROW_TRACE_OPEN=1 prints open timings, BURROW_LEAK_PROBE=N the leak probe).
 # The app's own output goes to shots/NAME.log. The app keeps running unless
 # the actions quit it (key ctrl+q); it is stopped at the end.
 . "$(dirname "$0")/common.sh"
@@ -28,7 +34,7 @@ up
 build
 podman exec "$C" sh -c 'pkill -x burrow || true'
 H=/tmp/app-$NAME
-podman exec -e H="$H" -e SRC="$SRC" -e OTHERS="$OTHERS" "$C" sh -c '
+podman exec -e H="$H" -e SRC="$SRC" -e OTHERS="$OTHERS" -e U="${BURROW_APP_UID:-}" "$C" sh -c '
 set -e
 rm -rf "$H"; mkdir -p "$H/config/glib-2.0/settings" "$H/config/gtk-4.0"
 printf "[Settings]\ngtk-decoration-layout=:close\n" > "$H/config/gtk-4.0/settings.ini"
@@ -39,10 +45,13 @@ if [ -n "$SRC" ]; then
   RECENT="'"'"'$V'"'"'"
   for o in $OTHERS; do cp -r "/src/$o" "$H/$(basename "$o")"; RECENT="$RECENT, '"'"'$H/$(basename "$o")'"'"'"; done
   printf "[tech/benpaulsen/Burrow]\nlast-vault=%s\nrecent-vaults=[%s]\n" "'"'"'$V'"'"'" "$RECENT" > "$H/config/glib-2.0/settings/keyfile"
-fi'
-podman exec -d "$C" sh -c "cd /src && $RUN_ENV HOME=$H XDG_CONFIG_HOME=$H/config XDG_DATA_HOME=$H/data GSETTINGS_BACKEND=keyfile dbus-run-session -- ./target-container/debug/burrow > /src/shots/$NAME.log 2>&1"
-podman exec -e ACTIONS="$ACTIONS" -e NAME="$NAME" -e H="$H" "$C" sh -c '
+fi
+[ -z "$U" ] || chown -R "$U:$U" "$H"'
+RUNAS=""; [ -z "${BURROW_APP_UID:-}" ] || RUNAS="setpriv --reuid=$BURROW_APP_UID --regid=$BURROW_APP_UID --clear-groups"
+podman exec -d "$C" sh -c "cd /src && $RUNAS env $RUN_ENV ${BURROW_APP_ENV:-} HOME=$H XDG_CONFIG_HOME=$H/config XDG_DATA_HOME=$H/data GSETTINGS_BACKEND=keyfile dbus-run-session -- ./target-container/$PROFILE/burrow > /src/shots/$NAME.log 2>&1"
+podman exec -e ACTIONS="$ACTIONS" -e NAME="$NAME" -e H="$H" -e SRC="$SRC" "$C" sh -c '
 export DISPLAY=:99
+V="$H/$(basename "$SRC")"
 timeout 40 sh -c "until xdotool search --onlyvisible --pid \$(pgrep -xo burrow) >/dev/null 2>&1; do sleep 0.2; done" || { echo "no window" >&2; cat /src/shots/$NAME.log >&2; exit 1; }
 timeout 1.5 tail -f /dev/null || true
 wins() { xdotool search --onlyvisible --pid "$(pgrep -xo burrow)" 2>/dev/null | sort -n; }
@@ -61,6 +70,8 @@ echo "$ACTIONS" | tr ";" "\n" | while read -r verb rest; do
     shot) timeout 10 import -window root "/src/shots/$rest.png" ;;
     wshot) timeout 10 import -window "$W" "/src/shots/$rest.png" ;;
     state) cat "$H"/*/.burrow/state.json ;;
+    sh) ( cd "$V" && sh -c "$rest" ) ;;
+    mtime) stat -c "%y %n" "$V/$rest" ;;
     alive) echo "burrow processes: $(pgrep -xc burrow || true)" ;;
     wait) timeout "$rest" tail -f /dev/null || true ;;
     "") ;;
diff --git a/tools/xvfb/common.sh b/tools/xvfb/common.sh
index eb4f958..783650b 100755
--- a/tools/xvfb/common.sh
+++ b/tools/xvfb/common.sh
@@ -7,6 +7,8 @@ C=${BURROW_XVFB_CONTAINER:-burrow-xvfb}
 IMAGE=${BURROW_XVFB_IMAGE:-localhost/burrow-spike-run}
 PROFILE=debug
 CARGO_FLAG=""
+# BURROW_PROFILE=release runs the release build (timings, PERF-03).
+if [ "${BURROW_PROFILE:-}" = release ]; then PROFILE=release; CARGO_FLAG="--release"; fi
 mkdir -p shots
 
 up() {
```

- [x] **Step 9: Build, test, lint**

```sh
cargo fmt --check && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings
```
Expected: all pass.

- [x] **Step 10: Container runs**

Every run below uses `tools/xvfb/app.sh NAME "ACTIONS" VAULT-DIR`. The runs that need a write to fail use `BURROW_APP_UID=65534` (root ignores chmod 0555) and `sh chmod 555 .` in the vault folder.

1. **Opens and the deferred load** (`open1.png`): `tools/xvfb/app.sh open1 "wait 2; wshot open1" target/t9vault`. Alpha shows its title, the rendered heading and "first note", sidebar row Alpha selected.
2. **FILE-03, open and close without editing:** `tools/xvfb/app.sh f03 "sh stat -c '%y %n' *.md; click 100,113; wait 1; click 100,151; wait 1; click 100,75; wait 1; key ctrl+q; wait 1; alive; sh stat -c '%y %n' *.md" target/t9vault`. The two listings are identical and `alive` prints 0. A mixed-line-ending note (Mixed) opened and left gives the same `md5sum`: `click 100,265; wait 1; click 100,75; wait 1; ...; sh md5sum Mixed.md`.
3. **Invalid UTF-8** (`bad2.png`): `click 100,113; wait 1; wshot bad2`. A pale error banner "This note isn't valid UTF-8 text, so Burrow won't edit it.", the title "Bad", the text "bad � bytes". The file is never written.
4. **Over 10 MB** (`huge2.png`): `click 100,227; wait 8; wshot huge2`. A grey info banner "This note is too large to edit in Burrow." and monospace plain text under the title (the title is placed once the main loop has idled, which takes a few seconds for 11 MB).
5. **CRLF typing and autosave:** `click 100,151; wait 1; click 600,300; key ctrl+End; type Zed; key Return; type Q; wait 1.5; sh od -c Beta.md`. The file reads `B e t a \r \n l i n e   t w o \r \n Z e d \r \n Q`. Editing Alpha with `wait 1.5` between the typing and `sh cat Alpha.md` changes the file, and a `cat` straight after typing doesn't (autosave waits 1 s).
6. **Failed save** (`fail-toast.png`, `fail-dialog.png`): `BURROW_APP_UID=65534 tools/xvfb/app.sh fail "sh chmod 555 .; click 600,300; key ctrl+End; type X; wait 1.8; wshot fail-toast; sh cat Alpha.md; key ctrl+q; wait 1; wshot fail-dialog; alive" target/t9vault`. The toast reads "Couldn't save “Alpha”" with **Retry** and a close button; the dialog "Unsaved Changes" / "“Alpha” couldn't be saved." with **Try Again** (blue), **Discard** (red) and **Cancel** at (500,367), (500,423), (500,479); the file is unchanged and `alive` prints 1.
7. **Cancel, then Retry** (`fail1-cancel.png`): after the dialog `click 500,479` leaves the window up (`alive` 1); then `sh chmod 755 .; click 630,708` (Retry) saves, and `cat Alpha.md` ends with `X`.
8. **Try Again while it still fails** (`fail2-again.png`): the dialog appears again; after `chmod 755 .` Try Again saves and the app quits with `X` in the file.
9. **Discard:** `click 500,423` quits with the file unchanged.
10. **Switching notes with a failed save** (`nav-cancel.png`, `nav-discard.png`): `click 100,151` (Beta) shows the dialog; Cancel keeps Alpha selected and shown with the toast; Discard shows Beta and leaves Alpha unchanged.
11. **Vault switch with a failed save** (`sw2-dialog.png`, `sw2-cancelled.png`, `sw2-switched.png`): `BURROW_APP_UID=65534 tools/xvfb/app.sh sw2 "sh chmod 555 .; click 600,300; key ctrl+End; type X; wait 1.8; click 130,28; wait 0.6; click 47,160; wait 1; shot sw2-dialog; click 500,479; wait 1; list; shot sw2-cancelled; click 130,28; wait 0.6; click 47,160; wait 1; click 500,423; wait 2; list; shot sw2-switched" target/t9vault target/t9vault2`. The first `list` shows one window, "Alpha" (Cancel stayed in the old vault, no new window); the second shows one window, "Other" (the old vault's window is gone), and Alpha.md is unchanged.
12. **Leaks, 100 switches:** `BURROW_APP_ENV="BURROW_LEAK_PROBE=100" tools/xvfb/app.sh leak "wait 14" target/t9leak` (`t9leak` holds `r1.md`, `long-5000.md`, `big-1mb.md` and `Alpha.md`), then `grep LEAK shots/leak.log`. Expected: `LEAK PROBE: 100 switches, 100 old panes, alive: [("buffer", 0), ("view", 0), ("scroller", 0), ("header", 0), ("editor", 0)] -> PASS`. With the `NoteHeader` strong capture put back it prints `FAIL` with 100 alive of each widget.
13. **PERF-03, the 1 MB note, release build:** `export BURROW_PROFILE=release; BURROW_APP_ENV="BURROW_TRACE_OPEN=1" tools/xvfb/app.sh perf "wait 1; click 100,113; wait 2; wshot perf-big" target/t9perf` (`t9perf` holds `Alpha.md` and a copy of `big-1mb.md` as `Big.md`), then `grep 'burrow: open' shots/perf.log`. Measured: switching to Big, load 40 to 47 ms, content frame 54 to 67 ms after the pane was built; Big as the first note at launch, 87 to 89 ms (three runs). Under the 200 ms target. `perf-big.png` shows the rendered note.
14. **Developer modes:** `tools/xvfb/run.sh --fidelity target/fixtures/r1.md` (Step 2).

Remove the container when done: `tools/xvfb/down.sh`.

- [x] **Step 11: Commit**

```sh
git add -A crates po tools docs
git commit -m "feat(app): notes in windows, autosave, read-only notes, failed saves (FILE-01, FILE-02, FILE-03, FILE-04, VLT-01, WIN-01, PERF-03)"
```

- [x] **Step 12: Fix round 1 (review findings I1 to I4)**

Apply this diff on top of Step 11's commit (it changes `editor/mod.rs`, `app/window/pane.rs`, `app/window/mod.rs`, `app/vault.rs`, `app/app.rs`, `dev/fidelity.rs`). `RetrySave` drops the old toast first; `Close` with a failed final save re-asks instead of closing; `confirm_leave` loops until a pass asks nothing new; `load` clears the newline conversion; `Pane::reload` and `reload_from_disk` are not edits; `discard` only marks the pane and `show` reloads it from disk if the open that follows fails.
```diff
diff --git a/crates/burrow/src/app/app.rs b/crates/burrow/src/app/app.rs
index a598924..689a8dc 100644
--- a/crates/burrow/src/app/app.rs
+++ b/crates/burrow/src/app/app.rs
@@ -93,6 +93,7 @@ impl App {
             return;
         };
         glib::spawn_future_local(async move {
+            // `false` is Cancel, or another confirmation is already open.
             if old.confirm_leave(None).await {
                 with_app(|a| a.switch_vault(vault));
             }
@@ -139,6 +140,7 @@ impl App {
             return;
         };
         glib::spawn_future_local(async move {
+            // `false` is Cancel, or another confirmation is already open.
             if vault.confirm_leave(None).await {
                 with_app(|a| a.finish_quit());
             }
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index 079497f..4cc9188 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -357,8 +357,8 @@ impl Vault {
 
     /// Quit or switch vault: every window saves and closes itself. Call
     /// `confirm_leave(None)` first, so a failed save is asked about while
-    /// the window can still stay. The state of the whole session goes to `state.json`
-    /// when the last one has gone.
+    /// the window can still stay. The state of the whole session goes to
+    /// `state.json` when the last one has gone.
     pub fn close_all(&self) {
         let ids: Vec<WinId> = {
             let mut b = self.0.borrow_mut();
@@ -386,7 +386,9 @@ impl Vault {
     /// ahead: everything is saved, or the user discarded what couldn't be.
     /// `false` means stay: the user cancelled, or another confirmation is
     /// already open. Nothing is discarded unless every question was answered
-    /// without a Cancel.
+    /// without a Cancel (a discard only marks the pane; whoever keeps it
+    /// reloads it). It repeats until a whole pass asks nothing new, so edits
+    /// made while a dialog was open are asked about too.
     pub async fn confirm_leave(&self, wins: Option<&[WinId]>) -> bool {
         if std::mem::replace(&mut self.0.borrow_mut().confirming, true) {
             return false;
@@ -406,28 +408,38 @@ impl Vault {
             .map(|(id, e)| (*id, e.slot.clone(), e.ctl.widget().clone()))
             .collect();
         let mut discards: Vec<PaneSlot> = Vec::new();
-        for (win, slot, window) in targets {
-            loop {
-                // No borrow across the await.
-                let name = {
-                    let mut s = slot.borrow_mut();
-                    let Some(pane) = s.as_mut() else { break };
-                    pane.save(self);
-                    if !pane.needs_decision() {
-                        break;
-                    }
-                    pane.name()
-                };
-                self.present(win);
-                match unsaved_changes(&window, &name).await {
-                    UnsavedChoice::Cancel => return false,
-                    UnsavedChoice::Discard => {
-                        discards.push(slot.clone());
-                        break;
+        loop {
+            let mut asked = false;
+            for (win, slot, window) in &targets {
+                if discards.iter().any(|d| Rc::ptr_eq(d, slot)) {
+                    continue;
+                }
+                loop {
+                    // No borrow across the await.
+                    let name = {
+                        let mut s = slot.borrow_mut();
+                        let Some(pane) = s.as_mut() else { break };
+                        pane.save(self);
+                        if !pane.needs_decision() {
+                            break;
+                        }
+                        pane.name()
+                    };
+                    asked = true;
+                    self.present(*win);
+                    match unsaved_changes(window, &name).await {
+                        UnsavedChoice::Cancel => return false,
+                        UnsavedChoice::Discard => {
+                            discards.push(slot.clone());
+                            break;
+                        }
+                        UnsavedChoice::TryAgain => {}
                     }
-                    UnsavedChoice::TryAgain => {}
                 }
             }
+            if !asked {
+                break;
+            }
         }
         for slot in discards {
             if let Some(pane) = slot.borrow_mut().as_mut() {
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index ee942ad..abfcd3f 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -370,6 +370,7 @@ impl Component for NoteWindow {
             // from `Close` once that is settled.
             let (s, v) = (s.clone(), v.clone());
             glib::spawn_future_local(async move {
+                // `false` is Cancel, or another confirmation is already open.
                 if v.confirm_leave(Some(&[id])).await {
                     s.input_sender().send(WinMsg::Close).ok();
                 }
@@ -474,21 +475,41 @@ impl Component for NoteWindow {
             WinMsg::ToggleSidebar => self.set_sidebar_shown(!self.sidebar_shown),
             WinMsg::Edited => self.restart_autosave(&sender),
             WinMsg::Autosave => self.save_current(),
-            WinMsg::RetrySave => self.save_current(),
+            WinMsg::RetrySave => {
+                // The toast is being dismissed by its own button: drop it
+                // here, so a second failure always shows a fresh one.
+                let toast = self.save_toast.borrow_mut().take();
+                if let Some(t) = toast {
+                    t.dismiss();
+                }
+                self.save_current();
+            }
             WinMsg::Close => {
                 // Everything was settled before this message (the close
                 // request and `Vault::confirm_leave` ask about failed
                 // saves), so this save is the last, quiet one.
-                self.closed = true;
                 if let Some(id) = self.autosave.take() {
                     id.remove();
                 }
-                if let Some(p) = self.shown.borrow_mut().as_mut()
-                    && p.save(&self.vault) != SaveOutcome::Saved
-                    && p.needs_decision()
-                {
-                    eprintln!("burrow: closing {} with unsaved changes", p.rel().display());
+                let unsaved = self.shown.borrow_mut().as_mut().is_some_and(|p| {
+                    p.save(&self.vault);
+                    p.needs_decision()
+                });
+                if unsaved {
+                    // The final save failed (after the question, or with none
+                    // asked): never close silently. Ask again; the window
+                    // closes when that is settled.
+                    let (vault, id) = (self.vault.clone(), self.id);
+                    let s = sender.input_sender().clone();
+                    glib::spawn_future_local(async move {
+                        // `false` is Cancel, or another confirmation is open.
+                        if vault.confirm_leave(Some(&[id])).await {
+                            s.send(WinMsg::Close).ok();
+                        }
+                    });
+                    return;
                 }
+                self.closed = true;
                 *self.shown.borrow_mut() = None;
                 self.vault
                     .set_window_geometry(self.id, root.default_size(), self.sidebar_shown);
@@ -545,6 +566,7 @@ impl NoteWindow {
         let (vault, id, msg) = (self.vault.clone(), self.id, redo());
         let s = sender.input_sender().clone();
         glib::spawn_future_local(async move {
+            // `false` is Cancel, or another confirmation is already open.
             if vault.confirm_leave(Some(&[id])).await {
                 s.send(msg).ok();
             }
@@ -614,6 +636,17 @@ impl NoteWindow {
         self.autosave.set(Some(id));
     }
 
+    /// The open that followed a Discard didn't happen: the pane stays, so it
+    /// goes back to what is on disk instead of holding text that was given up
+    /// (the next keystroke would save it).
+    fn keep_current(&self) {
+        if let Some(p) = self.shown.borrow_mut().as_mut()
+            && p.is_discarded()
+        {
+            p.reload_from_disk();
+        }
+    }
+
     /// Show `rel` in a fresh pane (the caller saved the old one). False if
     /// another window has the note (WIN-01), or the file can't be read: the
     /// window then stays as it was.
@@ -622,6 +655,7 @@ impl NoteWindow {
         if let Err(owner) = self.vault.claim(self.id, &rel) {
             self.vault.present(owner);
             self.sidebar.select(before.as_deref());
+            self.keep_current();
             return false;
         }
         let on = self
@@ -645,6 +679,7 @@ impl NoteWindow {
                     None => self.vault.release(self.id),
                 }
                 self.sidebar.select(before.as_deref());
+                self.keep_current();
                 self.toasts.add_toast(
                     adw::Toast::builder()
                         .title(gettext_f(
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index bd59f89..64ae037 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -89,6 +89,10 @@ pub struct Pane {
     /// The last save was a `Conflict` or `Deleted`: the edits aren't on disk
     /// and nothing has decided what to do about it yet (Task 11).
     stuck: bool,
+    /// The user chose Discard (FILE-04): the pane still holds the text that
+    /// couldn't be saved, but it won't be written. Cleared when the pane is
+    /// replaced (it drops) or reloaded from disk.
+    discarded: bool,
     hooks: Rc<RefCell<LoadHooks>>,
 }
 
@@ -153,9 +157,7 @@ impl Pane {
                 editor.buffer().connect_changed(move |_| {
                     // The load's own `set_text` is not an edit.
                     if l.get() {
-                        if let Ok(mut d) = d.try_borrow_mut() {
-                            d.edited();
-                        }
+                        d.borrow_mut().edited();
                         on_edit();
                     }
                 });
@@ -222,6 +224,7 @@ impl Pane {
             loaded,
             raw,
             stuck: false,
+            discarded: false,
             hooks: Rc::new(RefCell::new(LoadHooks::default())),
         };
         pane.defer_load(opened, t0);
@@ -334,19 +337,62 @@ impl Pane {
     /// replaces that with the banners).
     pub fn needs_decision(&self) -> bool {
         let d = self.doc.borrow();
-        d.is_dirty() && (d.save_failed() || self.stuck)
+        !self.discarded && d.is_dirty() && (d.save_failed() || self.stuck)
     }
 
-    /// The user gave up the unsaved changes (FILE-04 Discard).
+    /// The user gave up the unsaved changes (FILE-04 Discard). The pane isn't
+    /// made clean, because it may stay on show (the open that follows can
+    /// fail): it just won't write. Whoever keeps the pane calls
+    /// `reload_from_disk`.
     pub fn discard(&mut self) {
-        self.doc.borrow_mut().mark_clean();
+        self.discarded = true;
+    }
+
+    pub fn is_discarded(&self) -> bool {
+        self.discarded
+    }
+
+    /// Replace the text with what is on disk, for a pane that stays on show
+    /// after a Discard. If the file can't be read the discard is withdrawn,
+    /// so the unsaved changes are asked about again.
+    pub fn reload_from_disk(&mut self) {
+        match open_note(&self.full) {
+            Ok(opened) => self.reload(opened),
+            Err(e) => {
+                eprintln!("burrow: can't reload {}: {e}", self.full.display());
+                self.discarded = false;
+            }
+        }
+    }
+
+    /// Put `opened` (the file, re-read) in the editor. It isn't an edit: the
+    /// document takes the new hash and ending and is clean (Task 11's
+    /// Reload uses this too).
+    pub fn reload(&mut self, opened: Opened) {
+        self.loaded.set(false);
+        match &self.body {
+            Body::Live(e) => {
+                e.load(&opened.text);
+                e.set_newline(opened.ending.newline());
+                if self.raw.get() {
+                    e.set_raw(true);
+                }
+            }
+            Body::Plain(v) => v.buffer().set_text(&opened.text),
+        }
+        self.doc.borrow_mut().reloaded(&opened);
         self.stuck = false;
+        self.discarded = false;
+        self.loaded.set(true);
     }
 
     /// FILE-02: save if the note changed. Checks the file against the last
     /// version this pane read or wrote immediately before writing, and never
     /// writes an unchanged note (FILE-03).
     pub fn save(&mut self, vault: &Vault) -> SaveOutcome {
+        if self.discarded {
+            return SaveOutcome::Clean;
+        }
         let Some(text) = self.text_to_save() else {
             return SaveOutcome::Clean;
         };
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index 81b1e7d..c8b9ba1 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -1223,6 +1223,20 @@ fn file_line_endings(r: &mut Report) {
         b.undo();
         (after, ed.text())
     };
+    // A load is verbatim whatever the last `set_newline` said (ED-01), so
+    // a reload can't rewrite a mixed-ending note.
+    {
+        let ed = LiveEditor::new(std::path::PathBuf::new());
+        ed.load("one\r\n");
+        ed.set_newline("\r\n");
+        let mixed = "a\r\nb\nc\r\n";
+        ed.load(mixed);
+        r.check(
+            "a load after set_newline(CRLF) keeps mixed endings byte for byte",
+            ed.text() == mixed,
+            || format!("buffer {:?}", ed.text()),
+        );
+    }
     // Enter: GtkTextView inserts "\n" at the cursor.
     let (after, undone) = run("one\r\ntwo\r\n", "\r\n", &|ed| {
         ed.view().emit_by_name::<()>("insert-at-cursor", &[&"\n"]);
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index 369941b..7368df2 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -466,6 +466,9 @@ impl LiveEditor {
     pub fn load(&self, text: &str) {
         let t = Instant::now();
         let b = &self.inner.buffer;
+        // Loading is verbatim (ED-01): no conversion, whatever `set_newline`
+        // said for the text before. The caller sets it again afterwards.
+        self.inner.ending.set(None);
         self.inner.state.borrow_mut().full_restyle = true;
         // §6.1 G8: replacing tagged text is pathologically slow in GTK (17 s
         // for a fully styled 1 MB note, measured for the plan); clearing the
```
Run: `tools/xvfb/run.sh --fidelity target/fixtures/r1.md | grep -E 'FAIL|mixed endings'` (one PASS line, no FAIL). With `BURROW_APP_UID=65534`: `tools/xvfb/app.sh retry2 "sh chmod 555 .; click 600,300; key ctrl+End; type X; wait 1.8; click 630,708; wait 1; click 630,708; wait 1; wshot retry2" target/t9vault` shows the "Couldn't save “Alpha”" toast still there after the second Retry. Then commit: `git commit -am "fix(app): retry toast, close never silent, verbatim reload, discard deferred (FILE-01, FILE-04)"`.

---

### Task 10: Titles: the title field, New Note, auto-titling and empty notes (NOTE-01 to NOTE-04)

**Files:** Modify `crates/burrow-core/src/title.rs`, `crates/burrow-core/tests/title.rs`, `crates/burrow/src/app/sidebar.rs`, `crates/burrow/src/app/vault.rs`, `crates/burrow/src/app/window/mod.rs`, `crates/burrow/src/app/window/pane.rs`, `crates/burrow/src/note_header.rs`, `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`.

**Interfaces:**
```rust
// burrow-core::title (Task 5): the unused `current` parameter is gone
pub fn auto_title(text: &str, siblings: &[String]) -> String;
pub fn check_rename(new_title: &str, siblings: &[String]) -> Result<(), RenameError>;

// app/vault.rs
pub enum RenameFailure { Invalid(TitleError), Taken, Io(io::Error) }
impl Vault {
    pub fn new_note(&self, folder: &Path) -> io::Result<PathBuf>;           // NOTE-02; "" folder = root
    pub fn rename_note(&self, from: &Path, new_title: &str) -> Result<PathBuf, RenameFailure>; // keeps the auto-titled flag
    pub fn path_renamed(&self, from: &Path, to: &Path);                      // THE entry point for any path change (Task 11 reuses it)
    pub fn is_auto_titled(&self, rel: &Path) -> bool;
    pub fn fix_title(&self, rel: &Path);
        pub fn siblings(&self, rel: &Path) -> io::Result<Vec<String>>;                       // stems of the OTHER notes in rel's folder
    pub fn delete_empty_note(&self, rel: &Path) -> bool;                     // fs::remove_file, only if the file on disk is empty
    pub fn register_sidebar(&self, win: WinId, sidebar: Sidebar);
}
// app/sidebar.rs: Sidebar is Clone; remap_expanded delegates to the pure remap_paths
// note_header.rs
pub enum TitleEvent { Entered, Refused(String), Typing(String), Commit { text: String, explicit: bool } }
// burrow_core::fs::rename_no_replace(from, to) -> io::Result<()>; burrow_core::vault::reprefix(p, from, to) -> Option<PathBuf>
impl NoteHeader { pub fn connect_title(&self, f: impl Fn(TitleEvent) + 'static);
  pub fn set_title(&self, stem: &str, auto: bool); pub fn set_error(&self, msg: Option<&str>); pub fn revert(&self); }
// window: WinMsg::Renamed(PathBuf) is replaced by
//   PathRenamed { from, to }, PathRemoved(PathBuf), Title(u32, TitleEvent)
// Pane::open(vault, rel, raw, on_edit, on_title); Pane::{text, take_retitle, is_blank}
```

**Verification:** container-verified with `tools/xvfb/app.sh` (screenshots `shots/t10a-typed.png`, `t10d-taken.png`, `t10e-forbidden.png`, `t10h-f2note.png`; runs t10a to t10k), plus `cargo test --workspace`, clippy, fmt and `run.sh --fidelity target/fixtures/r1.md`.

Order: `path_renamed` runs `remap_expanded` on every registered sidebar, then `TreeStore::rename` once, then `VaultState::rename_path` (auto-titled set, recent, expanded, windows), the scan, the claims and the written-hash map, then `reapply_expanded` and `select` on every sidebar, then `WinMsg::PathRenamed` to every window (each remaps its history; the owner moves its pane, which updates the `NoteDoc` path), then `save_state`.

- [x] **Step 1: Drop the unused `current` parameter from `auto_title` and `check_rename` (review carry-over from Task 5)**

Apply this diff (the commit's change, unified format):

```diff
diff --git a/crates/burrow-core/src/title.rs b/crates/burrow-core/src/title.rs
index ab55249..2565f03 100644
--- a/crates/burrow-core/src/title.rs
+++ b/crates/burrow-core/src/title.rs
@@ -199,11 +199,10 @@ fn taken_by_sibling(name: &str, siblings: &[String]) -> bool {
 /// The title an auto-titled note should have now: `derive_title(text)`, made
 /// unique among `siblings` (stems of the *other* notes in its folder, never
 /// including the note itself, compared case-insensitively). Idempotent: the
 /// note's own stem is not in `siblings`, so a note already named correctly
-/// gets its own name back. `current` is kept for the caller's symmetry with
-/// [`check_rename`].
-pub fn auto_title(text: &str, _current: &str, siblings: &[String]) -> String {
+/// gets its own name back.
+pub fn auto_title(text: &str, siblings: &[String]) -> String {
     unique_name(&derive_title(text), |n| taken_by_sibling(n, siblings))
 }
 
 #[derive(Clone, Debug, PartialEq, Eq)]
@@ -214,13 +213,9 @@ pub enum RenameError {
 
 /// NOTE-04: validate `new_title`, then refuse a name taken by another note in
 /// the folder (case-insensitive). `siblings` excludes the note itself, so a
 /// case-only rename of the note is legal.
-pub fn check_rename(
-    new_title: &str,
-    _current: &str,
-    siblings: &[String],
-) -> Result<(), RenameError> {
+pub fn check_rename(new_title: &str, siblings: &[String]) -> Result<(), RenameError> {
     validate_title(new_title).map_err(RenameError::Invalid)?;
     if taken_by_sibling(new_title, siblings) {
         return Err(RenameError::Taken);
     }
diff --git a/crates/burrow-core/tests/title.rs b/crates/burrow-core/tests/title.rs
index db68d0b..ccb2502 100644
--- a/crates/burrow-core/tests/title.rs
+++ b/crates/burrow-core/tests/title.rs
@@ -264,64 +264,64 @@ fn s(v: &[&str]) -> Vec<String> {
 
 #[test]
 fn auto_title_is_unique_among_siblings() {
     let sib = s(&["Untitled", "untitled 2", "Plan"]);
-    assert_eq!(auto_title("", "", &sib), "Untitled 3");
-    assert_eq!(auto_title("Plan\nbody", "", &sib), "Plan 2");
-    assert_eq!(auto_title("Fresh", "", &sib), "Fresh");
+    assert_eq!(auto_title("", &sib), "Untitled 3");
+    assert_eq!(auto_title("Plan\nbody", &sib), "Plan 2");
+    assert_eq!(auto_title("Fresh", &sib), "Fresh");
 }
 
 #[test]
 fn auto_title_is_idempotent_and_ignores_itself() {
     // `siblings` never includes the note itself.
     let sib = s(&["Plan", "Other"]);
     // Already named correctly: keeps its own name.
-    assert_eq!(auto_title("Plan 2\nbody", "Plan 2", &sib), "Plan 2");
+    assert_eq!(auto_title("Plan 2\nbody", &sib), "Plan 2");
     // Feeding the result back in changes nothing.
-    let first = auto_title("Plan\nbody", "Plan 2", &sib);
+    let first = auto_title("Plan\nbody", &sib);
     assert_eq!(first, "Plan 2");
-    assert_eq!(auto_title("Plan\nbody", &first, &sib), first);
+    assert_eq!(auto_title("Plan\nbody", &sib), first);
     // A case-only change of its own name is fine.
     let sib = s(&["Other"]);
-    assert_eq!(auto_title("plan\nbody", "Plan", &sib), "plan");
+    assert_eq!(auto_title("plan\nbody", &sib), "plan");
 }
 
 #[test]
 fn auto_title_avoids_a_case_variant_sibling() {
     // "Plan" and "plan" can be two notes on a case-sensitive filesystem.
     let sib = s(&["plan"]);
-    assert_eq!(auto_title("Plan\nbody", "Plan", &sib), "Plan 2");
+    assert_eq!(auto_title("Plan\nbody", &sib), "Plan 2");
 }
 
 #[test]
 fn check_rename_validates_then_checks_siblings() {
     let sib = s(&["Plan", "Other"]);
-    assert_eq!(check_rename("Fresh", "Plan", &sib), Ok(()));
+    assert_eq!(check_rename("Fresh", &sib), Ok(()));
     assert_eq!(
-        check_rename("a/b", "Plan", &sib),
+        check_rename("a/b", &sib),
         Err(RenameError::Invalid(TitleError::InvalidChar('/')))
     );
     assert_eq!(
-        check_rename("", "Plan", &sib),
+        check_rename("", &sib),
         Err(RenameError::Invalid(TitleError::Empty))
     );
-    assert_eq!(check_rename("other", "Plan", &sib), Err(RenameError::Taken));
-    assert_eq!(check_rename("OTHER", "Plan", &sib), Err(RenameError::Taken));
+    assert_eq!(check_rename("other", &sib), Err(RenameError::Taken));
+    assert_eq!(check_rename("OTHER", &sib), Err(RenameError::Taken));
 }
 
 #[test]
 fn check_rename_allows_a_case_only_rename_of_itself() {
     let sib = s(&["Other"]);
-    assert_eq!(check_rename("plan", "Plan", &sib), Ok(()));
-    assert_eq!(check_rename("Plan", "Plan", &sib), Ok(()));
+    assert_eq!(check_rename("plan", &sib), Ok(()));
+    assert_eq!(check_rename("Plan", &sib), Ok(()));
 }
 
 #[test]
 fn check_rename_refuses_a_case_variant_sibling() {
     // Another note "plan" exists next to "Plan": renaming over it would
     // overwrite it.
     let sib = s(&["plan"]);
-    assert_eq!(check_rename("plan", "Plan", &sib), Err(RenameError::Taken));
+    assert_eq!(check_rename("plan", &sib), Err(RenameError::Taken));
 }
 
 #[test]
 fn forbidden_chars_are_refused_as_you_type() {
```

Expect: `cargo test -p burrow-core --test title` passes (35 tests). Task 5's section was updated to the new signatures.

- [x] **Step 2: Sidebar: clonable, a pure `remap_paths` with a unit test, F2 on a folder row swallowed**

Apply this diff (the commit's change, unified format):

```diff
diff --git a/crates/burrow/src/app/sidebar.rs b/crates/burrow/src/app/sidebar.rs
index 5505875..9410713 100644
--- a/crates/burrow/src/app/sidebar.rs
+++ b/crates/burrow/src/app/sidebar.rs
@@ -178,9 +178,8 @@ impl TreeStore {
 
     /// A path appeared (the watcher, or Burrow made it). A folder is scanned,
     /// which also picks up files made in it before its watch existed
     /// (watcher gotcha 1). Hidden names and other file types stay out.
-    #[allow(dead_code)] // Task 11's watcher
     pub fn insert(&self, root: &Path, rel: &Path, is_dir: bool) {
         let hidden = rel
             .components()
             .any(|c| vault::is_hidden_name(c.as_os_str()));
@@ -194,9 +193,8 @@ impl TreeStore {
         }
     }
 
     /// Forget `rel` and, for a folder, everything in it.
-    #[allow(dead_code)] // Task 11's watcher
     pub fn remove(&self, rel: &Path) {
         let Some(item) = self.item(rel) else { return };
         if let Some(store) = self.store_for(rel)
             && let Some(pos) = store.find(&item)
@@ -209,9 +207,8 @@ impl TreeStore {
     /// `from` is now `to` (a rename or a move). The row keeps its object, and
     /// a folder its children; their paths are rewritten under the new prefix.
     /// The row leaves the model for a moment, so every window's folders under
     /// it collapse (G15): the caller re-applies each sidebar's expansion.
-    #[allow(dead_code)] // Tasks 10 and 11
     pub fn rename(&self, from: &Path, to: &Path) {
         if from == to {
             return;
         }
@@ -256,9 +253,9 @@ impl TreeStore {
 pub enum SidebarEvent {
     Open(PathBuf),
     OpenInNewWindow(PathBuf),
     /// F2 with the tree focused: the window opens the note and focuses its
-    /// title (Task 10 renames).
+    /// title.
     Rename(PathBuf),
     /// A folder opened or closed: the window writes the set through to the
     /// vault.
     ExpandedChanged,
@@ -291,8 +288,23 @@ fn apply_expanded(model: &gtk::TreeListModel, expanded: &BTreeSet<PathBuf>) {
         i += 1;
     }
 }
 
+/// Every path in `set` at or under `from` moves under `to`.
+fn remap_paths(set: &mut BTreeSet<PathBuf>, from: &Path, to: &Path) {
+    let moved: Vec<PathBuf> = set
+        .iter()
+        .filter(|p| p.starts_with(from))
+        .cloned()
+        .collect();
+    for p in moved {
+        set.remove(&p);
+        if let Ok(rest) = p.strip_prefix(from) {
+            set.insert(to.join(rest));
+        }
+    }
+}
+
 /// The row showing `rel`, if every folder above it is open.
 fn find_row(model: &gtk::TreeListModel, rel: &Path) -> Option<gtk::TreeListRow> {
     (0..model.n_items())
         .filter_map(|i| model.row(i))
@@ -309,9 +321,11 @@ struct Bound {
     row: glib::WeakRef<gtk::TreeListRow>,
     handler: glib::SignalHandlerId,
 }
 
-/// One window's tree.
+/// One window's tree. Cloning shares the widgets: the vault keeps a clone
+/// per window, so a rename can reach every sidebar (Task 10).
+#[derive(Clone)]
 pub struct Sidebar {
     overlay: gtk::Overlay,
     list: gtk::ListView,
     model: gtk::TreeListModel,
@@ -490,16 +504,23 @@ impl Sidebar {
         let (m, sel, on) = (model.clone(), selection.clone(), on_event.clone());
         keys.connect_key_pressed(move |_, key, _, mods| {
             use gtk::gdk::{Key, ModifierType};
             let mods = mods & gtk::accelerator_get_default_mod_mask();
-            let item = m
-                .row(sel.selected())
-                .as_ref()
-                .and_then(row_item)
-                .filter(|i| !i.is_folder());
-            let Some(rel) = item.map(|i| i.rel()) else {
+            let item = m.row(sel.selected()).as_ref().and_then(row_item);
+            let Some(item) = item else {
                 return glib::Propagation::Proceed;
             };
+            // F2 on a folder row does nothing (renaming folders is M4's):
+            // stopped here, or it would bubble up to the window's own F2 and
+            // rename the open note.
+            if item.is_folder() {
+                return if key == Key::F2 && mods.is_empty() {
+                    glib::Propagation::Stop
+                } else {
+                    glib::Propagation::Proceed
+                };
+            }
+            let rel = item.rel();
             let ev = match (key, mods) {
                 (Key::Return | Key::KP_Enter | Key::ISO_Enter, ModifierType::SHIFT_MASK) => {
                     SidebarEvent::OpenInNewWindow(rel)
                 }
@@ -605,27 +626,14 @@ impl Sidebar {
     }
 
     /// `from` is being renamed to `to`: its open folders follow. Call before
     /// `TreeStore::rename`, then `reapply_expanded` after it.
-    #[allow(dead_code)] // Task 10 and 11 rename and move
     pub fn remap_expanded(&self, from: &Path, to: &Path) {
-        let mut set = self.expanded.borrow_mut();
-        let moved: Vec<PathBuf> = set
-            .iter()
-            .filter(|p| p.starts_with(from))
-            .cloned()
-            .collect();
-        for p in moved {
-            set.remove(&p);
-            if let Ok(rest) = p.strip_prefix(from) {
-                set.insert(to.join(rest));
-            }
-        }
+        remap_paths(&mut self.expanded.borrow_mut(), from, to);
     }
 
     /// NOTE-02: the folder new notes go in: the selected folder, or the
     /// selected note's folder. None at the vault root or with no selection.
-    #[allow(dead_code)] // Task 10's New Note
     pub fn selected_folder(&self) -> Option<PathBuf> {
         let item = self
             .model
             .row(self.selection.selected())
@@ -743,8 +751,20 @@ mod tests {
         t.remove(Path::new("Zed.md"));
         assert_eq!(t.root().n_items(), 3);
     }
 
+    #[test]
+    fn remap_paths_moves_a_folder_and_what_is_under_it() {
+        let mut set: BTreeSet<PathBuf> = ["A".into(), "A/B".into(), "AB".into(), "C".into()].into();
+        remap_paths(&mut set, Path::new("A"), Path::new("X/Y"));
+        let want: BTreeSet<PathBuf> =
+            ["X/Y".into(), "X/Y/B".into(), "AB".into(), "C".into()].into();
+        assert_eq!(set, want);
+        // Nothing under the path: unchanged.
+        remap_paths(&mut set, Path::new("Q"), Path::new("R"));
+        assert_eq!(set, want);
+    }
+
     #[test]
     fn rename_moves_a_row_and_its_subtree() {
         let t = sample();
         let journal = t.item(Path::new("Journal")).unwrap();
```

Expect: `cargo test -p burrow remap_paths` passes. F2 on a folder row is stopped in the tree's capture-phase key handler, so it never bubbles to the window's `win.rename-note`.

- [x] **Step 3: The title field in the note header: filtering, error state, commit and revert events**

Apply this diff (the commit's change, unified format):

```diff
diff --git a/crates/burrow/src/note_header.rs b/crates/burrow/src/note_header.rs
index f8f9169..480466a 100644
--- a/crates/burrow/src/note_header.rs
+++ b/crates/burrow/src/note_header.rs
@@ -8,8 +8,10 @@
 //!   whenever the header's height changes.
 //! - The text view stays the `ScrolledWindow`'s direct child, so large notes
 //!   stay virtualised (PERF-03).
 
+use crate::i18n::{gettext, gettext_f};
+use burrow_core::title::is_forbidden_char;
 use relm4::gtk::{self, glib, prelude::*, subclass::prelude::*};
 use std::cell::{Cell, RefCell};
 use std::rc::Rc;
 
@@ -67,14 +69,99 @@ impl HeaderBox {
             .build()
     }
 }
 
+/// What the title field asks for (NOTE-01).
+#[derive(Clone, Debug, PartialEq, Eq)]
+pub enum TitleEvent {
+    /// The text changed: the window checks it against the folder's notes.
+    Typing(String),
+    /// Enter (`explicit`), or focus leaving the field.
+    Commit { text: String, explicit: bool },
+}
+
+/// `text` without the characters a title can't hold, and those characters
+/// (each once, in the order they appear).
+pub fn strip_forbidden(text: &str) -> (String, Vec<char>) {
+    let mut refused = Vec::new();
+    let clean = text
+        .chars()
+        .filter(|&c| {
+            let bad = is_forbidden_char(c);
+            if bad && !refused.contains(&c) {
+                refused.push(c);
+            }
+            !bad
+        })
+        .collect();
+    (clean, refused)
+}
+
+/// The tooltip for refused characters (NOTE-04).
+fn refused_tooltip(refused: &[char]) -> String {
+    let names: Vec<String> = refused
+        .iter()
+        .map(|c| {
+            if c.is_control() {
+                gettext("line breaks")
+            } else {
+                format!("“{c}”")
+            }
+        })
+        .collect();
+    gettext_f(
+        "{chars} can't be used in a note title",
+        &[("chars", &names.join(" "))],
+    )
+}
+
+type TitleHandler = Rc<dyn Fn(TitleEvent)>;
+
+/// The title field's own state.
+#[derive(Default)]
+struct TitleState {
+    /// The stem the file has now: Esc and a refused commit go back to it.
+    shown: RefCell<String>,
+    /// The text is being set by the program, not typed.
+    programmatic: Cell<bool>,
+    /// The field has focus, so the user may be mid-edit.
+    editing: Cell<bool>,
+    /// A refused paste is being inserted without its bad characters: the
+    /// tooltip that explains it stays.
+    keep_tooltip: Cell<bool>,
+    /// The field is in its error state, with the tooltip.
+    error: Cell<bool>,
+    on_event: RefCell<Option<TitleHandler>>,
+}
+
+impl TitleState {
+    fn emit(&self, ev: TitleEvent) {
+        let f = self.on_event.borrow().clone();
+        if let Some(f) = f {
+            f(ev);
+        }
+    }
+}
+
+/// Put the field back to the stem the file has, without a `Typing` event.
+fn revert(title: &gtk::Entry, st: &TitleState) {
+    st.programmatic.set(true);
+    title.set_text(&st.shown.borrow());
+    st.programmatic.set(false);
+    title.set_tooltip_text(None);
+    if st.error.get() {
+        title.remove_css_class("error");
+        st.error.set(false);
+    }
+}
+
 /// The overlay holding the scrolled editor and the header above it.
 #[derive(Clone)]
 pub struct NoteHeader {
     overlay: gtk::Overlay,
     header: HeaderBox,
     title: gtk::Entry,
+    state: Rc<TitleState>,
 }
 
 impl NoteHeader {
     /// Wrap `scroller`, whose direct child must be `view`.
@@ -97,20 +184,99 @@ impl NoteHeader {
         let title = gtk::Entry::builder()
             .has_frame(false)
             .css_classes(["note-title"])
             .build();
+        let state = Rc::new(TitleState::default());
         // §6.1 G13: focus leaving the title drops its selection (keeping the cursor),
         // or the unfocused GtkText draws it as a grey box. Shift+Tab into
         // the title selects all of it, so this is easy to hit (ED-24).
         let focus = gtk::EventControllerFocus::new();
         // Weak: the controller belongs to the title (M3 spike findings §6).
         let t = title.downgrade();
+        let st = state.clone();
+        focus.connect_enter(move |_| st.editing.set(true));
+        let st = state.clone();
         focus.connect_leave(move |_| {
+            st.editing.set(false);
             let Some(t) = t.upgrade() else { return };
             let pos = t.position();
             t.select_region(pos, pos);
+            if !st.error.get() {
+                t.set_tooltip_text(None);
+            }
+            // NOTE-01: focus leaving commits.
+            let text = t.text().to_string();
+            if text != *st.shown.borrow() {
+                st.emit(TitleEvent::Commit {
+                    text,
+                    explicit: false,
+                });
+            }
         });
         title.add_controller(focus);
+
+        // NOTE-04: forbidden characters are refused as you type. GtkEntry
+        // delegates to a GtkText, which is where the signal runs.
+        if let Some(delegate) = title.delegate() {
+            let (t, st) = (title.downgrade(), state.clone());
+            delegate.connect_insert_text(move |ed, text, pos| {
+                if st.programmatic.get() {
+                    return;
+                }
+                let (clean, refused) = strip_forbidden(text);
+                if refused.is_empty() {
+                    return;
+                }
+                ed.stop_signal_emission_by_name("insert-text");
+                if !clean.is_empty() {
+                    // The `changed` this causes isn't the user moving on.
+                    st.keep_tooltip.set(true);
+                    ed.insert_text(&clean, pos);
+                }
+                let Some(t) = t.upgrade() else { return };
+                if st.error.get() {
+                    return;
+                }
+                t.set_tooltip_text(Some(&refused_tooltip(&refused)));
+                t.trigger_tooltip_query();
+            });
+        }
+        let st = state.clone();
+        title.connect_changed(move |t| {
+            if st.programmatic.get() {
+                return;
+            }
+            // A refusal's tooltip stays until the next edit.
+            if !st.keep_tooltip.take() && !st.error.get() {
+                t.set_tooltip_text(None);
+            }
+            st.emit(TitleEvent::Typing(t.text().to_string()));
+        });
+        // Enter commits.
+        let st = state.clone();
+        title.connect_activate(move |t| {
+            st.emit(TitleEvent::Commit {
+                text: t.text().to_string(),
+                explicit: true,
+            });
+        });
+        // Esc reverts and hands the focus to the body.
+        let keys = gtk::EventControllerKey::new();
+        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
+        let (st, t, body) = (state.clone(), title.downgrade(), view.downgrade());
+        keys.connect_key_pressed(move |_, key, _, mods| {
+            if key != gtk::gdk::Key::Escape || !mods.is_empty() {
+                return glib::Propagation::Proceed;
+            }
+            if let Some(t) = t.upgrade() {
+                revert(&t, &st);
+            }
+            if let Some(b) = body.upgrade() {
+                b.grab_focus();
+            }
+            glib::Propagation::Stop
+        });
+        title.add_controller(keys);
         header.append(&title);
         header.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
         overlay.add_overlay(&header);
 
@@ -144,9 +310,57 @@ impl NoteHeader {
         Self {
             overlay,
             header,
             title,
+            state,
+        }
+    }
+
+    /// Where `TitleEvent`s go (one handler).
+    pub fn connect_title(&self, f: impl Fn(TitleEvent) + 'static) {
+        *self.state.on_event.borrow_mut() = Some(Rc::new(f));
+    }
+
+    /// Show `stem` as the note's title (NOTE-01); `auto` while it follows
+    /// the first line, in the faint colour (NOTE-03, board A3). A field the
+    /// user is typing in keeps their text, but its revert target moves.
+    pub fn set_title(&self, stem: &str, auto: bool) {
+        *self.state.shown.borrow_mut() = stem.to_string();
+        if auto {
+            self.title.add_css_class("dim-label");
+        } else {
+            self.title.remove_css_class("dim-label");
+        }
+        if self.state.editing.get() && self.title.text() != stem {
+            return;
         }
+        self.state.programmatic.set(true);
+        self.title.set_text(stem);
+        self.state.programmatic.set(false);
+        self.set_error(None);
+        self.title.set_tooltip_text(None);
+    }
+
+    /// NOTE-04: the error state with its tooltip, or back to normal.
+    pub fn set_error(&self, message: Option<&str>) {
+        match message {
+            Some(m) => {
+                self.title.add_css_class("error");
+                self.title.set_tooltip_text(Some(m));
+                self.state.error.set(true);
+            }
+            None if self.state.error.get() => {
+                self.title.remove_css_class("error");
+                self.title.set_tooltip_text(None);
+                self.state.error.set(false);
+            }
+            None => {}
+        }
+    }
+
+    /// Put the field back to the note's title.
+    pub fn revert(&self) {
+        revert(&self.title, &self.state);
     }
 
     pub fn widget(&self) -> &gtk::Overlay {
         &self.overlay
@@ -166,4 +380,21 @@ impl NoteHeader {
             None => self.header.append(row),
         }
     }
 }
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+
+    #[test]
+    fn forbidden_characters_are_stripped_and_named_once() {
+        let (clean, refused) = strip_forbidden("a/b:c/d");
+        assert_eq!(clean, "abcd");
+        assert_eq!(refused, ['/', ':']);
+        let (clean, refused) = strip_forbidden("Plain title");
+        assert_eq!(clean, "Plain title");
+        assert!(refused.is_empty());
+        // Line breaks (a paste) go too.
+        assert_eq!(strip_forbidden("one\ntwo"), ("onetwo".into(), vec!['\n']));
+    }
+}
```

Expect: `cargo test -p burrow forbidden_characters` passes. Behaviour is checked in Step 8.

- [x] **Step 4: Pane: title wiring, `text`, `take_retitle`, `is_blank`**

Apply this diff (the commit's change, unified format):

```diff
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index 64ae037..4e8f1f6 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -12,11 +12,12 @@
 use crate::app::probe;
 use crate::app::vault::Vault;
 use crate::editor::LiveEditor;
 use crate::i18n::gettext;
-use crate::note_header::NoteHeader;
+use crate::note_header::{NoteHeader, TitleEvent};
 use burrow_core::doc::{NoteDoc, Opened, ReadOnly, SaveStep, open_note};
 use burrow_core::fs::{ContentHash, LineEnding, content_hash, write_note};
+use burrow_core::title::is_empty_note;
 use relm4::adw;
 use relm4::gtk::{self, gdk, glib, prelude::*};
 use std::cell::{Cell, RefCell};
 use std::io;
@@ -92,8 +93,11 @@ pub struct Pane {
     /// The user chose Discard (FILE-04): the pane still holds the text that
     /// couldn't be saved, but it won't be written. Cleared when the pane is
     /// replaced (it drops) or reloaded from disk.
     discarded: bool,
+    /// A save wrote the file since the window last looked at its auto-title
+    /// (NOTE-03): the title may need to follow the first line.
+    retitle: bool,
     hooks: Rc<RefCell<LoadHooks>>,
 }
 
 impl Drop for Pane {
@@ -119,14 +123,16 @@ fn disk_hash(path: &Path) -> io::Result<Option<ContentHash>> {
 
 impl Pane {
     /// Read the note and build its pane, without loading the text yet (G17).
     /// `Err` if the file can't be read; the caller keeps what it had.
-    /// `on_edit` runs after every edit the user makes (the autosave timer).
+    /// `on_edit` runs after every edit the user makes (the autosave timer);
+    /// `on_title` gets what the title field asks for (NOTE-01).
     pub fn open(
         vault: &Vault,
         rel: &Path,
         raw: bool,
         on_edit: impl Fn() + 'static,
+        on_title: impl Fn(TitleEvent) + 'static,
     ) -> io::Result<Pane> {
         let t0 = Instant::now();
         let full = vault.root().join(rel);
         let opened = open_note(&full)?;
@@ -169,9 +175,10 @@ impl Pane {
             .vexpand(true)
             .child(&view)
             .build();
         let header = NoteHeader::new(&scroller, &view);
-        header.title().set_text(&stem(rel));
+        header.set_title(&stem(rel), vault.is_auto_titled(rel));
+        header.connect_title(on_title);
         if probe::requested().is_some() {
             // The leak probe (BURROW_LEAK_PROBE): weak handles on what must die.
             let (b, v, s, h) = (
                 view.buffer().downgrade(),
@@ -224,8 +231,9 @@ impl Pane {
             loaded,
             raw,
             stuck: false,
             discarded: false,
+            retitle: false,
             hooks: Rc::new(RefCell::new(LoadHooks::default())),
         };
         pane.defer_load(opened, t0);
         Ok(pane)
@@ -318,9 +326,29 @@ impl Pane {
     pub fn set_rel(&mut self, vault: &Vault, rel: &Path) {
         self.rel = rel.to_path_buf();
         self.full = vault.root().join(rel);
         self.doc.borrow_mut().set_path(self.full.clone());
-        self.header.title().set_text(&stem(rel));
+        self.header.set_title(&stem(rel), vault.is_auto_titled(rel));
+    }
+
+    /// The buffer's text, once it has loaded (a plain, too-large note has
+    /// none).
+    pub fn text(&self) -> Option<String> {
+        match &self.body {
+            Body::Live(e) if self.loaded.get() => Some(e.text()),
+            _ => None,
+        }
+    }
+
+    /// Whether a save wrote the file since this was last asked (NOTE-03).
+    pub fn take_retitle(&mut self) -> bool {
+        std::mem::take(&mut self.retitle)
+    }
+
+    /// NOTE-03: the buffer holds nothing (whitespace, no front matter), the
+    /// pane loaded it, and the user hasn't given its text up.
+    pub fn is_blank(&self) -> bool {
+        !self.discarded && self.text().is_some_and(|t| is_empty_note(&t))
     }
 
     /// ED-06 for this window.
     pub fn set_raw(&self, raw: bool) {
@@ -464,8 +492,9 @@ impl Pane {
                 self.doc.borrow_mut().wrote(hash);
                 // Before the watcher can see the write (VLT-08).
                 vault.note_written(&self.rel, hash);
                 self.stuck = false;
+                self.retitle = true;
                 SaveOutcome::Saved
             }
             Err(e) => {
                 eprintln!("burrow: can't save {}: {e}", self.full.display());
```

Expect: Builds with the next steps.

- [x] **Step 5: Vault: `new_note`, `rename_note`, `path_renamed` (the single path-change entry point), `delete_empty_note`, `siblings`, `check_title`, `fix_title`, sidebar registry, tests**

Apply this diff (the commit's change, unified format):

```diff
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index 4cc9188..9e26dd8 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -11,19 +11,21 @@
 //! queued, so sending is always safe, and always `.send(..).ok()`: `emit`
 //! panics once the window has shut down.
 
 use super::dialogs::{UnsavedChoice, unsaved_changes};
-use super::sidebar::TreeStore;
+use super::sidebar::{Sidebar, TreeStore};
 use super::window::pane::{Pane, PaneSlot};
 use super::window::{NoteWindow, WinInit, WinMsg};
 use burrow_core::fs::ContentHash;
+use burrow_core::title::{self, RenameError, TitleError};
 use burrow_core::vault::state::{self, VaultSettings, VaultState, WindowState};
 use burrow_core::vault::{self, Entry, EntryKind};
 use relm4::adw;
 use relm4::gtk::{gio, glib, prelude::*};
 use relm4::prelude::*;
 use std::cell::RefCell;
 use std::collections::{BTreeMap, BTreeSet, HashMap};
+use std::ffi::OsStr;
 use std::io;
 use std::path::{Path, PathBuf};
 use std::rc::Rc;
 
@@ -58,8 +60,66 @@ impl Claims {
 
     fn release(&mut self, win: WinId) {
         self.0.remove(&win);
     }
+
+    /// `from` (a note or a folder) is now `to`: claims at or under it follow.
+    fn renamed(&mut self, from: &Path, to: &Path) {
+        for n in self.0.values_mut() {
+            if let Some(p) = moved(n, from, to) {
+                *n = p;
+            }
+        }
+    }
+
+    /// The note is gone: nobody has it.
+    fn removed(&mut self, note: &Path) {
+        self.0.retain(|_, n| n != note);
+    }
+}
+
+/// `p` re-prefixed if it is `from` or lies under it (component-wise).
+fn moved(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
+    let rest = p.strip_prefix(from).ok()?;
+    Some(if rest.as_os_str().is_empty() {
+        to.to_path_buf()
+    } else {
+        to.join(rest)
+    })
+}
+
+/// Why a rename was refused (NOTE-04).
+#[derive(Debug)]
+pub enum RenameFailure {
+    /// `validate_title` said no. The field only reverts, so the reason is
+    /// for the tests and the log.
+    #[allow(dead_code)]
+    Invalid(TitleError),
+    /// A note with that name (any case) is in the folder.
+    Taken,
+    Io(io::Error),
+}
+
+impl From<RenameError> for RenameFailure {
+    fn from(e: RenameError) -> Self {
+        match e {
+            RenameError::Invalid(e) => RenameFailure::Invalid(e),
+            RenameError::Taken => RenameFailure::Taken,
+        }
+    }
+}
+
+/// The stems of the notes in `dir`, except the file called `except`.
+fn stems_in(dir: &Path, except: Option<&OsStr>) -> Vec<String> {
+    let Ok(read) = std::fs::read_dir(dir) else {
+        return Vec::new();
+    };
+    read.filter_map(Result::ok)
+        .filter(|e| Some(e.file_name().as_os_str()) != except)
+        .map(|e| e.path())
+        .filter(|p| vault::is_note_path(p))
+        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
+        .collect()
 }
 
 struct WinEntry {
     ctl: Controller<NoteWindow>,
@@ -94,8 +154,10 @@ struct Inner {
     /// watcher ignores events that match).
     written: HashMap<PathBuf, ContentHash>,
     /// A leave confirmation (`confirm_leave`) is running.
     confirming: bool,
+    /// Every window's sidebar, so one rename can reach them all (Task 10).
+    sidebars: BTreeMap<WinId, Sidebar>,
 }
 
 #[derive(Clone)]
 pub struct Vault(Rc<RefCell<Inner>>);
@@ -130,8 +192,9 @@ impl Vault {
             quitting: false,
             departed: Vec::new(),
             written: HashMap::new(),
             confirming: false,
+            sidebars: BTreeMap::new(),
         }))))
     }
 
     pub fn root(&self) -> PathBuf {
@@ -147,9 +210,8 @@ impl Vault {
             .unwrap_or_default()
     }
 
     /// The vault's own preferences (`.burrow/settings.json`).
-    #[allow(dead_code)] // read by the settings tasks
     pub fn settings(&self) -> VaultSettings {
         self.0.borrow().settings.clone()
     }
 
@@ -327,12 +389,13 @@ impl Vault {
 
     /// The window has been destroyed: forget it. Its controller is dropped
     /// from an idle, because this runs inside that component's own `update`.
     pub fn window_closed(&self, win: WinId) {
-        let (entry, last) = {
+        let (entry, sidebar, last) = {
             let mut b = self.0.borrow_mut();
             let note = b.claims.0.get(&win).cloned();
             b.claims.release(win);
+            let sidebar = b.sidebars.remove(&win);
             let Some(e) = b.windows.remove(&win) else {
                 return;
             };
             let last = b.windows.is_empty();
@@ -344,16 +407,16 @@ impl Vault {
                     sidebar_shown: e.sidebar_shown,
                 };
                 b.departed.push((win, ws));
             }
-            (e, last)
+            (e, sidebar, last)
         };
         // Quitting writes once, when the last window is gone. Closing one of
         // several writes now, so a crash keeps the others.
         if last || !self.0.borrow().quitting {
             self.save_state();
         }
-        glib::idle_add_local_once(move || drop(entry));
+        glib::idle_add_local_once(move || drop((entry, sidebar)));
     }
 
     /// Quit or switch vault: every window saves and closes itself. Call
     /// `confirm_leave(None)` first, so a failed save is asked about while
@@ -448,8 +511,201 @@ impl Vault {
         }
         true
     }
 
+    /// A window's sidebar, for `path_renamed` and the deletion of empty
+    /// notes to reach. Dropped when the window closes.
+    pub fn register_sidebar(&self, win: WinId, sidebar: Sidebar) {
+        self.0.borrow_mut().sidebars.insert(win, sidebar);
+    }
+
+    /// The stems of the other notes in `rel`'s folder, read from disk
+    /// (NOTE-03's collision rule, NOTE-04).
+    pub fn siblings(&self, rel: &Path) -> Vec<String> {
+        let dir = self
+            .0
+            .borrow()
+            .root
+            .join(rel.parent().unwrap_or(Path::new("")));
+        stems_in(&dir, rel.file_name())
+    }
+
+    /// NOTE-03: the note's title still follows its first line.
+    pub fn is_auto_titled(&self, rel: &Path) -> bool {
+        self.0.borrow().state.auto_titled.contains(rel)
+    }
+
+    /// NOTE-03: the user committed a title, so it is fixed for good.
+    pub fn fix_title(&self, rel: &Path) {
+        if self.0.borrow_mut().state.auto_titled.remove(rel) {
+            self.save_state();
+        }
+    }
+
+    /// NOTE-04: whether `rel` could be called `new_title`.
+    pub fn check_title(&self, rel: &Path, new_title: &str) -> Result<(), RenameFailure> {
+        title::check_rename(new_title, &self.siblings(rel))?;
+        Ok(())
+    }
+
+    /// NOTE-02: a new, empty `Untitled.md` (unique, NOTE-03) in `folder`
+    /// (vault-relative; empty for the root), auto-titled. The file exists
+    /// when this returns.
+    pub fn new_note(&self, folder: &Path) -> io::Result<PathBuf> {
+        let root = self.root();
+        let mut taken = stems_in(&root.join(folder), None);
+        let rel = loop {
+            let name = title::unique_name(title::UNTITLED, |n| {
+                taken.iter().any(|t| t.to_lowercase() == n.to_lowercase())
+            });
+            let rel = folder.join(title::file_name(&name));
+            // `create_new`: never clobbers a note made since the listing.
+            match std::fs::OpenOptions::new()
+                .write(true)
+                .create_new(true)
+                .open(root.join(&rel))
+            {
+                Ok(_) => break rel,
+                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => taken.push(name),
+                Err(e) => return Err(e),
+            }
+        };
+        let tree = {
+            let mut b = self.0.borrow_mut();
+            b.state.auto_titled.insert(rel.clone());
+            b.entries.push(Entry {
+                path: rel.clone(),
+                kind: EntryKind::Note { large: false },
+                symlink: false,
+            });
+            b.tree.clone()
+        };
+        tree.insert(&root, &rel, false);
+        self.save_state();
+        Ok(rel)
+    }
+
+    /// NOTE-04: rename `from` to `new_title` in its folder. On success the
+    /// whole vault knows (`path_renamed`); the note stays auto-titled unless
+    /// the caller `fix_title`s it. No links are rewritten (M4).
+    pub fn rename_note(&self, from: &Path, new_title: &str) -> Result<PathBuf, RenameFailure> {
+        title::check_rename(new_title, &self.siblings(from))?;
+        let ext = from.extension().map_or("md".into(), OsStr::to_string_lossy);
+        let to = from.with_file_name(format!("{new_title}.{ext}"));
+        if to == from {
+            return Ok(to);
+        }
+        let root = self.root();
+        std::fs::rename(root.join(from), root.join(&to)).map_err(RenameFailure::Io)?;
+        self.path_renamed(from, &to);
+        Ok(to)
+    }
+
+    /// The one place a path change goes through (a rename here, an outside
+    /// one in Task 11): `from` (a note or a folder) is now `to`, and the file
+    /// is already there. The tree is renamed once; every sidebar's open
+    /// folders follow it (G15), as do `state.json`, the claims and the
+    /// scan; every window is told, to move its note and its history.
+    pub fn path_renamed(&self, from: &Path, to: &Path) {
+        let (tree, sidebars) = {
+            let b = self.0.borrow();
+            (
+                b.tree.clone(),
+                b.sidebars.values().cloned().collect::<Vec<_>>(),
+            )
+        };
+        // Before the tree moves: collapsing rows must not forget these.
+        for s in &sidebars {
+            s.remap_expanded(from, to);
+        }
+        tree.rename(from, to);
+        {
+            let mut b = self.0.borrow_mut();
+            b.state.rename_path(from, to);
+            for e in &mut b.entries {
+                if let Some(p) = moved(&e.path, from, to) {
+                    e.path = p;
+                }
+            }
+            b.claims.renamed(from, to);
+            let written = std::mem::take(&mut b.written);
+            b.written = written
+                .into_iter()
+                .map(|(p, h)| (moved(&p, from, to).unwrap_or(p), h))
+                .collect();
+        }
+        for s in &sidebars {
+            s.reapply_expanded();
+        }
+        self.reselect_all();
+        let ids: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
+        for id in ids {
+            self.send(
+                id,
+                WinMsg::PathRenamed {
+                    from: from.to_path_buf(),
+                    to: to.to_path_buf(),
+                },
+            );
+        }
+        self.save_state();
+    }
+
+    /// Every sidebar selects its window's note again (a row moved or went).
+    fn reselect_all(&self) {
+        let sel: Vec<(Sidebar, Option<PathBuf>)> = {
+            let b = self.0.borrow();
+            b.sidebars
+                .iter()
+                .map(|(id, s)| (s.clone(), b.claims.0.get(id).cloned()))
+                .collect()
+        };
+        for (s, note) in sel {
+            s.select(note.as_deref());
+        }
+    }
+
+    /// NOTE-03 empty notes: delete `rel` outright (`remove_file`, never the
+    /// trash) if the file holds nothing, and forget it: tree, scan, recent
+    /// list, claims, every window's history. A file that holds anything (a
+    /// save failed and it isn't what the pane shows) is left alone. True if
+    /// it was deleted.
+    pub fn delete_empty_note(&self, rel: &Path) -> bool {
+        let root = self.root();
+        let full = root.join(rel);
+        match std::fs::read(&full) {
+            Ok(bytes) => {
+                if !String::from_utf8(bytes).is_ok_and(|t| title::is_empty_note(&t)) {
+                    return false;
+                }
+            }
+            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
+            Err(_) => return false,
+        }
+        if let Err(e) = std::fs::remove_file(&full)
+            && e.kind() != io::ErrorKind::NotFound
+        {
+            eprintln!("burrow: can't delete {}: {e}", full.display());
+            return false;
+        }
+        let tree = {
+            let mut b = self.0.borrow_mut();
+            b.state.remove_path(rel);
+            b.entries.retain(|e| e.path != rel);
+            b.claims.removed(rel);
+            b.written.remove(rel);
+            b.tree.clone()
+        };
+        tree.remove(rel);
+        self.reselect_all();
+        let ids: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
+        for id in ids {
+            self.send(id, WinMsg::PathRemoved(rel.to_path_buf()));
+        }
+        self.save_state();
+        true
+    }
+
     /// A note was shown in a window (the recent list, VLT-04's "most recent
     /// note").
     pub fn note_viewed(&self, note: &Path) {
         self.0.borrow_mut().state.touch_recent(note);
@@ -611,5 +867,124 @@ mod tests {
         assert_eq!(s.windows[1].width, 700);
         assert!(!s.windows[1].sidebar_shown);
         assert_eq!(s.recent, [PathBuf::from("a.md")]);
     }
+
+    fn write(dir: &Path, rel: &str, text: &str) {
+        let p = dir.join(rel);
+        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
+        std::fs::write(p, text).unwrap();
+    }
+
+    #[test]
+    fn claims_and_moves_follow_a_rename() {
+        let mut c = Claims::default();
+        c.claim(WinId(1), Path::new("A/x.md")).unwrap();
+        c.claim(WinId(2), Path::new("AB/y.md")).unwrap();
+        c.renamed(Path::new("A"), Path::new("Z/Q"));
+        assert_eq!(c.owner(Path::new("Z/Q/x.md")), Some(WinId(1)));
+        assert_eq!(c.owner(Path::new("AB/y.md")), Some(WinId(2)));
+        c.removed(Path::new("AB/y.md"));
+        assert_eq!(c.owner(Path::new("AB/y.md")), None);
+        assert_eq!(
+            moved(Path::new("a/b.md"), Path::new("a"), Path::new("c")),
+            Some(PathBuf::from("c/b.md"))
+        );
+        assert_eq!(moved(Path::new("ab"), Path::new("a"), Path::new("c")), None);
+    }
+
+    #[test]
+    fn a_new_note_is_untitled_unique_and_auto_titled() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "Sub/Untitled.md", "x");
+        let v = vault_in(dir.path());
+        let a = v.new_note(Path::new("")).unwrap();
+        assert_eq!(a, Path::new("Untitled.md"));
+        assert_eq!(std::fs::read(dir.path().join(&a)).unwrap(), b"");
+        assert!(v.is_auto_titled(&a));
+        // Case-insensitive collision, in the folder asked for.
+        write(dir.path(), "untitled 2.md", "");
+        let b = v.new_note(Path::new("")).unwrap();
+        assert_eq!(b, Path::new("Untitled 3.md"));
+        let c = v.new_note(Path::new("Sub")).unwrap();
+        assert_eq!(c, Path::new("Sub/Untitled 2.md"));
+        assert!(v.tree().contains(&c));
+        assert!(v.notes().contains(&c));
+        // It is in state.json.
+        assert!(state::load_state(dir.path()).auto_titled.contains(&c));
+        // A folder that isn't there: an error, nothing made.
+        assert!(v.new_note(Path::new("Nope")).is_err());
+    }
+
+    #[test]
+    fn rename_moves_the_file_and_everything_that_names_it() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "body");
+        write(dir.path(), "Plan.md", "p");
+        let v = vault_in(dir.path());
+        v.note_viewed(Path::new("a.md"));
+        v.claim(WinId(1), Path::new("a.md")).unwrap();
+        v.0.borrow_mut().state.auto_titled.insert("a.md".into());
+        // Refused: invalid, taken (any case), and nothing moved.
+        assert!(matches!(
+            v.rename_note(Path::new("a.md"), "a/b"),
+            Err(RenameFailure::Invalid(_))
+        ));
+        assert!(matches!(
+            v.rename_note(Path::new("a.md"), "plan"),
+            Err(RenameFailure::Taken)
+        ));
+        assert!(dir.path().join("a.md").exists());
+        // Renamed.
+        let to = v.rename_note(Path::new("a.md"), "Fresh").unwrap();
+        assert_eq!(to, Path::new("Fresh.md"));
+        assert_eq!(std::fs::read(dir.path().join("Fresh.md")).unwrap(), b"body");
+        assert!(!dir.path().join("a.md").exists());
+        assert!(v.tree().contains(&to) && !v.tree().contains(Path::new("a.md")));
+        assert!(v.notes().contains(&to));
+        assert_eq!(v.0.borrow().claims.owner(&to), Some(WinId(1)));
+        let st = state::load_state(dir.path());
+        assert_eq!(st.recent, [PathBuf::from("Fresh.md")]);
+        assert!(st.auto_titled.contains(Path::new("Fresh.md")));
+        // A case-only rename of itself is fine.
+        assert_eq!(v.rename_note(&to, "fresh").unwrap(), Path::new("fresh.md"));
+        // Same name: nothing to do.
+        assert_eq!(
+            v.rename_note(Path::new("fresh.md"), "fresh").unwrap(),
+            Path::new("fresh.md")
+        );
+    }
+
+    #[test]
+    fn a_committed_title_is_fixed() {
+        let dir = tempfile::tempdir().unwrap();
+        let v = vault_in(dir.path());
+        let n = v.new_note(Path::new("")).unwrap();
+        v.fix_title(&n);
+        assert!(!v.is_auto_titled(&n));
+        assert!(state::load_state(dir.path()).auto_titled.is_empty());
+    }
+
+    #[test]
+    fn only_an_empty_file_is_deleted_and_it_is_forgotten() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "full.md", "text");
+        write(dir.path(), "front.md", "---\na: 1\n---\n");
+        let v = vault_in(dir.path());
+        let n = v.new_note(Path::new("")).unwrap();
+        v.note_viewed(&n);
+        v.claim(WinId(1), &n).unwrap();
+        assert!(v.delete_empty_note(&n));
+        assert!(!dir.path().join(&n).exists());
+        assert!(!v.tree().contains(&n));
+        assert!(!v.notes().contains(&n));
+        assert_eq!(v.0.borrow().claims.owner(&n), None);
+        let st = state::load_state(dir.path());
+        assert!(st.recent.is_empty() && st.auto_titled.is_empty());
+        // Whitespace only counts as empty; anything else stays.
+        write(dir.path(), "blank.md", " \n\n");
+        assert!(v.delete_empty_note(Path::new("blank.md")));
+        assert!(!v.delete_empty_note(Path::new("full.md")));
+        assert!(!v.delete_empty_note(Path::new("front.md")));
+        assert!(dir.path().join("full.md").exists() && dir.path().join("front.md").exists());
+    }
 }
```

Expect: `cargo test -p burrow` passes (53 tests): claims and moves follow a rename, a new note is unique and auto-titled, a rename moves the file and everything that names it, a committed title is fixed, only an empty file is deleted.

- [x] **Step 6: Window: `WinMsg::{PathRenamed, PathRemoved, Title}`, new note, retitle on save, blank-note deletion on leave and close, title events**

Apply this diff (the commit's change, unified format):

```diff
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index abfcd3f..f08ad43 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -8,11 +8,13 @@
 pub mod pane;
 
 use super::sidebar::{Sidebar, SidebarEvent};
 use super::switcher::switcher_button;
-use super::vault::{Vault, WinId, restored_size};
+use super::vault::{RenameFailure, Vault, WinId, restored_size};
 use crate::i18n::{gettext, gettext_f};
-use burrow_core::vault::state::WindowState;
+use crate::note_header::TitleEvent;
+use burrow_core::title;
+use burrow_core::vault::state::{NewNotesIn, WindowState};
 use pane::{Pane, PaneSlot, SaveOutcome};
 use relm4::adw::prelude::*;
 use relm4::gtk::{gio, glib};
 use relm4::prelude::*;
@@ -41,12 +43,21 @@ pub struct WinInit {
 pub enum WinMsg {
     /// Show this note here.
     Open(PathBuf),
     OpenInNewWindow(PathBuf),
-    /// Task 10: New Note (Ctrl+N).
+    /// NOTE-02: New Note (Ctrl+N, the buttons).
     NewNote,
-    /// The vault saw this window's note renamed or moved (Task 11).
-    Renamed(PathBuf),
+    /// The vault renamed or moved a note or a folder (`Vault::path_renamed`):
+    /// this window's note and history follow.
+    PathRenamed {
+        from: PathBuf,
+        to: PathBuf,
+    },
+    /// The vault deleted an empty note: it leaves this window's history.
+    PathRemoved(PathBuf),
+    /// The title field of the pane with this serial (a message from a pane
+    /// that has since been replaced is ignored).
+    Title(u32, TitleEvent),
     /// Task 11: the note changed on disk, or was deleted.
     ChangedOnDisk,
     DeletedOnDisk,
     Sidebar(SidebarEvent),
@@ -56,9 +67,9 @@ pub enum WinMsg {
     /// F9.
     ToggleSidebar,
     /// Ctrl+M (ED-06), for this window only.
     SetRaw(bool),
-    /// Rename Note… and F2: the title field takes focus (Task 10 renames).
+    /// Rename Note… and F2: the title field takes focus.
     RenameNote,
     /// FILE-02: the autosave timer ran out.
     Autosave,
     /// The note was edited: the autosave timer restarts.
@@ -94,8 +105,10 @@ pub struct NoteWindow {
     raw: gio::SimpleAction,
     back: Vec<PathBuf>,
     forward: Vec<PathBuf>,
     closed: bool,
+    /// Counts the panes this window has made, to tell their messages apart.
+    serial: u32,
 }
 
 /// The note's name: its file name without `.md`.
 fn stem(rel: &Path) -> String {
@@ -234,8 +247,9 @@ impl Component for NoteWindow {
         let s = sender.clone();
         let sidebar = Sidebar::new(&init.vault.tree(), &init.vault.expanded(), move |ev| {
             s.input_sender().send(WinMsg::Sidebar(ev)).ok();
         });
+        init.vault.register_sidebar(init.id, sidebar.clone());
         let toggle = gtk::Button::builder()
             .icon_name("sidebar-show-symbolic")
             .tooltip_text(gettext("Hide Sidebar"))
             .action_name("win.toggle-sidebar")
@@ -397,8 +411,9 @@ impl Component for NoteWindow {
             raw,
             back: Vec::new(),
             forward: Vec::new(),
             closed: false,
+            serial: 0,
         };
         if !init.state.sidebar_shown {
             model.set_sidebar_shown(false);
         }
@@ -439,16 +454,16 @@ impl Component for NoteWindow {
                 if let Some(p) = self.shown.borrow().as_ref() {
                     p.set_raw(on);
                 }
             }
-            WinMsg::Renamed(new) => {
-                if let Some(p) = self.shown.borrow_mut().as_mut() {
-                    p.set_rel(&self.vault, &new);
-                }
-                self.show_names(Some(&new));
-                // The vault's claim table follows the note.
-                self.vault.claim(self.id, &new).ok();
+            WinMsg::PathRenamed { from, to } => self.apply_renamed(&from, &to),
+            WinMsg::PathRemoved(gone) => {
+                self.back.retain(|p| *p != gone);
+                self.forward.retain(|p| *p != gone);
             }
+            WinMsg::NewNote => self.new_note(&sender),
+            WinMsg::Title(serial, ev) if serial == self.serial => self.title_event(ev),
+            WinMsg::Title(..) => {}
             WinMsg::Back => {
                 // Pop only once the note shows: if another window has it,
                 // the entry stays.
                 if let Some(prev) = self.back.last().cloned()
@@ -494,8 +509,12 @@ impl Component for NoteWindow {
                 let unsaved = self.shown.borrow_mut().as_mut().is_some_and(|p| {
                     p.save(&self.vault);
                     p.needs_decision()
                 });
+                if !unsaved {
+                    // NOTE-03: the title follows the last edit.
+                    self.retitle();
+                }
                 if unsaved {
                     // The final save failed (after the question, or with none
                     // asked): never close silently. Ask again; the window
                     // closes when that is settled.
@@ -509,16 +528,21 @@ impl Component for NoteWindow {
                     });
                     return;
                 }
                 self.closed = true;
+                // NOTE-03: an empty note doesn't outlive its window.
+                let blank = self.blank_current();
                 *self.shown.borrow_mut() = None;
+                if let Some(rel) = blank {
+                    self.vault.delete_empty_note(&rel);
+                }
                 self.vault
                     .set_window_geometry(self.id, root.default_size(), self.sidebar_shown);
                 root.destroy();
                 self.vault.window_closed(self.id);
             }
             // Handled by the tasks that send them.
-            WinMsg::NewNote | WinMsg::ChangedOnDisk | WinMsg::DeletedOnDisk => {}
+            WinMsg::ChangedOnDisk | WinMsg::DeletedOnDisk => {}
         }
     }
 }
 
@@ -598,8 +622,169 @@ impl NoteWindow {
             }
             // Task 11 shows the banners for these.
             _ => {}
         }
+        self.retitle();
+    }
+
+    /// NOTE-03: the note was written, so an auto-titled note's name follows
+    /// its first line. Silent: no toast, no links to rewrite. Never touches
+    /// a fixed note, and does nothing unless a save wrote the file.
+    fn retitle(&mut self) {
+        let (rel, text) = {
+            let mut shown = self.shown.borrow_mut();
+            let Some(p) = shown.as_mut() else { return };
+            if !p.take_retitle() {
+                return;
+            }
+            let Some(text) = p.text() else { return };
+            (p.rel().to_path_buf(), text)
+        };
+        if !self.vault.is_auto_titled(&rel) {
+            return;
+        }
+        let want = title::auto_title(&text, &self.vault.siblings(&rel));
+        if want == stem(&rel) {
+            return;
+        }
+        match self.vault.rename_note(&rel, &want) {
+            Ok(to) => self.apply_renamed(&rel, &to),
+            Err(e) => eprintln!("burrow: can't retitle {}: {e:?}", rel.display()),
+        }
+    }
+
+    /// The shown note when it is an auto-titled one with nothing in it
+    /// (NOTE-03): the one to delete when it goes.
+    fn blank_current(&self) -> Option<PathBuf> {
+        let shown = self.shown.borrow();
+        let p = shown.as_ref()?;
+        (p.is_blank() && self.vault.is_auto_titled(p.rel())).then(|| p.rel().to_path_buf())
+    }
+
+    /// `from` is now `to` (the vault has moved everything else): this
+    /// window's note and history follow. Safe to run twice.
+    fn apply_renamed(&mut self, from: &Path, to: &Path) {
+        let remap = |list: &mut Vec<PathBuf>| {
+            for p in list.iter_mut() {
+                if let Ok(rest) = p.strip_prefix(from) {
+                    *p = if rest.as_os_str().is_empty() {
+                        to.to_path_buf()
+                    } else {
+                        to.join(rest)
+                    };
+                }
+            }
+        };
+        remap(&mut self.back);
+        remap(&mut self.forward);
+        if let Some(cur) = self.shown_rel()
+            && let Ok(rest) = cur.strip_prefix(from)
+        {
+            let new = if rest.as_os_str().is_empty() {
+                to.to_path_buf()
+            } else {
+                to.join(rest)
+            };
+            if let Some(p) = self.shown.borrow_mut().as_mut() {
+                p.set_rel(&self.vault, &new);
+            }
+            self.show_names(Some(&new));
+        }
+    }
+
+    /// NOTE-02: a new note in the sidebar's folder, here.
+    fn new_note(&mut self, sender: &ComponentSender<Self>) {
+        if !self.leave_ok(sender, || WinMsg::NewNote) {
+            return;
+        }
+        let folder = match self.vault.settings().new_notes_in {
+            NewNotesIn::VaultRoot => PathBuf::new(),
+            NewNotesIn::CurrentFolder => self.sidebar.selected_folder().unwrap_or_default(),
+        };
+        let cur = self.shown_rel();
+        match self.vault.new_note(&folder) {
+            Ok(rel) => {
+                if self.show(rel.clone(), sender) {
+                    self.back.extend(cur);
+                    self.forward.clear();
+                } else {
+                    self.vault.delete_empty_note(&rel);
+                }
+            }
+            Err(e) => {
+                eprintln!("burrow: can't create a note in {}: {e}", folder.display());
+                self.toasts.add_toast(
+                    adw::Toast::builder()
+                        .title(gettext("Couldn't create a note"))
+                        .use_markup(false)
+                        .build(),
+                );
+            }
+        }
+    }
+
+    /// NOTE-01, NOTE-04: what the title field asks for.
+    fn title_event(&mut self, ev: TitleEvent) {
+        let Some(rel) = self.shown_rel() else { return };
+        let header = match self.shown.borrow().as_ref() {
+            Some(p) => p.header().clone(),
+            None => return,
+        };
+        let taken = gettext("A note with this name already exists");
+        match ev {
+            TitleEvent::Typing(text) => match self.vault.check_title(&rel, &text) {
+                Err(RenameFailure::Taken) => header.set_error(Some(&taken)),
+                _ => header.set_error(None),
+            },
+            TitleEvent::Commit { text, explicit } => {
+                let body = |w: &Self| {
+                    if let Some(p) = w.shown.borrow().as_ref() {
+                        p.grab_focus();
+                    }
+                };
+                if text == stem(&rel) {
+                    // Enter on the title as it is keeps it for good.
+                    if explicit {
+                        self.vault.fix_title(&rel);
+                        if let Some(p) = self.shown.borrow().as_ref() {
+                            header.set_title(&p.name(), false);
+                        }
+                        body(self);
+                    }
+                    return;
+                }
+                match self.vault.rename_note(&rel, &text) {
+                    Ok(to) => {
+                        self.vault.fix_title(&to);
+                        self.apply_renamed(&rel, &to);
+                        if explicit {
+                            body(self);
+                        }
+                    }
+                    // Enter on a taken name stays in the field to be fixed;
+                    // leaving it reverts.
+                    Err(RenameFailure::Taken) if explicit => header.set_error(Some(&taken)),
+                    Err(e) => {
+                        header.revert();
+                        if let RenameFailure::Io(e) = &e {
+                            eprintln!("burrow: can't rename {}: {e}", rel.display());
+                            self.toasts.add_toast(
+                                adw::Toast::builder()
+                                    .title(gettext_f(
+                                        "Couldn't rename “{name}”",
+                                        &[("name", &stem(&rel))],
+                                    ))
+                                    .use_markup(false)
+                                    .build(),
+                            );
+                        }
+                        if explicit {
+                            body(self);
+                        }
+                    }
+                }
+            }
+        }
     }
 
     /// FILE-04: a persistent toast with Retry. One at a time.
     fn show_save_failed(&self, name: &str) {
@@ -663,11 +848,21 @@ impl NoteWindow {
             .state()
             .and_then(|v| v.get::<bool>())
             .unwrap_or(false);
         let s = sender.input_sender().clone();
-        let pane = match Pane::open(&self.vault, &rel, on, move || {
-            s.send(WinMsg::Edited).ok();
-        }) {
+        let s2 = s.clone();
+        let serial = self.serial.wrapping_add(1);
+        let pane = match Pane::open(
+            &self.vault,
+            &rel,
+            on,
+            move || {
+                s.send(WinMsg::Edited).ok();
+            },
+            move |ev| {
+                s2.send(WinMsg::Title(serial, ev)).ok();
+            },
+        ) {
             Ok(p) => p,
             Err(e) => {
                 eprintln!("burrow: can't read {}: {e}", rel.display());
                 // The claim was taken for a note that never showed: give
@@ -691,16 +886,23 @@ impl NoteWindow {
                 );
                 return false;
             }
         };
+        // NOTE-03: the note being left, if it is empty, goes once the new
+        // one shows (a failed open leaves it in place).
+        let blank = self.blank_current();
+        self.serial = serial;
         self.content_toolbar.set_content(Some(pane.widget()));
         self.vault.note_viewed(&rel);
         self.show_names(Some(&rel));
         self.sidebar.select(Some(&rel));
         self.rename.set_enabled(true);
         pane.grab_focus();
         // The previous note's pane drops here, with its editor.
         *self.shown.borrow_mut() = Some(pane);
+        if let Some(old) = blank {
+            self.vault.delete_empty_note(&old);
+        }
         true
     }
 
     /// F2 and Rename Note…: the note's title field takes focus with its text
```

Expect: `cargo build -p burrow`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check` are clean.

- [x] **Step 7: Spec decision log (§20)**

Apply this diff (the commit's change, unified format):

```diff
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 99543f5..3616d31 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -1313,9 +1313,10 @@ with rabbit ears, in `design/icon/`).
   closes every window of the old vault (each saves first), rather than
   re-using the current window. The switcher lists recent vaults whose folder
   still exists, and the open one.
 - **F2 and Rename Note…** are live from milestone 3 (they focus the title
-  field); renaming itself arrives with Task 10. The menu item shows "F2".
+  field) and rename, from Task 10. The menu item shows "F2". F2 with a
+  folder row selected does nothing (renaming folders is M4's).
 - **Notes in windows (Task 9, milestone 3).** Choices where §5 and §11 are
   silent:
   - **Leaving a note whose save failed.** Opening another note in the same
     window (the tree, Back or Forward) counts as leaving: it saves first,
@@ -1330,8 +1331,21 @@ with rabbit ears, in `design/icon/`).
     saved in turn. Nothing is discarded unless every question was answered
     without Cancel. Cancel keeps the old vault and all its windows.
   - **New copy:** a note that can't be read shows a toast "Couldn't open
     “Name”", and the window keeps its current note.
+- **Titles (Task 10, milestone 3).** Choices where NOTE-01 to NOTE-04 are
+  silent:
+  - **Taken names are flagged as you type** (error state and tooltip), not
+    only on Enter. Enter on a taken name stays in the field; focus leaving
+    with a taken or invalid name reverts it. Enter on an invalid name
+    reverts it.
+  - **Enter on a title that hasn't changed fixes it** (an explicit
+    commit); focus leaving without a change doesn't.
+  - **Auto-title runs after any save that wrote the file** (autosave, leaving
+    the note, closing, quitting) and never when nothing was written.
+  - **An empty note is deleted only if the file on disk is empty too,** so a
+    failed save can't take content with it.
+  - **A refused character's tooltip stays until the next edit.**
 
 ## 21. Revision history
 
 - **Rev 1** (2026-11-08): first complete draft.
```

Expect: Same commit as the code (AGENTS.md).

- [x] **Step 8: Fix round 1 (review: no overwrite, refusal feedback, fail-closed, shared reprefix)**

Apply this diff on top of Steps 1 to 7 (it adds `burrow_core::fs::rename_no_replace` with `libc = "0.2"` in burrow-core, `burrow_core::vault::reprefix`, the accessible invalid state and description, the refused-character toast, the sibling cache for a title focus session, title trimming, `Vault::siblings` returning `io::Result`, retitle from the written text, and tests). `libc` is added to burrow-core rather than burrow, because the helper lives in core.

```diff
diff --git a/crates/burrow-core/Cargo.toml b/crates/burrow-core/Cargo.toml
index 6ae68fe..66f4d47 100644
--- a/crates/burrow-core/Cargo.toml
+++ b/crates/burrow-core/Cargo.toml
@@ -6,8 +6,9 @@ edition.workspace = true
 license.workspace = true
 rust-version.workspace = true
 
 [dependencies]
+libc = "0.2"
 comrak = { version = "0.59.0", default-features = false }
 notify = "8.2.2"
 notify-debouncer-full = "0.7.0"
 regex = "1"
diff --git a/crates/burrow-core/src/fs.rs b/crates/burrow-core/src/fs.rs
index d4e16ad..bf7f8d3 100644
--- a/crates/burrow-core/src/fs.rs
+++ b/crates/burrow-core/src/fs.rs
@@ -174,4 +174,50 @@ pub fn write_note(path: &Path, contents: &str) -> io::Result<()> {
         Err(e) => return Err(e),
     };
     write_atomic(&target, contents)
 }
+
+/// Rename `from` to `to` without ever replacing something already at `to`
+/// (NOTE-04). `ErrorKind::AlreadyExists` if `to` is taken. A rename that
+/// only changes the case of the name (`from` and `to` equal ignoring case)
+/// is a plain `rename`: `RENAME_NOREPLACE` would refuse it on a
+/// case-folding filesystem, where `to` is `from` itself.
+///
+/// Uses `renameat2(RENAME_NOREPLACE)`, which is atomic. Where the kernel or
+/// the filesystem lacks it (`EINVAL`, `ENOSYS`) it falls back to checking
+/// `to` first, which leaves a small window.
+pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
+    use std::ffi::CString;
+    use std::os::unix::ffi::OsStrExt;
+    let case_only = from.parent() == to.parent()
+        && from.file_name().map(|n| n.to_string_lossy().to_lowercase())
+            == to.file_name().map(|n| n.to_string_lossy().to_lowercase());
+    if case_only {
+        return fs::rename(from, to);
+    }
+    let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
+    let (cf, ct) = (c(from)?, c(to)?);
+    // SAFETY: both are valid NUL-terminated paths that outlive the call.
+    let rc = unsafe {
+        libc::renameat2(
+            libc::AT_FDCWD,
+            cf.as_ptr(),
+            libc::AT_FDCWD,
+            ct.as_ptr(),
+            libc::RENAME_NOREPLACE,
+        )
+    };
+    if rc == 0 {
+        return Ok(());
+    }
+    let err = io::Error::last_os_error();
+    match err.raw_os_error() {
+        Some(libc::EEXIST) => Err(io::ErrorKind::AlreadyExists.into()),
+        Some(libc::EINVAL | libc::ENOSYS) => {
+            if fs::symlink_metadata(to).is_ok() {
+                return Err(io::ErrorKind::AlreadyExists.into());
+            }
+            fs::rename(from, to)
+        }
+        _ => Err(err),
+    }
+}
diff --git a/crates/burrow-core/src/vault/mod.rs b/crates/burrow-core/src/vault/mod.rs
index 27fbd2f..4d882bb 100644
--- a/crates/burrow-core/src/vault/mod.rs
+++ b/crates/burrow-core/src/vault/mod.rs
@@ -41,8 +41,19 @@ fn has_extension(p: &Path, matches: impl Fn(&str) -> bool) -> bool {
     p.extension().and_then(OsStr::to_str).is_some_and(matches)
 }
 
 /// Extension exactly `md`, in any case (`.MD` counts, `.markdown` doesn't).
+/// `p` re-prefixed from `from` onto `to` if it is `from` or lies under it
+/// (component-wise: "ab" is not under "a").
+pub fn reprefix(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
+    let rest = p.strip_prefix(from).ok()?;
+    Some(if rest.as_os_str().is_empty() {
+        to.to_path_buf()
+    } else {
+        to.join(rest)
+    })
+}
+
 pub fn is_note_path(p: &Path) -> bool {
     has_extension(p, |e| e.eq_ignore_ascii_case("md"))
 }
 
diff --git a/crates/burrow-core/src/vault/state.rs b/crates/burrow-core/src/vault/state.rs
index e55d792..5820844 100644
--- a/crates/burrow-core/src/vault/state.rs
+++ b/crates/burrow-core/src/vault/state.rs
@@ -6,8 +6,9 @@ use std::io;
 use std::path::{Component, Path, PathBuf};
 
 use serde::{Deserialize, Serialize};
 
+use super::reprefix;
 use crate::fs::write_atomic;
 
 /// Maximum number of entries kept in `VaultState::recent`.
 pub const RECENT_CAP: usize = 50;
@@ -67,18 +68,8 @@ pub struct VaultState {
     pub expanded: BTreeSet<PathBuf>,
     pub recent: Vec<PathBuf>,
 }
 
-/// Re-prefix `p` if it is `from` or lies under it (component-wise).
-fn reprefix(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
-    let rest = p.strip_prefix(from).ok()?;
-    Some(if rest.as_os_str().is_empty() {
-        to.to_path_buf()
-    } else {
-        to.join(rest)
-    })
-}
-
 /// A stored path must be relative and free of `..` and root components.
 fn is_safe(p: &Path) -> bool {
     !p.as_os_str().is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))
 }
diff --git a/crates/burrow-core/tests/fs.rs b/crates/burrow-core/tests/fs.rs
index 0c038e6..2235fd2 100644
--- a/crates/burrow-core/tests/fs.rs
+++ b/crates/burrow-core/tests/fs.rs
@@ -227,4 +227,35 @@ fn write_note_creates_a_missing_file() {
     let path = dir.path().join("fresh.md");
     write_note(&path, "hi").unwrap();
     assert_eq!(std::fs::read_to_string(&path).unwrap(), "hi");
 }
+
+#[test]
+fn rename_no_replace_moves_and_refuses_to_overwrite() {
+    let dir = tempfile::tempdir().unwrap();
+    let (a, b) = (dir.path().join("a.md"), dir.path().join("b.md"));
+    std::fs::write(&a, "A").unwrap();
+    rename_no_replace(&a, &b).unwrap();
+    assert!(!a.exists());
+    assert_eq!(std::fs::read(&b).unwrap(), b"A");
+    // A target that appeared after any earlier check: refused, both intact.
+    std::fs::write(&a, "new").unwrap();
+    let err = rename_no_replace(&a, &b).unwrap_err();
+    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
+    assert_eq!(std::fs::read(&a).unwrap(), b"new");
+    assert_eq!(std::fs::read(&b).unwrap(), b"A");
+    // A dangling symlink at the target counts as taken too.
+    let l = dir.path().join("l.md");
+    std::os::unix::fs::symlink("nowhere", &l).unwrap();
+    assert!(rename_no_replace(&a, &l).is_err());
+    assert_eq!(std::fs::read(&a).unwrap(), b"new");
+}
+
+#[test]
+fn rename_no_replace_allows_a_case_only_rename() {
+    let dir = tempfile::tempdir().unwrap();
+    let (a, b) = (dir.path().join("plan.md"), dir.path().join("Plan.md"));
+    std::fs::write(&a, "x").unwrap();
+    rename_no_replace(&a, &b).unwrap();
+    assert_eq!(std::fs::read(&b).unwrap(), b"x");
+    assert!(!a.exists());
+}
diff --git a/crates/burrow/src/app/sidebar.rs b/crates/burrow/src/app/sidebar.rs
index 9410713..b2679b4 100644
--- a/crates/burrow/src/app/sidebar.rs
+++ b/crates/burrow/src/app/sidebar.rs
@@ -297,10 +297,10 @@ fn remap_paths(set: &mut BTreeSet<PathBuf>, from: &Path, to: &Path) {
         .cloned()
         .collect();
     for p in moved {
         set.remove(&p);
-        if let Ok(rest) = p.strip_prefix(from) {
-            set.insert(to.join(rest));
+        if let Some(n) = vault::reprefix(&p, from, to) {
+            set.insert(n);
         }
     }
 }
 
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index 9e26dd8..d63ef34 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -64,9 +64,9 @@ impl Claims {
 
     /// `from` (a note or a folder) is now `to`: claims at or under it follow.
     fn renamed(&mut self, from: &Path, to: &Path) {
         for n in self.0.values_mut() {
-            if let Some(p) = moved(n, from, to) {
+            if let Some(p) = vault::reprefix(n, from, to) {
                 *n = p;
             }
         }
     }
@@ -76,18 +76,8 @@ impl Claims {
         self.0.retain(|_, n| n != note);
     }
 }
 
-/// `p` re-prefixed if it is `from` or lies under it (component-wise).
-fn moved(p: &Path, from: &Path, to: &Path) -> Option<PathBuf> {
-    let rest = p.strip_prefix(from).ok()?;
-    Some(if rest.as_os_str().is_empty() {
-        to.to_path_buf()
-    } else {
-        to.join(rest)
-    })
-}
-
 /// Why a rename was refused (NOTE-04).
 #[derive(Debug)]
 pub enum RenameFailure {
     /// `validate_title` said no. The field only reverts, so the reason is
@@ -107,19 +97,26 @@ impl From<RenameError> for RenameFailure {
         }
     }
 }
 
-/// The stems of the notes in `dir`, except the file called `except`.
-fn stems_in(dir: &Path, except: Option<&OsStr>) -> Vec<String> {
-    let Ok(read) = std::fs::read_dir(dir) else {
-        return Vec::new();
-    };
-    read.filter_map(Result::ok)
-        .filter(|e| Some(e.file_name().as_os_str()) != except)
-        .map(|e| e.path())
-        .filter(|p| vault::is_note_path(p))
-        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
-        .collect()
+/// The stems of the notes in `dir`, except the file called `except`. An
+/// unreadable folder is an error: callers refuse rather than guess it is
+/// empty.
+fn stems_in(dir: &Path, except: Option<&OsStr>) -> io::Result<Vec<String>> {
+    let mut stems = Vec::new();
+    for e in std::fs::read_dir(dir)? {
+        let e = e?;
+        if Some(e.file_name().as_os_str()) == except {
+            continue;
+        }
+        let p = e.path();
+        if vault::is_note_path(&p)
+            && let Some(stem) = p.file_stem()
+        {
+            stems.push(stem.to_string_lossy().into_owned());
+        }
+    }
+    Ok(stems)
 }
 
 struct WinEntry {
     ctl: Controller<NoteWindow>,
@@ -519,9 +516,9 @@ impl Vault {
     }
 
     /// The stems of the other notes in `rel`'s folder, read from disk
     /// (NOTE-03's collision rule, NOTE-04).
-    pub fn siblings(&self, rel: &Path) -> Vec<String> {
+    pub fn siblings(&self, rel: &Path) -> io::Result<Vec<String>> {
         let dir = self
             .0
             .borrow()
             .root
@@ -540,20 +537,14 @@ impl Vault {
             self.save_state();
         }
     }
 
-    /// NOTE-04: whether `rel` could be called `new_title`.
-    pub fn check_title(&self, rel: &Path, new_title: &str) -> Result<(), RenameFailure> {
-        title::check_rename(new_title, &self.siblings(rel))?;
-        Ok(())
-    }
-
     /// NOTE-02: a new, empty `Untitled.md` (unique, NOTE-03) in `folder`
     /// (vault-relative; empty for the root), auto-titled. The file exists
     /// when this returns.
     pub fn new_note(&self, folder: &Path) -> io::Result<PathBuf> {
         let root = self.root();
-        let mut taken = stems_in(&root.join(folder), None);
+        let mut taken = stems_in(&root.join(folder), None)?;
         let rel = loop {
             let name = title::unique_name(title::UNTITLED, |n| {
                 taken.iter().any(|t| t.to_lowercase() == n.to_lowercase())
             });
@@ -587,16 +578,23 @@ impl Vault {
     /// NOTE-04: rename `from` to `new_title` in its folder. On success the
     /// whole vault knows (`path_renamed`); the note stays auto-titled unless
     /// the caller `fix_title`s it. No links are rewritten (M4).
     pub fn rename_note(&self, from: &Path, new_title: &str) -> Result<PathBuf, RenameFailure> {
-        title::check_rename(new_title, &self.siblings(from))?;
+        title::check_rename(new_title, &self.siblings(from).map_err(RenameFailure::Io)?)?;
         let ext = from.extension().map_or("md".into(), OsStr::to_string_lossy);
         let to = from.with_file_name(format!("{new_title}.{ext}"));
         if to == from {
             return Ok(to);
         }
         let root = self.root();
-        std::fs::rename(root.join(from), root.join(&to)).map_err(RenameFailure::Io)?;
+        // Never replaces: a note made since the sibling check is refused.
+        burrow_core::fs::rename_no_replace(&root.join(from), &root.join(&to)).map_err(|e| {
+            if e.kind() == io::ErrorKind::AlreadyExists {
+                RenameFailure::Taken
+            } else {
+                RenameFailure::Io(e)
+            }
+        })?;
         self.path_renamed(from, &to);
         Ok(to)
     }
 
@@ -621,17 +619,17 @@ impl Vault {
         {
             let mut b = self.0.borrow_mut();
             b.state.rename_path(from, to);
             for e in &mut b.entries {
-                if let Some(p) = moved(&e.path, from, to) {
+                if let Some(p) = vault::reprefix(&e.path, from, to) {
                     e.path = p;
                 }
             }
             b.claims.renamed(from, to);
             let written = std::mem::take(&mut b.written);
             b.written = written
                 .into_iter()
-                .map(|(p, h)| (moved(&p, from, to).unwrap_or(p), h))
+                .map(|(p, h)| (vault::reprefix(&p, from, to).unwrap_or(p), h))
                 .collect();
         }
         for s in &sidebars {
             s.reapply_expanded();
@@ -671,8 +669,12 @@ impl Vault {
     /// it was deleted.
     pub fn delete_empty_note(&self, rel: &Path) -> bool {
         let root = self.root();
         let full = root.join(rel);
+        // Read and remove back to back. A write between the two (another
+        // program, since Burrow's own save is on this thread) could still
+        // be lost; the window is microseconds, and the file was empty a
+        // moment ago.
         match std::fs::read(&full) {
             Ok(bytes) => {
                 if !String::from_utf8(bytes).is_ok_and(|t| title::is_empty_note(&t)) {
                     return false;
@@ -885,12 +887,11 @@ mod tests {
         assert_eq!(c.owner(Path::new("AB/y.md")), Some(WinId(2)));
         c.removed(Path::new("AB/y.md"));
         assert_eq!(c.owner(Path::new("AB/y.md")), None);
         assert_eq!(
-            moved(Path::new("a/b.md"), Path::new("a"), Path::new("c")),
+            vault::reprefix(Path::new("a/b.md"), Path::new("a"), Path::new("c")),
             Some(PathBuf::from("c/b.md"))
         );
-        assert_eq!(moved(Path::new("ab"), Path::new("a"), Path::new("c")), None);
     }
 
     #[test]
     fn a_new_note_is_untitled_unique_and_auto_titled() {
@@ -986,5 +987,46 @@ mod tests {
         assert!(!v.delete_empty_note(Path::new("full.md")));
         assert!(!v.delete_empty_note(Path::new("front.md")));
         assert!(dir.path().join("full.md").exists() && dir.path().join("front.md").exists());
     }
+
+    #[test]
+    fn a_folder_rename_moves_every_set_that_names_it() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "A/B/n.md", "n");
+        write(dir.path(), "A/m.md", "m");
+        write(dir.path(), "AB/k.md", "k");
+        let v = vault_in(dir.path());
+        {
+            let mut b = v.0.borrow_mut();
+            b.state.expanded = ["A".into(), "A/B".into(), "AB".into()].into();
+            b.state.auto_titled = ["A/m.md".into(), "AB/k.md".into()].into();
+        }
+        v.note_viewed(Path::new("A/B/n.md"));
+        v.claim(WinId(1), Path::new("A/B/n.md")).unwrap();
+        std::fs::rename(dir.path().join("A"), dir.path().join("Z")).unwrap();
+        v.path_renamed(Path::new("A"), Path::new("Z"));
+        let st = state::load_state(dir.path());
+        let want = |l: &[&str]| l.iter().map(PathBuf::from).collect::<BTreeSet<_>>();
+        assert_eq!(st.expanded, want(&["Z", "Z/B", "AB"]));
+        assert_eq!(st.auto_titled, want(&["Z/m.md", "AB/k.md"]));
+        assert_eq!(st.recent, [PathBuf::from("Z/B/n.md")]);
+        assert_eq!(
+            v.0.borrow().claims.owner(Path::new("Z/B/n.md")),
+            Some(WinId(1))
+        );
+        assert!(v.tree().contains(Path::new("Z/B/n.md")));
+        assert!(!v.tree().contains(Path::new("A/m.md")));
+        assert!(v.notes().contains(&PathBuf::from("Z/m.md")));
+    }
+
+    #[test]
+    fn an_unreadable_folder_refuses_instead_of_guessing() {
+        let dir = tempfile::tempdir().unwrap();
+        let v = vault_in(dir.path());
+        assert!(v.siblings(Path::new("Gone/x.md")).is_err());
+        assert!(matches!(
+            v.rename_note(Path::new("Gone/x.md"), "y"),
+            Err(RenameFailure::Io(_))
+        ));
+    }
 }
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index f08ad43..9281a7f 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -12,8 +12,9 @@ use super::switcher::switcher_button;
 use super::vault::{RenameFailure, Vault, WinId, restored_size};
 use crate::i18n::{gettext, gettext_f};
 use crate::note_header::TitleEvent;
 use burrow_core::title;
+use burrow_core::vault::reprefix;
 use burrow_core::vault::state::{NewNotesIn, WindowState};
 use pane::{Pane, PaneSlot, SaveOutcome};
 use relm4::adw::prelude::*;
 use relm4::gtk::{gio, glib};
@@ -107,8 +108,22 @@ pub struct NoteWindow {
     forward: Vec<PathBuf>,
     closed: bool,
     /// Counts the panes this window has made, to tell their messages apart.
     serial: u32,
+    /// The other notes' names in the shown note's folder, read when the
+    /// title field takes focus and used while it is typed in.
+    siblings: Option<(PathBuf, Vec<String>)>,
+    /// The "can't be used" toast while it is up: a new one replaces it.
+    char_toast: Option<adw::Toast>,
+}
+
+/// `list` with every path at or under `from` moved under `to`.
+fn remap_history(list: &mut [PathBuf], from: &Path, to: &Path) {
+    for p in list.iter_mut() {
+        if let Some(n) = reprefix(p, from, to) {
+            *p = n;
+        }
+    }
 }
 
 /// The note's name: its file name without `.md`.
 fn stem(rel: &Path) -> String {
@@ -412,8 +427,10 @@ impl Component for NoteWindow {
             back: Vec::new(),
             forward: Vec::new(),
             closed: false,
             serial: 0,
+            siblings: None,
+            char_toast: None,
         };
         if !init.state.sidebar_shown {
             model.set_sidebar_shown(false);
         }
@@ -629,21 +646,23 @@ impl NoteWindow {
     /// NOTE-03: the note was written, so an auto-titled note's name follows
     /// its first line. Silent: no toast, no links to rewrite. Never touches
     /// a fixed note, and does nothing unless a save wrote the file.
     fn retitle(&mut self) {
+        // From the text the save wrote, never the buffer: a later save that
+        // failed leaves text on screen that isn't on disk.
         let (rel, text) = {
             let mut shown = self.shown.borrow_mut();
             let Some(p) = shown.as_mut() else { return };
-            if !p.take_retitle() {
-                return;
-            }
-            let Some(text) = p.text() else { return };
+            let Some(text) = p.take_retitle() else { return };
             (p.rel().to_path_buf(), text)
         };
         if !self.vault.is_auto_titled(&rel) {
             return;
         }
-        let want = title::auto_title(&text, &self.vault.siblings(&rel));
+        let Ok(siblings) = self.vault.siblings(&rel) else {
+            return;
+        };
+        let want = title::auto_title(&text, &siblings);
         if want == stem(&rel) {
             return;
         }
         match self.vault.rename_note(&rel, &want) {
@@ -662,29 +681,14 @@ impl NoteWindow {
 
     /// `from` is now `to` (the vault has moved everything else): this
     /// window's note and history follow. Safe to run twice.
     fn apply_renamed(&mut self, from: &Path, to: &Path) {
-        let remap = |list: &mut Vec<PathBuf>| {
-            for p in list.iter_mut() {
-                if let Ok(rest) = p.strip_prefix(from) {
-                    *p = if rest.as_os_str().is_empty() {
-                        to.to_path_buf()
-                    } else {
-                        to.join(rest)
-                    };
-                }
-            }
-        };
-        remap(&mut self.back);
-        remap(&mut self.forward);
+        remap_history(&mut self.back, from, to);
+        remap_history(&mut self.forward, from, to);
+        self.siblings = None;
         if let Some(cur) = self.shown_rel()
-            && let Ok(rest) = cur.strip_prefix(from)
+            && let Some(new) = reprefix(&cur, from, to)
         {
-            let new = if rest.as_os_str().is_empty() {
-                to.to_path_buf()
-            } else {
-                to.join(rest)
-            };
             if let Some(p) = self.shown.borrow_mut().as_mut() {
                 p.set_rel(&self.vault, &new);
             }
             self.show_names(Some(&new));
@@ -730,13 +734,33 @@ impl NoteWindow {
             None => return,
         };
         let taken = gettext("A note with this name already exists");
         match ev {
-            TitleEvent::Typing(text) => match self.vault.check_title(&rel, &text) {
-                Err(RenameFailure::Taken) => header.set_error(Some(&taken)),
-                _ => header.set_error(None),
-            },
+            TitleEvent::Entered => {
+                self.siblings = self.vault.siblings(&rel).ok().map(|s| (rel, s));
+            }
+            TitleEvent::Refused(msg) => {
+                // Replaces the last one, so holding a key doesn't stack them.
+                if let Some(t) = self.char_toast.take() {
+                    t.dismiss();
+                }
+                let t = adw::Toast::builder().title(msg).use_markup(false).build();
+                self.toasts.add_toast(t.clone());
+                self.char_toast = Some(t);
+            }
+            TitleEvent::Typing(text) => {
+                if !matches!(&self.siblings, Some((r, _)) if *r == rel) {
+                    self.siblings = self.vault.siblings(&rel).ok().map(|s| (rel.clone(), s));
+                }
+                let names = self.siblings.as_ref().map_or(&[][..], |(_, s)| &s[..]);
+                match title::check_rename(&text, names) {
+                    Err(title::RenameError::Taken) => header.set_error(Some(&taken)),
+                    _ => header.set_error(None),
+                }
+            }
             TitleEvent::Commit { text, explicit } => {
+                // Surrounding space isn't part of a title.
+                let text = text.trim().to_string();
                 let body = |w: &Self| {
                     if let Some(p) = w.shown.borrow().as_ref() {
                         p.grab_focus();
                     }
@@ -992,5 +1016,12 @@ mod tests {
         assert_eq!(tilde(Path::new("/home/ben"), home), "~");
         assert_eq!(tilde(Path::new("/home/bennett/x"), home), "/home/bennett/x");
         assert_eq!(tilde(Path::new("/srv/notes"), home), "/srv/notes");
     }
+
+    #[test]
+    fn history_follows_a_rename() {
+        let mut h: Vec<PathBuf> = ["A/x.md", "AB/y.md", "A"].map(PathBuf::from).into();
+        remap_history(&mut h, Path::new("A"), Path::new("Z/Q"));
+        assert_eq!(h, ["Z/Q/x.md", "AB/y.md", "Z/Q"].map(PathBuf::from));
+    }
 }
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index 4e8f1f6..1f88315 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -93,11 +93,12 @@ pub struct Pane {
     /// The user chose Discard (FILE-04): the pane still holds the text that
     /// couldn't be saved, but it won't be written. Cleared when the pane is
     /// replaced (it drops) or reloaded from disk.
     discarded: bool,
-    /// A save wrote the file since the window last looked at its auto-title
-    /// (NOTE-03): the title may need to follow the first line.
-    retitle: bool,
+    /// The text of the last save that wrote the file, until the window has
+    /// looked at the auto-title (NOTE-03): the title follows what is on disk,
+    /// never a buffer that failed to save.
+    retitle: Option<String>,
     hooks: Rc<RefCell<LoadHooks>>,
 }
 
 impl Drop for Pane {
@@ -231,9 +232,9 @@ impl Pane {
             loaded,
             raw,
             stuck: false,
             discarded: false,
-            retitle: false,
+            retitle: None,
             hooks: Rc::new(RefCell::new(LoadHooks::default())),
         };
         pane.defer_load(opened, t0);
         Ok(pane)
@@ -338,11 +339,11 @@ impl Pane {
             _ => None,
         }
     }
 
-    /// Whether a save wrote the file since this was last asked (NOTE-03).
-    pub fn take_retitle(&mut self) -> bool {
-        std::mem::take(&mut self.retitle)
+    /// What a save wrote since this was last asked (NOTE-03).
+    pub fn take_retitle(&mut self) -> Option<String> {
+        self.retitle.take()
     }
 
     /// NOTE-03: the buffer holds nothing (whitespace, no front matter), the
     /// pane loaded it, and the user hasn't given its text up.
@@ -492,9 +493,9 @@ impl Pane {
                 self.doc.borrow_mut().wrote(hash);
                 // Before the watcher can see the write (VLT-08).
                 vault.note_written(&self.rel, hash);
                 self.stuck = false;
-                self.retitle = true;
+                self.retitle = Some(text.to_string());
                 SaveOutcome::Saved
             }
             Err(e) => {
                 eprintln!("burrow: can't save {}: {e}", self.full.display());
diff --git a/crates/burrow/src/note_header.rs b/crates/burrow/src/note_header.rs
index 480466a..66b4ed3 100644
--- a/crates/burrow/src/note_header.rs
+++ b/crates/burrow/src/note_header.rs
@@ -72,8 +72,13 @@ impl HeaderBox {
 
 /// What the title field asks for (NOTE-01).
 #[derive(Clone, Debug, PartialEq, Eq)]
 pub enum TitleEvent {
+    /// The field took focus: the window reads the folder's names once for
+    /// the session.
+    Entered,
+    /// Characters were refused (NOTE-04): the window shows a toast too.
+    Refused(String),
     /// The text changed: the window checks it against the folder's notes.
     Typing(String),
     /// Enter (`explicit`), or focus leaving the field.
     Commit { text: String, explicit: bool },
@@ -95,23 +100,23 @@ pub fn strip_forbidden(text: &str) -> (String, Vec<char>) {
         .collect();
     (clean, refused)
 }
 
-/// The tooltip for refused characters (NOTE-04).
-fn refused_tooltip(refused: &[char]) -> String {
+/// The message for refused characters (NOTE-04): the tooltip and the toast.
+fn refused_message(refused: &[char]) -> String {
     let names: Vec<String> = refused
         .iter()
         .map(|c| {
             if c.is_control() {
-                gettext("line breaks")
+                gettext("line break")
             } else {
-                format!("“{c}”")
+                c.to_string()
             }
         })
         .collect();
     gettext_f(
-        "{chars} can't be used in a note title",
-        &[("chars", &names.join(" "))],
+        "“{char}” can't be used in a note title",
+        &[("char", &names.join(" "))],
     )
 }
 
 type TitleHandler = Rc<dyn Fn(TitleEvent)>;
@@ -150,11 +155,24 @@ fn revert(title: &gtk::Entry, st: &TitleState) {
     title.set_tooltip_text(None);
     if st.error.get() {
         title.remove_css_class("error");
         st.error.set(false);
+        mark_invalid(title, None);
     }
 }
 
+/// The error state for assistive technology: invalid, with the reason as
+/// its description (NOTE-04). `None` clears both.
+fn mark_invalid(title: &gtk::Entry, reason: Option<&str>) {
+    let state = if reason.is_some() {
+        gtk::AccessibleInvalidState::True
+    } else {
+        gtk::AccessibleInvalidState::False
+    };
+    title.update_state(&[gtk::accessible::State::Invalid(state)]);
+    title.update_property(&[gtk::accessible::Property::Description(reason.unwrap_or(""))]);
+}
+
 /// The overlay holding the scrolled editor and the header above it.
 #[derive(Clone)]
 pub struct NoteHeader {
     overlay: gtk::Overlay,
@@ -192,9 +210,12 @@ impl NoteHeader {
         let focus = gtk::EventControllerFocus::new();
         // Weak: the controller belongs to the title (M3 spike findings §6).
         let t = title.downgrade();
         let st = state.clone();
-        focus.connect_enter(move |_| st.editing.set(true));
+        focus.connect_enter(move |_| {
+            st.editing.set(true);
+            st.emit(TitleEvent::Entered);
+        });
         let st = state.clone();
         focus.connect_leave(move |_| {
             st.editing.set(false);
             let Some(t) = t.upgrade() else { return };
@@ -231,13 +252,17 @@ impl NoteHeader {
                     // The `changed` this causes isn't the user moving on.
                     st.keep_tooltip.set(true);
                     ed.insert_text(&clean, pos);
                 }
+                let msg = refused_message(&refused);
+                // The toast is for keyboard and screen-reader users, so it
+                // shows even where the tooltip can't (error state).
+                st.emit(TitleEvent::Refused(msg.clone()));
                 let Some(t) = t.upgrade() else { return };
                 if st.error.get() {
                     return;
                 }
-                t.set_tooltip_text(Some(&refused_tooltip(&refused)));
+                t.set_tooltip_text(Some(&msg));
                 t.trigger_tooltip_query();
             });
         }
         let st = state.clone();
@@ -346,13 +371,15 @@ impl NoteHeader {
             Some(m) => {
                 self.title.add_css_class("error");
                 self.title.set_tooltip_text(Some(m));
                 self.state.error.set(true);
+                mark_invalid(&self.title, Some(m));
             }
             None if self.state.error.get() => {
                 self.title.remove_css_class("error");
                 self.title.set_tooltip_text(None);
                 self.state.error.set(false);
+                mark_invalid(&self.title, None);
             }
             None => {}
         }
     }
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 3616d31..e0881b9 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -1343,9 +1343,17 @@ with rabbit ears, in `design/icon/`).
   - **Auto-title runs after any save that wrote the file** (autosave, leaving
     the note, closing, quitting) and never when nothing was written.
   - **An empty note is deleted only if the file on disk is empty too,** so a
     failed save can't take content with it.
-  - **A refused character's tooltip stays until the next edit.**
+  - **A refused character's tooltip stays until the next edit,** and a
+    short toast says the same thing (“/” can't be used in a note title), for
+    keyboard and screen-reader users. A new toast replaces the last.
+  - **The taken-name error state is also exposed to assistive technology**
+    (invalid, described as "A note with this name already exists").
+  - **A rename never overwrites:** it uses `renameat2(RENAME_NOREPLACE)`, and
+    a name that appeared since the check counts as taken. A folder that
+    can't be read refuses the rename. Surrounding whitespace is trimmed from
+    a committed title. Auto-titling follows the text last written to disk.
 
 ## 21. Revision history
 
 - **Rev 1** (2026-11-08): first complete draft.
```
Expect: `cargo test --workspace` passes (burrow 56 tests; core fs tests for no-replace and case-only rename), clippy and fmt clean. In the container, typing `ab/` shows the toast "“/” can't be used in a note title" (shots/t10m-toast.png), a committed "  Spaced  " becomes `Spaced.md`.

- [x] **Step 9: Verify in the container**

Setup (a throwaway vault inside the checkout; `shots/` is git-ignored):
```sh
export BURROW_XVFB_CONTAINER=burrow-m3-draft
mkdir -p shots/v10/Homelab
printf "# Home server\nbody\n" > "shots/v10/Home server.md"
printf "nas\n" > shots/v10/Homelab/NAS.md
printf "o\n" > shots/v10/Homelab/Other.md
printf "x\n" > shots/v10/Plan.md
```
Run each and compare:
```sh
# type a first line, wait: renamed silently, title faint (A3)
tools/xvfb/app.sh t10a "wait 2; key ctrl+n; wait 1; type My first line; wait 2.5; state; wshot t10a-typed" shots/v10
# a refused character: tooltip naming it (hover the title)
tools/xvfb/app.sh t10e "wait 2; click 420,109; key ctrl+a; type ab/; move 450,115; wait 0.3; move 455,112; wait 1.5; shot t10e-forbidden" shots/v10
# a taken name: error state + tooltip, then Esc reverts
tools/xvfb/app.sh t10d "wait 2; click 420,109; key ctrl+a; type other; wait 0.3; move 440,110; wait 0.3; move 445,111; wait 1.5; shot t10d-taken-live; key Return; key Escape; sh ls Homelab" shots/v10
# Enter commits and fixes; Esc reverts; focus leaving commits; Ctrl+N then close leaves no file
tools/xvfb/app.sh t10f "wait 2; click 420,109; key ctrl+a; type Renamed; key Return; wait 1; sh ls Homelab; click 420,109; key ctrl+a; type Zzz; key Escape; sh ls Homelab" shots/v10
tools/xvfb/app.sh t10g 'wait 2; key ctrl+n; wait 1; sh echo NEW $(ls Homelab); key ctrl+w; wait 1; sh echo CLOSED $(ls Homelab)' shots/v10
# Quit within the autosave second still titles the note; a fixed note never renames
tools/xvfb/app.sh t10j 'wait 2; key ctrl+n; wait 1; type Quick; key ctrl+q; wait 2; sh echo $(ls Homelab)' shots/v10
tools/xvfb/app.sh t10k 'wait 2; click 100,189; wait 1; click 420,168; key ctrl+Home; type zz; wait 2.5; sh echo $(ls)' shots/v10
# F2 on a folder row does nothing; on a note focuses its title with the text selected
tools/xvfb/app.sh t10h 'wait 2; click 100,189; wait 1; click 90,75; key F2; wait 0.5; wshot t10h-f2folder; click 100,113; key F2; wait 0.5; wshot t10h-f2note' shots/v10
# new-notes-in = vault-root
mkdir -p shots/v10r/.burrow; cp -r shots/v10/* shots/v10r/; echo '{"new-notes-in":"vault-root"}' > shots/v10r/.burrow/settings.json
tools/xvfb/app.sh t10i 'wait 2; click 90,75; key ctrl+n; wait 1; sh echo $(ls) :: $(ls Homelab)' shots/v10r
```
Expect: t10a-typed shows the faint title "My first line" over the body, like `design/mockups/A3-New-note.png`, and `Homelab/My first line.md` in `state` under `auto-titled`; t10e shows the tooltip "“/” can't be used in a note title" with the field text "ab"; t10d-taken-live shows the red error field with "A note with this name already exists" and no file moved after Enter; t10f lists `Renamed.md` and `state.json`'s auto-titled is empty; Esc leaves the name; t10g lists `Untitled.md` under NEW and not under CLOSED; t10j lists `Quick.md`; t10k keeps `Home server.md` with "zz" in its body; t10h-f2folder shows no focused title and t10h-f2note shows "NAS" selected in the field; t10i lists `Untitled.md` at the vault root.

Then the regression runs:
```sh
cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md
podman exec burrow-m3-draft sh -c 'cd /src && DISPLAY=:99 GDK_BACKEND=x11 GSK_RENDERER=cairo cargo test -q -p burrow'
```

- [x] **Step 10: Commit**
```sh
git add -A crates docs
git commit -m "feat(app): title field, New Note, auto-titling, empty notes (NOTE-01, NOTE-02, NOTE-03, NOTE-04)"
```

- [x] **Step (controller fix): case-only renames never replace another note.** On a case-sensitive filesystem `Plan.md` and `plan.md` can be two notes, so the case-only path in `rename_no_replace` renames only when the target is missing or is the same inode.

Append to `crates/burrow-core/tests/fs.rs`:

```rust
#[test]
fn rename_no_replace_refuses_a_case_variant_that_is_another_file() {
    // On a case-sensitive filesystem `plan.md` and `Plan.md` can be two
    // different notes: a case-only rename must not overwrite the other one.
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("plan.md"), dir.path().join("Plan.md"));
    std::fs::write(&a, "mine").unwrap();
    std::fs::write(&b, "theirs").unwrap();
    let err = rename_no_replace(&a, &b).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&a).unwrap(), b"mine");
    assert_eq!(std::fs::read(&b).unwrap(), b"theirs");
}
```

Run `cargo test -p burrow-core --test fs rename_no_replace`: FAIL (the plain rename overwrites). In `rename_no_replace` (`crates/burrow-core/src/fs.rs`), replace the case-only branch with:

```rust
    if case_only {
        use std::os::unix::fs::MetadataExt;
        if let Ok(target) = fs::symlink_metadata(to) {
            let source = fs::symlink_metadata(from)?;
            if (target.dev(), target.ino()) != (source.dev(), source.ino()) {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
        }
        return fs::rename(from, to);
    }
```

and its doc sentence to: "A rename that only changes the case of the name (`from` and `to` equal ignoring case) is a plain `rename` when `to` is missing or is `from` itself (the same inode, on a case-folding filesystem), since `RENAME_NOREPLACE` would refuse it there. On a case-sensitive filesystem `to` can be another note, which is `AlreadyExists`." Run again: PASS. Commit `fix(core): case-only rename never replaces another note (NOTE-04)`.

---

### Task 11: Outside changes (VLT-08)

**Files:**
- Modify `crates/burrow-core/src/vault/mod.rs` (`classify`, `entry_at`) and `crates/burrow-core/tests/vault_scan.rs`
- Modify `crates/burrow/src/app/vault.rs` (`start_watching`, `apply` and helpers, tests)
- Create `crates/burrow/src/app/window/notice.rs`
- Modify `crates/burrow/src/app/window/pane.rs`, `crates/burrow/src/app/window/mod.rs`, `crates/burrow/src/app/app.rs`
- Modify `crates/burrow/src/editor/mod.rs`, `crates/burrow/src/style.css`
- Modify `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§20)

**Interfaces:**
```rust
// burrow-core
pub fn entry_at(root: &Path, rel: &Path) -> Option<Entry>;   // one path as `scan` would list it

// app/vault.rs
impl Vault {
    pub fn start_watching(&self);
    fn apply(&self, batch: Vec<Change>);
    pub fn recent_unopened(&self) -> Option<PathBuf>;        // was private
}
// editor
impl LiveEditor {
    pub fn reload_keeping_position(&self, text: &str);  // silent: no undo, no edit, cursor (clamped) and scroll kept
    pub fn replace_text(&self, text: &str);             // E1 Reload: the same, as one undo step
}
// window
pub enum WinMsg { ChangedOnDisk(PathBuf), DeletedOnDisk(PathBuf), DiskRetry(PathBuf, u32), PathsRenamed(Vec<(PathBuf, PathBuf)>), Notice(u32, NoticeAction), /* ... */ }
pub enum NoticeAction { KeepMine, Reload, CloseNote }
// pane.rs
pub enum DiskOutcome { NotReady, Ignored, Reloaded, Conflict, Gone, Failed }
impl Pane {
    pub fn open(vault, rel, raw, on_edit, on_title, on_notice: impl Fn(NoticeAction) + 'static) -> io::Result<Pane>;
    pub fn disk_changed(&mut self) -> DiskOutcome;
    pub fn disk_deleted(&mut self);
    pub fn reload_undoable(&mut self) -> bool;
    pub fn is_stuck(&self) -> bool;
    pub fn notice_kind(&self) -> Option<NoticeKind>;
    pub fn save_forced(&mut self, vault: &Vault) -> SaveOutcome;   // now also writes a clean note (deleted banner)
}
```

**Verification:** container-verified (screenshots `shots/t11a-start.png`, `t11b-*`, `t11c-e1.png` (next to `design/mockups/E1-Changed-on-disk.png`), `t11d-*`, `t11e-*`, `t11f-*`, `t11g-*`, `t11h-kept.png`, `t11i-closed.png`, `t11j-end.png`, `t11k-*`, `t11l-dialog.png`; runs below), `cargo test --workspace`, clippy `-D warnings`, `cargo fmt --check`, `--fidelity target/fixtures/r1.md` 0 FAIL.

The change is one commit. The steps below give each file's diff against `0d9377f` (new file whole); apply them in order, or check out the commit.

- [x] **Step 1: Core: `entry_at` (test first)**

`crates/burrow-core/tests/vault_scan.rs`:

```diff
diff --git a/crates/burrow-core/tests/vault_scan.rs b/crates/burrow-core/tests/vault_scan.rs
index aef6cdc..834d47f 100644
--- a/crates/burrow-core/tests/vault_scan.rs
+++ b/crates/burrow-core/tests/vault_scan.rs
@@ -6,8 +6,8 @@ use std::path::{Path, PathBuf};
 
 use burrow_core::fixture::write_test_vault;
 use burrow_core::vault::{
-    Entry, EntryKind, LARGE_NOTE_BYTES, is_hidden_name, is_image_path, is_note_path, natural_cmp,
-    scan, scan_folder, sort_entries,
+    Entry, EntryKind, LARGE_NOTE_BYTES, entry_at, is_hidden_name, is_image_path, is_note_path,
+    natural_cmp, scan, scan_folder, sort_entries,
 };
 
 fn touch(root: &Path, rel: &str, body: &[u8]) {
@@ -343,3 +343,24 @@ fn generated_test_vault_scans_to_the_expected_entries() {
     );
     assert!(t.path().join(".obsidian/app.json").exists());
 }
+
+#[test]
+fn entry_at_classifies_one_path() {
+    let t = tempfile::tempdir().unwrap();
+    touch(t.path(), "Sub/a.md", b"x");
+    touch(t.path(), "pic.PNG", b"x");
+    touch(t.path(), ".hidden/b.md", b"x");
+    let at = |p: &str| entry_at(t.path(), Path::new(p));
+    assert_eq!(at("Sub/a.md"), Some(entry("Sub/a.md", note())));
+    assert_eq!(at("Sub"), Some(entry("Sub", EntryKind::Folder)));
+    assert_eq!(at("pic.PNG"), Some(entry("pic.PNG", EntryKind::Image)));
+    // Gone, hidden, or the root itself: nothing.
+    assert_eq!(at("nope.md"), None);
+    assert_eq!(at(".hidden/b.md"), None);
+    assert_eq!(at(""), None);
+    // The same answer the scan gives.
+    let scanned = scan(t.path()).unwrap();
+    for e in &scanned {
+        assert_eq!(at(e.path.to_str().unwrap()).as_ref(), Some(e));
+    }
+}
```

`crates/burrow-core/src/vault/mod.rs`:

```diff
diff --git a/crates/burrow-core/src/vault/mod.rs b/crates/burrow-core/src/vault/mod.rs
index 4d882bb..b2c3c02 100644
--- a/crates/burrow-core/src/vault/mod.rs
+++ b/crates/burrow-core/src/vault/mod.rs
@@ -76,6 +76,42 @@ pub fn scan_folder(root: &Path, rel: &Path) -> io::Result<Vec<Entry>> {
     Ok(out)
 }
 
+/// How the vault sees the file at `full` (`path` is its vault-relative name),
+/// or `None` if it can't be read (gone, or not allowed). A symlink is
+/// classified by its target (size included); a broken one is `Other`.
+fn classify(full: &Path, path: PathBuf) -> Option<Entry> {
+    let meta = fs::symlink_metadata(full).ok()?;
+    let symlink = meta.file_type().is_symlink();
+    let target = if symlink {
+        fs::metadata(full).ok()
+    } else {
+        Some(meta)
+    };
+    let kind = match &target {
+        Some(m) if m.is_dir() && !symlink => EntryKind::Folder,
+        Some(m) if m.is_file() && is_note_path(&path) => EntryKind::Note {
+            large: m.len() > LARGE_NOTE_BYTES,
+        },
+        Some(m) if m.is_file() && is_image_path(&path) => EntryKind::Image,
+        _ => EntryKind::Other,
+    };
+    Some(Entry {
+        path,
+        kind,
+        symlink,
+    })
+}
+
+/// The one entry at `rel` (not what is inside it), as `scan` would list it;
+/// `None` if nothing is there or it is hidden (VLT-08: the watcher checks
+/// what a change left behind).
+pub fn entry_at(root: &Path, rel: &Path) -> Option<Entry> {
+    if rel.as_os_str().is_empty() || rel.components().any(|c| is_hidden_name(c.as_os_str())) {
+        return None;
+    }
+    classify(&root.join(rel), rel.to_path_buf())
+}
+
 fn walk(root: &Path, rel: &Path, out: &mut Vec<Entry>, top: bool) -> io::Result<()> {
     let dir = match fs::read_dir(root.join(rel)) {
         Ok(d) => d,
@@ -89,31 +125,11 @@ fn walk(root: &Path, rel: &Path, out: &mut Vec<Entry>, top: bool) -> io::Result<
             continue;
         }
         let path = rel.join(&name);
-        let Ok(meta) = fs::symlink_metadata(item.path()) else {
+        let Some(entry) = classify(&item.path(), path.clone()) else {
             continue;
         };
-        let symlink = meta.file_type().is_symlink();
-        // A symlink is classified by its target (size included); a broken
-        // one is `Other`.
-        let target = if symlink {
-            fs::metadata(item.path()).ok()
-        } else {
-            Some(meta)
-        };
-        let kind = match &target {
-            Some(m) if m.is_dir() && !symlink => EntryKind::Folder,
-            Some(m) if m.is_file() && is_note_path(&path) => EntryKind::Note {
-                large: m.len() > LARGE_NOTE_BYTES,
-            },
-            Some(m) if m.is_file() && is_image_path(&path) => EntryKind::Image,
-            _ => EntryKind::Other,
-        };
-        let is_folder = kind == EntryKind::Folder;
-        out.push(Entry {
-            path: path.clone(),
-            kind,
-            symlink,
-        });
+        let is_folder = entry.kind == EntryKind::Folder;
+        out.push(entry);
         if is_folder {
             walk(root, &path, out, false)?;
         }
```

Run: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

Expect: `cargo test -p burrow-core --test vault_scan` passes (the new test `entry_at_classifies_one_path` is written with the implementation, not seen RED).

- [x] **Step 2: Editor: silent and undoable replacement**

`crates/burrow/src/editor/mod.rs`:

```diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index 7368df2..bc1ac2f 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -488,6 +488,60 @@ impl LiveEditor {
         self.inner.state.borrow_mut().load_us = t.elapsed().as_micros();
     }
 
+    /// VLT-08: the note changed on disk and the buffer has no edits: show
+    /// `text` instead, silently. It isn't an edit and isn't undoable (the
+    /// history is dropped, so no undo can land in text that is no longer
+    /// there). The cursor stays where it was, clamped to the new text, and so
+    /// does the scroll position (by line). Loading is verbatim like `load`:
+    /// the caller sets the line ending again afterwards.
+    pub fn reload_keeping_position(&self, text: &str) {
+        self.replace_keeping_position(text, false);
+    }
+
+    /// VLT-08, Reload on the conflict banner: the same, but one undo step,
+    /// so Ctrl+Z brings the text that was replaced back. Not a `load`: the
+    /// history is kept.
+    pub fn replace_text(&self, text: &str) {
+        self.replace_keeping_position(text, true);
+    }
+
+    fn replace_keeping_position(&self, text: &str, undoable: bool) {
+        let b = &self.inner.buffer;
+        let cursor = self.cursor_pos();
+        // `visible_lines` takes no x position, so it is safe on hidden text
+        // (§6.1 G2).
+        let top = self.inner.view.visible_lines().0;
+        self.inner.ending.set(None);
+        self.inner.state.borrow_mut().full_restyle = true;
+        // §6.1 G8: replacing tagged text is slow, so clear the tags first.
+        b.remove_all_tags(&b.start_iter(), &b.end_iter());
+        if undoable {
+            // One user action: a single undo. Deleting everything is allowed
+            // through the front-matter guard (ED-05), which only refuses
+            // deletions that reach into part of it.
+            b.begin_user_action();
+            let (mut s, mut e) = b.bounds();
+            b.delete(&mut s, &mut e);
+            let mut at = b.start_iter();
+            b.insert(&mut at, text);
+            b.end_user_action();
+        } else {
+            b.begin_irreversible_action();
+            b.set_text(text);
+            b.end_irreversible_action();
+        }
+        self.inner.reparse_now();
+        // §6.1 G3: `iter_at` clamps the old position to the new text.
+        self.place_cursor(cursor);
+        self.inner.leave_front_matter();
+        if top > 0 {
+            // §6.1 G10: scrolls once the lines are measured.
+            self.inner.view.scroll_to_pos(Pos::new(top, 0), 0.0);
+        } else if let Some(adj) = self.inner.view.vadjustment() {
+            adj.set_value(0.0);
+        }
+    }
+
     /// How long the last `load` took, in µs (PERF-03).
     pub fn load_us(&self) -> u128 {
         self.inner.state.borrow().load_us
```

Run: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

Expect: `cargo build -p burrow` compiles. `reload_keeping_position` drops the undo history (irreversible action); `replace_text` is one user action. Both clear the line ending first (loading is verbatim; the caller calls `set_newline`), clamp the cursor through `iter_at` (G3) and scroll back to the old top line (G10).

- [x] **Step 3: Banner widget and CSS**

Create `crates/burrow/src/app/window/notice.rs`:

```rust
//! The banner above a note when its file changed or went on disk (VLT-08,
//! board E1): an error-tinted bar with the message and two buttons. An
//! `AdwBanner` has room for one button, so this is a revealer of its own,
//! drawn with the same tint (`style.css`).

use crate::i18n::gettext;
use relm4::gtk::{self, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

/// What the banner's buttons ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeAction {
    /// Write the buffer over the file (both banners).
    KeepMine,
    /// Replace the buffer with the file (changed banner).
    Reload,
    /// Give up the note (deleted banner).
    CloseNote,
}

/// Which banner is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    /// The file changed while there were unsaved edits (E1).
    Changed,
    /// The file is gone.
    Deleted,
}

pub struct DiskNotice {
    revealer: gtk::Revealer,
    label: gtk::Label,
    keep: gtk::Button,
    second: gtk::Button,
    /// What `second` does now: the click handler reads it.
    second_action: Rc<Cell<NoticeAction>>,
    kind: Cell<Option<NoticeKind>>,
}

impl DiskNotice {
    pub fn new(on_action: impl Fn(NoticeAction) + 'static) -> Self {
        let on_action = Rc::new(on_action);
        let label = gtk::Label::builder()
            .wrap(true)
            // Else the label is only as wide as its longest word.
            .natural_wrap_mode(gtk::NaturalWrapMode::None)
            .css_classes(["notice-text"])
            .justify(gtk::Justification::Center)
            .build();
        let keep = gtk::Button::builder()
            .label(gettext("Keep Mine"))
            .css_classes(["flat"])
            .valign(gtk::Align::Center)
            .build();
        let second = gtk::Button::builder().valign(gtk::Align::Center).build();
        let second_action = Rc::new(Cell::new(NoticeAction::Reload));
        let f = on_action.clone();
        keep.connect_clicked(move |_| f(NoticeAction::KeepMine));
        let (f, a) = (on_action, second_action.clone());
        second.connect_clicked(move |_| f(a.get()));
        let row = gtk::Box::builder()
            .spacing(12)
            .halign(gtk::Align::Center)
            .build();
        row.append(&label);
        row.append(&keep);
        row.append(&second);
        let bar = gtk::Box::builder()
            .css_classes(["note-banner"])
            // Read out when it appears.
            .accessible_role(gtk::AccessibleRole::Alert)
            .build();
        bar.append(&row);
        let revealer = gtk::Revealer::builder()
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .child(&bar)
            .build();
        Self {
            revealer,
            label,
            keep,
            second,
            second_action,
            kind: Cell::new(None),
        }
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.revealer.upcast_ref()
    }

    pub fn kind(&self) -> Option<NoticeKind> {
        self.kind.get()
    }

    /// E1: "This note was changed by another app while you were editing it."
    pub fn show_changed(&self) {
        self.label.set_label(&gettext(
            "This note was changed by another app while you were editing it.",
        ));
        self.keep.set_visible(true);
        self.second.set_label(&gettext("Reload"));
        self.second.remove_css_class("flat");
        self.second.add_css_class("destructive-action");
        self.second_action.set(NoticeAction::Reload);
        self.reveal(NoticeKind::Changed);
    }

    /// "This note was deleted by another app." `can_keep` is false for a note
    /// Burrow can't write (read-only): only Close Note is left.
    pub fn show_deleted(&self, can_keep: bool) {
        self.label
            .set_label(&gettext("This note was deleted by another app."));
        self.keep.set_visible(can_keep);
        self.second.set_label(&gettext("Close Note"));
        self.second.remove_css_class("destructive-action");
        self.second.add_css_class("flat");
        self.second_action.set(NoticeAction::CloseNote);
        self.reveal(NoticeKind::Deleted);
    }

    fn reveal(&self, kind: NoticeKind) {
        self.kind.set(Some(kind));
        self.revealer.set_reveal_child(true);
    }

    pub fn hide(&self) {
        self.kind.set(None);
        self.revealer.set_reveal_child(false);
    }
}
```

`crates/burrow/src/style.css`:

```diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index 7d22c65..0055f9b 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -45,16 +45,31 @@ textview.burrow-editor > text > selection {
 /* AdwBanner has no error style in libadwaita 1.10: the welcome window's
    missing-vault banner (VLT-04) and the note banners (FILE-01, VLT-08) use
    this, drawn as in board E1: a pale error tint with error-coloured text. */
-banner.error > revealer > widget {
+banner.error > revealer > widget,
+.note-banner {
   background-color: alpha(@error_bg_color, 0.14);
   color: @error_color;
 }
-banner.error > revealer > widget label.title {
+banner.error > revealer > widget label.title,
+.note-banner label.notice-text {
   color: @error_color;
 }
-banner.error > revealer > widget button {
+banner.error > revealer > widget button,
+.note-banner button.flat {
   color: @error_color;
 }
+/* The conflict and deleted banner (E1) holds two buttons, which an
+   AdwBanner can't: the same bar, 60 px high, with Keep Mine in bold. */
+.note-banner {
+  min-height: 60px;
+  padding: 0 12px;
+}
+.note-banner button.flat { font-weight: bold; }
+.note-banner button.destructive-action {
+  background-color: @error_bg_color;
+  color: @error_fg_color;
+  font-weight: bold;
+}
 
 /* The welcome window's description (F3). */
 label.welcome-description {
```

Run: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

Expect: An AdwBanner holds one button, so this is a Revealer with the same tint (`.note-banner`). The label sets `natural_wrap_mode(None)` (else it wraps to its longest word); the Reload button's red is set explicitly (named colours only).

- [x] **Step 4: Pane: reload paths, disk outcomes, forced save**

`crates/burrow/src/app/window/pane.rs`:

```diff
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index 1f88315..53c73f4 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -9,12 +9,13 @@
 //! takes a few. Until the load, the pane is "not loaded": it holds no text
 //! of the note's, so it never saves.
 
+use super::notice::{DiskNotice, NoticeAction, NoticeKind};
 use crate::app::probe;
 use crate::app::vault::Vault;
 use crate::editor::LiveEditor;
 use crate::i18n::gettext;
 use crate::note_header::{NoteHeader, TitleEvent};
-use burrow_core::doc::{NoteDoc, Opened, ReadOnly, SaveStep, open_note};
+use burrow_core::doc::{DiskStep, NoteDoc, Opened, ReadOnly, SaveStep, open_note};
 use burrow_core::fs::{ContentHash, LineEnding, content_hash, write_note};
 use burrow_core::title::is_empty_note;
 use relm4::adw;
@@ -34,12 +35,60 @@ pub enum SaveOutcome {
     Clean,
     /// The write failed; the note stays dirty (FILE-04).
     Failed,
-    /// The file changed on disk: not written. Task 11 shows the banner (E1).
+    /// The file changed on disk: not written, and the conflict banner (E1)
+    /// is up.
     Conflict,
-    /// The file is gone from disk: not written. Task 11 shows the banner.
+    /// The file is gone from disk: not written, and the deleted banner is up.
     Deleted,
 }
 
+/// What the pane made of "the file changed" (VLT-08).
+#[derive(Clone, Copy, Debug, PartialEq, Eq)]
+pub enum DiskOutcome {
+    /// The note hasn't loaded yet: ask again shortly.
+    NotReady,
+    /// The file is what the pane last saved or read.
+    Ignored,
+    /// No edits: the buffer shows the new text, silently.
+    Reloaded,
+    /// Unsaved edits: the conflict banner is up.
+    Conflict,
+    /// The file is gone: the deleted banner is up.
+    Gone,
+    /// The file couldn't be read; nothing changed.
+    Failed,
+}
+
+/// How `reload_with` puts the text in.
+#[derive(Clone, Copy, PartialEq, Eq)]
+enum Reload {
+    /// A fresh load: cursor at the start, no history (a discard).
+    Fresh,
+    /// A silent reload: cursor and scroll stay, no history.
+    Keeping,
+    /// Reload on the conflict banner: cursor and scroll stay, one undo step.
+    Undoable,
+}
+
+/// The banner for a note Burrow won't edit (FILE-01, VLT-01), or none.
+fn show_read_only(banner: &adw::Banner, read_only: Option<ReadOnly>) {
+    banner.remove_css_class("error");
+    match read_only {
+        Some(ReadOnly::NotUtf8) => {
+            banner.set_title(&gettext(
+                "This note isn't valid UTF-8 text, so Burrow won't edit it.",
+            ));
+            banner.add_css_class("error");
+            banner.set_revealed(true);
+        }
+        Some(ReadOnly::TooLarge) => {
+            banner.set_title(&gettext("This note is too large to edit in Burrow."));
+            banner.set_revealed(true);
+        }
+        None => banner.set_revealed(false),
+    }
+}
+
 /// The pane a window shows, shared with the vault so it can save every
 /// window before a quit or a vault switch (FILE-04) without going through
 /// the window's message queue.
@@ -83,12 +132,14 @@ pub struct Pane {
     body: Body,
     header: NoteHeader,
     banner: adw::Banner,
+    /// The changed-on-disk and deleted banner (VLT-08).
+    notice: DiskNotice,
     root: gtk::Box,
     loaded: Rc<Cell<bool>>,
     /// Show Markdown Syntax for this window (ED-06), applied at the load.
     raw: Rc<Cell<bool>>,
-    /// The last save was a `Conflict` or `Deleted`: the edits aren't on disk
-    /// and nothing has decided what to do about it yet (Task 11).
+    /// The file changed or went while the note had edits: they aren't on disk
+    /// and the user hasn't chosen (Keep Mine, Reload, Close Note) yet.
     stuck: bool,
     /// The user chose Discard (FILE-04): the pane still holds the text that
     /// couldn't be saved, but it won't be written. Cleared when the pane is
@@ -126,13 +177,15 @@ impl Pane {
     /// Read the note and build its pane, without loading the text yet (G17).
     /// `Err` if the file can't be read; the caller keeps what it had.
     /// `on_edit` runs after every edit the user makes (the autosave timer);
-    /// `on_title` gets what the title field asks for (NOTE-01).
+    /// `on_title` gets what the title field asks for (NOTE-01); `on_notice`
+    /// gets the disk banner's buttons (VLT-08).
     pub fn open(
         vault: &Vault,
         rel: &Path,
         raw: bool,
         on_edit: impl Fn() + 'static,
         on_title: impl Fn(TitleEvent) + 'static,
+        on_notice: impl Fn(NoticeAction) + 'static,
     ) -> io::Result<Pane> {
         let t0 = Instant::now();
         let full = vault.root().join(rel);
@@ -201,24 +254,13 @@ impl Pane {
         }
 
         let banner = adw::Banner::builder().revealed(false).build();
-        match opened.read_only {
-            Some(ReadOnly::NotUtf8) => {
-                banner.set_title(&gettext(
-                    "This note isn't valid UTF-8 text, so Burrow won't edit it.",
-                ));
-                banner.add_css_class("error");
-                banner.set_revealed(true);
-            }
-            Some(ReadOnly::TooLarge) => {
-                banner.set_title(&gettext("This note is too large to edit in Burrow."));
-                banner.set_revealed(true);
-            }
-            None => {}
-        }
+        show_read_only(&banner, opened.read_only);
+        let notice = DiskNotice::new(on_notice);
         let root = gtk::Box::builder()
             .orientation(gtk::Orientation::Vertical)
             .build();
         root.append(&banner);
+        root.append(notice.widget());
         root.append(header.widget());
 
         let pane = Pane {
@@ -228,6 +270,7 @@ impl Pane {
             body,
             header,
             banner,
+            notice,
             root,
             loaded,
             raw,
@@ -305,13 +348,6 @@ impl Pane {
         &self.header
     }
 
-    /// The banner above the note. Task 11 shows the conflict and deleted
-    /// banners (E1) here.
-    #[allow(dead_code)] // Task 11
-    pub fn banner(&self) -> &adw::Banner {
-        &self.banner
-    }
-
     pub fn grab_focus(&self) {
         match &self.body {
             Body::Live(e) => {
@@ -362,13 +398,21 @@ impl Pane {
     }
 
     /// Whether leaving needs the user to decide: a write failed (FILE-04), or
-    /// the note can't be written because the file changed or went (Task 11
-    /// replaces that with the banners).
+    /// the note can't be written because the file changed or went while it
+    /// had edits (VLT-08): those edits aren't on disk, so leaving would lose
+    /// them. A deleted note nobody edited needs no decision.
     pub fn needs_decision(&self) -> bool {
         let d = self.doc.borrow();
         !self.discarded && d.is_dirty() && (d.save_failed() || self.stuck)
     }
 
+    /// The edits are stuck behind a disk banner (a changed or deleted file):
+    /// saving again won't help until the user picks Keep Mine, Reload or
+    /// Close Note.
+    pub fn is_stuck(&self) -> bool {
+        self.stuck && !self.discarded && self.doc.borrow().is_dirty()
+    }
+
     /// The user gave up the unsaved changes (FILE-04 Discard). The pane isn't
     /// made clean, because it may stay on show (the open that follows can
     /// fail): it just won't write. Whoever keeps the pane calls
@@ -386,7 +430,10 @@ impl Pane {
     /// so the unsaved changes are asked about again.
     pub fn reload_from_disk(&mut self) {
         match open_note(&self.full) {
-            Ok(opened) => self.reload(opened),
+            Ok(opened) => {
+                self.reload(opened);
+                self.notice.hide();
+            }
             Err(e) => {
                 eprintln!("burrow: can't reload {}: {e}", self.full.display());
                 self.discarded = false;
@@ -394,27 +441,130 @@ impl Pane {
         }
     }
 
-    /// Put `opened` (the file, re-read) in the editor. It isn't an edit: the
-    /// document takes the new hash and ending and is clean (Task 11's
-    /// Reload uses this too).
+    /// Put `opened` (the file, re-read) in the editor, as a fresh load. It
+    /// isn't an edit: the document takes the new hash and ending and is
+    /// clean. Loading is verbatim (`load` clears the line ending, set again
+    /// after).
     pub fn reload(&mut self, opened: Opened) {
+        self.reload_with(opened, Reload::Fresh);
+    }
+
+    fn reload_with(&mut self, opened: Opened, how: Reload) {
         self.loaded.set(false);
         match &self.body {
             Body::Live(e) => {
-                e.load(&opened.text);
+                match how {
+                    Reload::Fresh => e.load(&opened.text),
+                    Reload::Keeping => e.reload_keeping_position(&opened.text),
+                    Reload::Undoable => e.replace_text(&opened.text),
+                }
                 e.set_newline(opened.ending.newline());
-                if self.raw.get() {
+                if self.raw.get() && how == Reload::Fresh {
                     e.set_raw(true);
                 }
+                // The file may have become, or stopped being, one Burrow
+                // won't edit.
+                e.view().set_editable(opened.read_only.is_none());
             }
             Body::Plain(v) => v.buffer().set_text(&opened.text),
         }
+        show_read_only(&self.banner, opened.read_only);
         self.doc.borrow_mut().reloaded(&opened);
         self.stuck = false;
         self.discarded = false;
         self.loaded.set(true);
     }
 
+    /// VLT-08: the vault says the file changed (and isn't what Burrow wrote).
+    /// Judged against the file as it is now.
+    pub fn disk_changed(&mut self) -> DiskOutcome {
+        if !self.loaded.get() {
+            // The first paint hasn't loaded the note yet (G17): what it will
+            // load is stale. The caller asks again shortly.
+            return DiskOutcome::NotReady;
+        }
+        let opened = match open_note(&self.full) {
+            Ok(o) => o,
+            Err(e) if e.kind() == io::ErrorKind::NotFound => {
+                self.disk_deleted();
+                return DiskOutcome::Gone;
+            }
+            Err(e) => {
+                eprintln!("burrow: can't read {}: {e}", self.full.display());
+                return DiskOutcome::Failed;
+            }
+        };
+        // A discarded pane holds text the user gave up: it has no edits.
+        let step = if self.discarded {
+            DiskStep::Reload
+        } else {
+            self.doc.borrow().on_disk(Some(opened.hash))
+        };
+        match step {
+            DiskStep::Ignore => {
+                // The file is what this pane last saved or read: a change
+                // that was put back, or the file reappeared as it was.
+                if self.notice.kind().is_some() {
+                    self.notice.hide();
+                    self.stuck = false;
+                }
+                DiskOutcome::Ignored
+            }
+            DiskStep::Reload => {
+                self.reload_with(opened, Reload::Keeping);
+                self.notice.hide();
+                DiskOutcome::Reloaded
+            }
+            DiskStep::Conflict => {
+                self.stuck = true;
+                self.notice.show_changed();
+                DiskOutcome::Conflict
+            }
+            DiskStep::Deleted => {
+                self.disk_deleted();
+                DiskOutcome::Gone
+            }
+        }
+    }
+
+    /// The file is gone (VLT-08): the deleted banner. Whatever edits there
+    /// are can't be saved until the user chooses.
+    pub fn disk_deleted(&mut self) {
+        self.stuck = true;
+        self.notice.show_deleted(self.can_write());
+    }
+
+    /// Reload on the conflict banner: the disk's text replaces the buffer as
+    /// one undo step, and the note is clean against the disk (Ctrl+Z brings
+    /// the replaced text back, as a new edit). False if the file couldn't be
+    /// read (gone: the deleted banner replaces this one).
+    pub fn reload_undoable(&mut self) -> bool {
+        match open_note(&self.full) {
+            Ok(opened) => {
+                self.reload_with(opened, Reload::Undoable);
+                self.notice.hide();
+                true
+            }
+            Err(e) if e.kind() == io::ErrorKind::NotFound => {
+                self.disk_deleted();
+                false
+            }
+            Err(e) => {
+                eprintln!("burrow: can't reload {}: {e}", self.full.display());
+                false
+            }
+        }
+    }
+
+    /// Whether Burrow may write this note: the live editor, not read-only.
+    fn can_write(&self) -> bool {
+        matches!(self.body, Body::Live(_)) && self.doc.borrow().read_only().is_none()
+    }
+
+    pub fn notice_kind(&self) -> Option<NoticeKind> {
+        self.notice.kind()
+    }
+
     /// FILE-02: save if the note changed. Checks the file against the last
     /// version this pane read or wrote immediately before writing, and never
     /// writes an unchanged note (FILE-03).
@@ -439,39 +589,48 @@ impl Pane {
                 // An edit that was undone: nothing is unsaved.
                 self.doc.borrow_mut().mark_clean();
                 self.stuck = false;
+                // A banner for edits that are no longer there (all undone):
+                // Keep Mine would put the old text over the outside change.
+                // Judge the file again, now that nothing is unsaved: it
+                // reloads, or the banner goes.
+                if self.notice.kind().is_some() {
+                    self.disk_changed();
+                }
                 SaveOutcome::Clean
             }
             SaveStep::Write { text, hash } => self.write(vault, &text, hash),
             SaveStep::Conflict => {
-                eprintln!(
-                    "burrow: {} changed on disk; not saved (Task 11 shows the banner)",
-                    self.rel.display()
-                );
                 self.stuck = true;
+                self.notice.show_changed();
                 SaveOutcome::Conflict
             }
             SaveStep::Deleted => {
-                eprintln!(
-                    "burrow: {} is gone from disk; not saved (Task 11 shows the banner)",
-                    self.rel.display()
-                );
-                self.stuck = true;
+                self.disk_deleted();
                 SaveOutcome::Deleted
             }
         }
     }
 
     /// Keep Mine (E1) and re-creating a deleted note: write the buffer
-    /// without the disk checks. Task 11 calls this from the banners' buttons,
-    /// after `save` returned `Conflict` or `Deleted`.
-    #[allow(dead_code)] // Task 11
+    /// without the disk checks, even if the note has no edits (a deleted
+    /// note comes back as it is). Never for a note Burrow can't write.
     pub fn save_forced(&mut self, vault: &Vault) -> SaveOutcome {
-        let Some(text) = self.text_to_save() else {
+        if !self.loaded.get() {
+            return SaveOutcome::Clean;
+        }
+        let Body::Live(e) = &self.body else {
             return SaveOutcome::Clean;
         };
+        let text = e.text();
         let step = self.doc.borrow().prepare_forced_save(&text);
         match step {
-            SaveStep::Write { text, hash } => self.write(vault, &text, hash),
+            SaveStep::Write { text, hash } => {
+                let out = self.write(vault, &text, hash);
+                if out == SaveOutcome::Saved {
+                    self.notice.hide();
+                }
+                out
+            }
             _ => SaveOutcome::Clean,
         }
     }
```

Run: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

Expect: `reload` (fresh load, the discard path) is unchanged in behaviour; `reload_with(Keeping|Undoable)` is new; `Pane::save` now raises the banners itself on `Conflict`/`Deleted`.

- [x] **Step 5: Window: messages, banner actions, Close Note**

`crates/burrow/src/app/window/mod.rs`:

```diff
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index 9281a7f..c9a0be2 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -5,6 +5,7 @@
 //! The note is a `pane::Pane`: it loads after its first frame, autosaves
 //! (FILE-02) and is saved before the window or the note goes (FILE-04).
 
+pub mod notice;
 pub mod pane;
 
 use super::sidebar::{Sidebar, SidebarEvent};
@@ -13,9 +14,10 @@ use super::vault::{RenameFailure, Vault, WinId, restored_size};
 use crate::i18n::{gettext, gettext_f};
 use crate::note_header::TitleEvent;
 use burrow_core::title;
-use burrow_core::vault::reprefix;
 use burrow_core::vault::state::{NewNotesIn, WindowState};
-use pane::{Pane, PaneSlot, SaveOutcome};
+use burrow_core::vault::watch::remap;
+use notice::{NoticeAction, NoticeKind};
+use pane::{DiskOutcome, Pane, PaneSlot, SaveOutcome};
 use relm4::adw::prelude::*;
 use relm4::gtk::{gio, glib};
 use relm4::prelude::*;
@@ -53,14 +55,22 @@ pub enum WinMsg {
         from: PathBuf,
         to: PathBuf,
     },
+    /// Several renames at once (VLT-08), applied simultaneously.
+    PathsRenamed(Vec<(PathBuf, PathBuf)>),
     /// The vault deleted an empty note: it leaves this window's history.
     PathRemoved(PathBuf),
     /// The title field of the pane with this serial (a message from a pane
     /// that has since been replaced is ignored).
     Title(u32, TitleEvent),
-    /// Task 11: the note changed on disk, or was deleted.
-    ChangedOnDisk,
-    DeletedOnDisk,
+    /// VLT-08: the file of this note changed on disk (and isn't what Burrow
+    /// wrote), or is gone. Ignored if the window shows another note by now.
+    ChangedOnDisk(PathBuf),
+    DeletedOnDisk(PathBuf),
+    /// `ChangedOnDisk` again, for a pane that hadn't loaded yet (the count
+    /// of tries so far).
+    DiskRetry(PathBuf, u32),
+    /// A button of the pane with this serial's disk banner (VLT-08).
+    Notice(u32, NoticeAction),
     Sidebar(SidebarEvent),
     /// NAV-07: Alt+Left and Alt+Right.
     Back,
@@ -79,8 +89,9 @@ pub enum WinMsg {
     RetrySave,
     /// close-request, Ctrl+W, or the vault closing every window.
     Close,
-    /// The vault's tree changed (renamed, moved, a folder appeared): the
-    /// sidebar re-opens its folders and finds the open note again.
+    /// The vault's tree changed (renamed, moved, notes or folders appeared
+    /// or went): the sidebar re-opens its folders and finds the open note
+    /// again, and the empty state says whether the vault has notes.
     TreeChanged,
 }
 
@@ -117,11 +128,9 @@ pub struct NoteWindow {
 }
 
 /// `list` with every path at or under `from` moved under `to`.
-fn remap_history(list: &mut [PathBuf], from: &Path, to: &Path) {
+fn remap_history(list: &mut [PathBuf], renames: &[(PathBuf, PathBuf)]) {
     for p in list.iter_mut() {
-        if let Some(n) = reprefix(p, from, to) {
-            *p = n;
-        }
+        *p = remap(p, renames);
     }
 }
 
@@ -463,6 +472,10 @@ impl Component for NoteWindow {
             WinMsg::TreeChanged => {
                 self.sidebar.reapply_expanded();
                 self.sidebar.select(self.shown_rel().as_deref());
+                // WIN-05: "No Notes Yet" is only true while the vault is empty.
+                if self.shown.borrow().is_none() {
+                    self.show_empty();
+                }
             }
             WinMsg::OpenInNewWindow(rel) | WinMsg::Sidebar(SidebarEvent::OpenInNewWindow(rel)) => {
                 self.vault.new_window(Some(rel));
@@ -472,7 +485,8 @@ impl Component for NoteWindow {
                     p.set_raw(on);
                 }
             }
-            WinMsg::PathRenamed { from, to } => self.apply_renamed(&from, &to),
+            WinMsg::PathRenamed { from, to } => self.apply_renamed(&[(from, to)]),
+            WinMsg::PathsRenamed(pairs) => self.apply_renamed(&pairs),
             WinMsg::PathRemoved(gone) => {
                 self.back.retain(|p| *p != gone);
                 self.forward.retain(|p| *p != gone);
@@ -557,8 +571,13 @@ impl Component for NoteWindow {
                 root.destroy();
                 self.vault.window_closed(self.id);
             }
-            // Handled by the tasks that send them.
-            WinMsg::ChangedOnDisk | WinMsg::DeletedOnDisk => {}
+            WinMsg::ChangedOnDisk(rel) => self.disk_changed(rel, 0, &sender),
+            WinMsg::DiskRetry(rel, tries) => self.disk_changed(rel, tries, &sender),
+            WinMsg::DeletedOnDisk(rel) => self.disk_deleted(rel),
+            WinMsg::Notice(serial, action) if serial == self.serial => {
+                self.notice_action(action, &sender);
+            }
+            WinMsg::Notice(..) => {}
         }
     }
 }
@@ -629,18 +648,109 @@ impl NoteWindow {
             .map(|p| (p.name(), p.save(&self.vault)));
         match outcome {
             Some((name, SaveOutcome::Failed)) => self.show_save_failed(&name),
-            Some((_, SaveOutcome::Saved | SaveOutcome::Clean)) => {
-                // Taken first: `dismiss` runs the toast's own handler, which
-                // borrows the slot too.
-                let toast = self.save_toast.borrow_mut().take();
-                if let Some(t) = toast {
-                    t.dismiss();
+            Some((_, SaveOutcome::Saved | SaveOutcome::Clean)) => self.clear_save_toast(),
+            // The pane has put up its disk banner (VLT-08).
+            _ => {}
+        }
+        self.retitle();
+    }
+
+    /// Dismiss the failed-save toast, if it is up.
+    fn clear_save_toast(&self) {
+        // Taken first: `dismiss` runs the toast's own handler, which borrows
+        // the slot too.
+        let toast = self.save_toast.borrow_mut().take();
+        if let Some(t) = toast {
+            t.dismiss();
+        }
+    }
+
+    /// VLT-08: the shown note's file changed. With no unsaved edits the
+    /// pane reloads silently; with edits it puts up the conflict banner.
+    fn disk_changed(&mut self, rel: PathBuf, tries: u32, sender: &ComponentSender<Self>) {
+        if self.shown_rel().as_ref() != Some(&rel) {
+            return;
+        }
+        let outcome = self.shown.borrow_mut().as_mut().map(Pane::disk_changed);
+        // At most 50 tries (5 s): a pane that never loads isn't chased for ever.
+        if outcome == Some(DiskOutcome::NotReady) && tries < 50 {
+            let s = sender.input_sender().clone();
+            glib::timeout_add_local_once(Duration::from_millis(100), move || {
+                s.send(WinMsg::DiskRetry(rel, tries + 1)).ok();
+            });
+        }
+    }
+
+    /// VLT-08: the shown note's file is gone.
+    fn disk_deleted(&mut self, rel: PathBuf) {
+        if self.shown_rel().as_ref() != Some(&rel) {
+            return;
+        }
+        if let Some(p) = self.shown.borrow_mut().as_mut()
+            && p.notice_kind() != Some(NoticeKind::Deleted)
+        {
+            p.disk_deleted();
+        }
+    }
+
+    /// VLT-08: a button of the disk banner.
+    fn notice_action(&mut self, action: NoticeAction, sender: &ComponentSender<Self>) {
+        match action {
+            NoticeAction::KeepMine => self.keep_mine(),
+            NoticeAction::Reload => {
+                // The buffer is replaced as one undo step (E1).
+                let ok = self
+                    .shown
+                    .borrow_mut()
+                    .as_mut()
+                    .is_some_and(Pane::reload_undoable);
+                if ok && let Some(p) = self.shown.borrow().as_ref() {
+                    p.grab_focus();
                 }
             }
-            // Task 11 shows the banners for these.
+            NoticeAction::CloseNote => self.close_note(sender),
+        }
+    }
+
+    /// Keep Mine (both banners): the buffer goes to disk now, over whatever
+    /// is there or re-creating the file.
+    fn keep_mine(&mut self) {
+        if let Some(id) = self.autosave.take() {
+            id.remove();
+        }
+        let outcome = self
+            .shown
+            .borrow_mut()
+            .as_mut()
+            .map(|p| (p.name(), p.rel().to_path_buf(), p.save_forced(&self.vault)));
+        match outcome {
+            Some((_, rel, SaveOutcome::Saved)) => {
+                self.clear_save_toast();
+                // A deleted note left the recent list.
+                self.vault.note_viewed(&rel);
+                self.retitle();
+                if let Some(p) = self.shown.borrow().as_ref() {
+                    p.grab_focus();
+                }
+            }
+            Some((name, _, SaveOutcome::Failed)) => self.show_save_failed(&name),
             _ => {}
         }
-        self.retitle();
+    }
+
+    /// Close Note on the deleted banner: the most recent note that isn't open
+    /// elsewhere, or the empty state. The buffer's text is given up.
+    fn close_note(&mut self, sender: &ComponentSender<Self>) {
+        if let Some(id) = self.autosave.take() {
+            id.remove();
+        }
+        self.clear_save_toast();
+        if let Some(next) = self.vault.recent_unopened()
+            && self.show(next, sender)
+        {
+            return;
+        }
+        self.show_empty();
     }
 
     /// NOTE-03: the note was written, so an auto-titled note's name follows
@@ -666,7 +776,7 @@ impl NoteWindow {
             return;
         }
         match self.vault.rename_note(&rel, &want) {
-            Ok(to) => self.apply_renamed(&rel, &to),
+            Ok(to) => self.apply_renamed(&[(rel, to)]),
             Err(e) => eprintln!("burrow: can't retitle {}: {e:?}", rel.display()),
         }
     }
@@ -681,12 +791,13 @@ impl NoteWindow {
 
     /// `from` is now `to` (the vault has moved everything else): this
     /// window's note and history follow. Safe to run twice.
-    fn apply_renamed(&mut self, from: &Path, to: &Path) {
-        remap_history(&mut self.back, from, to);
-        remap_history(&mut self.forward, from, to);
+    fn apply_renamed(&mut self, renames: &[(PathBuf, PathBuf)]) {
+        remap_history(&mut self.back, renames);
+        remap_history(&mut self.forward, renames);
         self.siblings = None;
         if let Some(cur) = self.shown_rel()
-            && let Some(new) = reprefix(&cur, from, to)
+            && let new = remap(&cur, renames)
+            && new != cur
         {
             if let Some(p) = self.shown.borrow_mut().as_mut() {
                 p.set_rel(&self.vault, &new);
@@ -779,7 +890,7 @@ impl NoteWindow {
                 match self.vault.rename_note(&rel, &text) {
                     Ok(to) => {
                         self.vault.fix_title(&to);
-                        self.apply_renamed(&rel, &to);
+                        self.apply_renamed(&[(rel.clone(), to)]);
                         if explicit {
                             body(self);
                         }
@@ -874,6 +985,7 @@ impl NoteWindow {
             .unwrap_or(false);
         let s = sender.input_sender().clone();
         let s2 = s.clone();
+        let s3 = s.clone();
         let serial = self.serial.wrapping_add(1);
         let pane = match Pane::open(
             &self.vault,
@@ -885,6 +997,9 @@ impl NoteWindow {
             move |ev| {
                 s2.send(WinMsg::Title(serial, ev)).ok();
             },
+            move |a| {
+                s3.send(WinMsg::Notice(serial, a)).ok();
+            },
         ) {
             Ok(p) => p,
             Err(e) => {
@@ -1021,7 +1136,17 @@ mod tests {
     #[test]
     fn history_follows_a_rename() {
         let mut h: Vec<PathBuf> = ["A/x.md", "AB/y.md", "A"].map(PathBuf::from).into();
-        remap_history(&mut h, Path::new("A"), Path::new("Z/Q"));
+        remap_history(&mut h, &[("A".into(), "Z/Q".into())]);
         assert_eq!(h, ["Z/Q/x.md", "AB/y.md", "Z/Q"].map(PathBuf::from));
     }
+    #[test]
+    fn history_follows_a_swap_simultaneously() {
+        let mut h: Vec<PathBuf> = ["a.md", "b.md", "c.md"].map(PathBuf::from).into();
+        let swap = [
+            ("a.md".into(), "b.md".into()),
+            ("b.md".into(), "a.md".into()),
+        ];
+        remap_history(&mut h, &swap);
+        assert_eq!(h, ["b.md", "a.md", "c.md"].map(PathBuf::from));
+    }
 }
```

Run: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

Expect: `ChangedOnDisk(PathBuf)`/`DeletedOnDisk(PathBuf)` are ignored when the window shows another note; a pane that hasn't loaded yet (G17) is asked again after 100 ms.

- [x] **Step 6: Vault: watcher bridge, `apply`, tests**

`crates/burrow/src/app/vault.rs`:

```diff
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index d63ef34..60d3b04 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -15,9 +15,10 @@ use super::dialogs::{UnsavedChoice, unsaved_changes};
 use super::sidebar::{Sidebar, TreeStore};
 use super::window::pane::{Pane, PaneSlot};
 use super::window::{NoteWindow, WinInit, WinMsg};
-use burrow_core::fs::ContentHash;
+use burrow_core::fs::{ContentHash, content_hash};
 use burrow_core::title::{self, RenameError, TitleError};
 use burrow_core::vault::state::{self, VaultSettings, VaultState, WindowState};
+use burrow_core::vault::watch::{Change, VaultWatcher};
 use burrow_core::vault::{self, Entry, EntryKind};
 use relm4::adw;
 use relm4::gtk::{gio, glib, prelude::*};
@@ -118,6 +119,11 @@ fn stems_in(dir: &Path, except: Option<&OsStr>) -> io::Result<Vec<String>> {
     Ok(stems)
 }
 
+/// The pane has edits that a changed or deleted file keeps from being saved.
+fn pane_is_stuck(slot: &PaneSlot) -> bool {
+    slot.borrow().as_ref().is_some_and(Pane::is_stuck)
+}
+
 struct WinEntry {
     ctl: Controller<NoteWindow>,
     /// The window's note, shared so `confirm_leave` can save it (FILE-04).
@@ -154,6 +160,11 @@ struct Inner {
     confirming: bool,
     /// Every window's sidebar, so one rename can reach them all (Task 10).
     sidebars: BTreeMap<WinId, Sidebar>,
+    /// Dropping it stops the watch (VLT-08).
+    watcher: Option<VaultWatcher>,
+    /// Tests: every message `send` was asked to deliver, as `Debug` text.
+    #[cfg(test)]
+    sent: Vec<(WinId, String)>,
 }
 
 #[derive(Clone)]
@@ -172,7 +183,7 @@ fn live_size(w: &adw::ApplicationWindow) -> (i32, i32) {
 
 impl Vault {
     /// Scan the vault and load `.burrow/`. Starts nothing: no window, no
-    /// watcher (Task 11).
+    /// watcher (`start_watching`).
     pub fn open(root: PathBuf, settings: gio::Settings) -> io::Result<Vault> {
         let entries = vault::scan(&root)?;
         let tree = TreeStore::new(&entries);
@@ -191,6 +202,9 @@ impl Vault {
             written: HashMap::new(),
             confirming: false,
             sidebars: BTreeMap::new(),
+            watcher: None,
+            #[cfg(test)]
+            sent: Vec::new(),
         }))))
     }
 
@@ -263,7 +277,7 @@ impl Vault {
 
     /// The most recently viewed note that still exists and isn't open in a
     /// window (WIN-01 New Window).
-    fn recent_unopened(&self) -> Option<PathBuf> {
+    pub fn recent_unopened(&self) -> Option<PathBuf> {
         let b = self.0.borrow();
         b.state
             .most_recent_except(&|p| b.claims.owner(p).is_some() || !b.root.join(p).is_file())
@@ -371,6 +385,8 @@ impl Vault {
 
     /// Message a window.
     pub fn send(&self, win: WinId, msg: WinMsg) {
+        #[cfg(test)]
+        self.0.borrow_mut().sent.push((win, format!("{msg:?}")));
         if let Some(e) = self.0.borrow().windows.get(&win) {
             e.ctl.sender().send(msg).ok();
         }
@@ -436,11 +452,291 @@ impl Vault {
     }
 
     /// The hash of what Burrow last wrote to `rel`, if it has.
-    #[allow(dead_code)] // Task 11's watcher
     pub fn last_written(&self, rel: &Path) -> Option<ContentHash> {
         self.0.borrow().written.get(rel).copied()
     }
 
+    /// VLT-08: watch the vault. The debouncer's thread sends each batch of
+    /// changes down a channel; a future on the main loop applies them. It
+    /// holds only a `Weak`, so it ends with the vault (dropping the watcher
+    /// drops the sender).
+    pub fn start_watching(&self) {
+        let (tx, rx) = relm4::channel::<Vec<Change>>();
+        let root = self.root();
+        match VaultWatcher::start(&root, move |batch| {
+            tx.send(batch).ok();
+        }) {
+            Ok(w) => self.0.borrow_mut().watcher = Some(w),
+            Err(e) => eprintln!("burrow: can't watch {}: {e}", root.display()),
+        }
+        let weak = Rc::downgrade(&self.0);
+        relm4::spawn_local(async move {
+            while let Some(batch) = rx.recv().await {
+                let Some(inner) = weak.upgrade() else { break };
+                Vault(inner).apply(batch);
+            }
+        });
+    }
+
+    /// VLT-08: what happened outside Burrow. Judged against the disk as it is
+    /// now, so every step is safe to repeat (Burrow's own renames and saves
+    /// arrive here too, after they were applied).
+    ///
+    /// 1. Renames go through `path_renamed`, simultaneously: a lone one
+    ///    directly, several as `from -> temporary -> to` so a swap works.
+    ///    One whose target is gone again, or that overwrote a note, is
+    ///    handled by looking at the disk instead.
+    /// 2. Each changed path (and the folder above one the tree doesn't
+    ///    know) is diffed against the scan: additions and removals reach
+    ///    `entries`, the tree, `state.json` and the windows' histories. A
+    ///    `Present` folder is scanned, which finds what `mkdir -p` made
+    ///    before its watch existed.
+    /// 3. An open note whose file is gone, after a rescan if a rename left
+    ///    it missing, gets `DeletedOnDisk`; one reported `Present` whose
+    ///    content isn't what Burrow last wrote gets `ChangedOnDisk`.
+    fn apply(&self, batch: Vec<Change>) {
+        let root = self.root();
+        let mut rescan = false;
+        let mut renames = Vec::new();
+        let mut paths: Vec<PathBuf> = Vec::new();
+        let mut present_files: Vec<PathBuf> = Vec::new();
+        for c in batch {
+            match c {
+                Change::Rescan => rescan = true,
+                Change::Renamed { from, to } => renames.push((from, to)),
+                Change::Present { path, is_dir } => {
+                    if !is_dir {
+                        present_files.push(path.clone());
+                    }
+                    paths.push(path);
+                }
+                Change::Removed(path) => paths.push(path),
+            }
+        }
+        let before = paths.len();
+        rescan |= self.apply_renames(&renames, &mut paths);
+        // What a rename landed on (a note it replaced) changed content too.
+        present_files.extend(paths[before..].iter().cloned());
+        let mut changed = false;
+        if rescan {
+            changed |= self.sync_subtree(Path::new(""));
+        } else {
+            let mut done: BTreeSet<PathBuf> = BTreeSet::new();
+            for p in paths {
+                if done.insert(p.clone()) {
+                    changed |= self.sync_subtree(&p);
+                }
+            }
+        }
+        // A rename can leave an open note where nothing is (nested renames in
+        // one batch have no single answer, watch::remap): look at the whole
+        // vault before calling it deleted.
+        let claims = self.claimed();
+        if !rescan && !renames.is_empty() && claims.iter().any(|(_, n)| !root.join(n).is_file()) {
+            changed |= self.sync_subtree(Path::new(""));
+        }
+        for (win, note) in claims {
+            if !root.join(&note).is_file() {
+                self.send(win, WinMsg::DeletedOnDisk(note));
+            } else if (rescan || present_files.contains(&note)) && self.is_outside_write(&note) {
+                self.send(win, WinMsg::ChangedOnDisk(note));
+            }
+        }
+        if changed {
+            let ids: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
+            for id in ids {
+                self.send(id, WinMsg::TreeChanged);
+            }
+            self.save_state();
+        }
+    }
+
+    /// The notes the windows have, by window.
+    fn claimed(&self) -> Vec<(WinId, PathBuf)> {
+        self.0
+            .borrow()
+            .claims
+            .0
+            .iter()
+            .map(|(w, n)| (*w, n.clone()))
+            .collect()
+    }
+
+    /// Whether the vault has an entry at `rel`.
+    fn knows(&self, rel: &Path) -> bool {
+        self.0.borrow().entries.iter().any(|e| e.path == rel)
+    }
+
+    /// VLT-08: the file's content isn't what Burrow last wrote there (or
+    /// Burrow hasn't written it). Burrow's own saves compare equal and are
+    /// ignored by hash, never by timing. The record is dropped once an
+    /// outside change is passed on, so a later change back to the old text
+    /// isn't mistaken for Burrow's own write.
+    fn is_outside_write(&self, rel: &Path) -> bool {
+        let root = self.root();
+        let Ok(bytes) = std::fs::read(root.join(rel)) else {
+            return false;
+        };
+        let hash = content_hash(&bytes);
+        if self.last_written(rel) == Some(hash) {
+            return false;
+        }
+        self.0.borrow_mut().written.remove(rel);
+        true
+    }
+
+    /// Step 1 of `apply`. Returns true if a rescan is needed. Paths whose
+    /// state should be looked at on the disk go into `look`.
+    fn apply_renames(&self, renames: &[(PathBuf, PathBuf)], look: &mut Vec<PathBuf>) -> bool {
+        let root = self.root();
+        let mut rescan = false;
+        let mut live: Vec<(&PathBuf, &PathBuf)> = Vec::new();
+        for (from, to) in renames {
+            if !self.knows(from) {
+                // Burrow's own rename, already applied, or something the
+                // vault never saw: just look at where it is now.
+                look.push(to.clone());
+            } else if vault::entry_at(&root, to).is_none() {
+                // Moved again or deleted within the batch.
+                rescan = true;
+            } else if self.knows(to) && !renames.iter().any(|(f, _)| f == to) {
+                // It replaced a note: the old one is gone, the other changed.
+                look.push(from.clone());
+                look.push(to.clone());
+            } else {
+                live.push((from, to));
+            }
+        }
+        match live.as_slice() {
+            [] => {}
+            [(from, to)] => self.path_renamed(from, to),
+            _ => {
+                let pairs: Vec<(PathBuf, PathBuf)> = live
+                    .iter()
+                    .map(|(f, t)| ((*f).clone(), (*t).clone()))
+                    .collect();
+                self.path_renamed_all(&pairs);
+            }
+        }
+        rescan
+    }
+
+    /// Step 2 of `apply`: make `entries`, the tree and the rest agree with
+    /// the disk at `rel` (everything if it is empty). Returns true if the
+    /// tree changed.
+    fn sync_subtree(&self, rel: &Path) -> bool {
+        let root = self.root();
+        // A path under a folder the vault doesn't know (a file made in a
+        // folder made a moment before) is found through the folder.
+        let top = rel
+            .ancestors()
+            .filter(|a| !a.as_os_str().is_empty() && !self.knows(a))
+            .last()
+            .unwrap_or(rel);
+        let rel = top;
+        let rooted = rel.as_os_str().is_empty();
+        let fresh: Vec<Entry> = if rooted {
+            match vault::scan(&root) {
+                Ok(e) => e,
+                Err(e) => {
+                    eprintln!("burrow: can't scan {}: {e}", root.display());
+                    return false;
+                }
+            }
+        } else {
+            let mut v = Vec::new();
+            if let Some(e) = vault::entry_at(&root, rel) {
+                let folder = e.kind == EntryKind::Folder;
+                v.push(e);
+                if folder {
+                    match vault::scan_folder(&root, rel) {
+                        Ok(more) => v.extend(more),
+                        Err(e) => {
+                            eprintln!("burrow: can't scan {}: {e}", root.join(rel).display());
+                            return false;
+                        }
+                    }
+                }
+            }
+            v
+        };
+        let is_folder = |e: &Entry| e.kind == EntryKind::Folder;
+        let (added, removed, updated) = {
+            let b = self.0.borrow();
+            let old: HashMap<&Path, &Entry> = b
+                .entries
+                .iter()
+                .filter(|e| rooted || e.path.starts_with(rel))
+                .map(|e| (e.path.as_path(), e))
+                .collect();
+            let new: HashMap<&Path, &Entry> = fresh.iter().map(|e| (e.path.as_path(), e)).collect();
+            let same_shape = |p: &Path| match (old.get(p), new.get(p)) {
+                (Some(o), Some(n)) => is_folder(o) == is_folder(n),
+                _ => false,
+            };
+            let removed: Vec<Entry> = old
+                .iter()
+                .filter(|(p, _)| !same_shape(p))
+                .map(|(_, e)| (*e).clone())
+                .collect();
+            let added: Vec<Entry> = fresh
+                .iter()
+                .filter(|e| !same_shape(&e.path))
+                .cloned()
+                .collect();
+            let updated: Vec<Entry> = fresh
+                .iter()
+                .filter(|e| same_shape(&e.path) && old.get(e.path.as_path()) != Some(e))
+                .cloned()
+                .collect();
+            (added, removed, updated)
+        };
+        if added.is_empty() && removed.is_empty() && updated.is_empty() {
+            return false;
+        }
+        let tree = {
+            let mut b = self.0.borrow_mut();
+            let gone: BTreeSet<&Path> = removed.iter().map(|e| e.path.as_path()).collect();
+            b.entries.retain(|e| !gone.contains(e.path.as_path()));
+            for e in &removed {
+                // The recent list and the rest; a window that still shows
+                // the note keeps its claim until it closes the note.
+                b.state.remove_path(&e.path);
+                b.written.remove(&e.path);
+            }
+            for u in &updated {
+                if let Some(e) = b.entries.iter_mut().find(|e| e.path == u.path) {
+                    *e = u.clone();
+                }
+            }
+            if !added.is_empty() {
+                b.entries.extend(added.iter().cloned());
+                vault::sort_entries(&mut b.entries);
+            }
+            b.tree.clone()
+        };
+        for e in &removed {
+            tree.remove(&e.path);
+        }
+        // A folder is scanned by the tree, so its notes may already be in.
+        for e in &added {
+            tree.insert(&root, &e.path, is_folder(e));
+        }
+        let ids: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
+        for e in removed
+            .iter()
+            .filter(|e| matches!(e.kind, EntryKind::Note { .. }))
+        {
+            for id in &ids {
+                self.send(*id, WinMsg::PathRemoved(e.path.clone()));
+            }
+        }
+        if !removed.is_empty() || !added.is_empty() {
+            self.reselect_all();
+        }
+        !removed.is_empty() || !added.is_empty()
+    }
+
     /// FILE-04: save the notes of `wins` (every window if `None`) and, for any
     /// that can't be saved, ask whether to leave anyway. `true` means go
     /// ahead: everything is saved, or the user discarded what couldn't be.
@@ -493,6 +789,10 @@ impl Vault {
                             discards.push(slot.clone());
                             break;
                         }
+                        // Edits stuck behind a disk banner (VLT-08) can't be
+                        // saved by trying again: the user has to choose
+                        // there, so the window stays, with the banner.
+                        UnsavedChoice::TryAgain if pane_is_stuck(slot) => return false,
                         UnsavedChoice::TryAgain => {}
                     }
                 }
@@ -604,6 +904,39 @@ impl Vault {
     /// folders follow it (G15), as do `state.json`, the claims and the
     /// scan; every window is told, to move its note and its history.
     pub fn path_renamed(&self, from: &Path, to: &Path) {
+        self.move_paths(from, to);
+        self.send_all(|| WinMsg::PathRenamed {
+            from: from.to_path_buf(),
+            to: to.to_path_buf(),
+        });
+        self.save_state();
+    }
+
+    /// Several renames that happened at once (a swap, a chain): every `from`
+    /// leaves first, through a temporary name, so none steps on another. The
+    /// windows get the final mapping once, to apply simultaneously
+    /// (`watch::remap`), so none ever sees a temporary name.
+    fn path_renamed_all(&self, pairs: &[(PathBuf, PathBuf)]) {
+        let tmp = |i: usize| PathBuf::from(format!(".burrow-moving-{i}"));
+        for (i, (from, _)) in pairs.iter().enumerate() {
+            self.move_paths(from, &tmp(i));
+        }
+        for (i, (_, to)) in pairs.iter().enumerate() {
+            self.move_paths(&tmp(i), to);
+        }
+        self.send_all(|| WinMsg::PathsRenamed(pairs.to_vec()));
+        self.save_state();
+    }
+
+    fn send_all(&self, msg: impl Fn() -> WinMsg) {
+        let ids: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
+        for id in ids {
+            self.send(id, msg());
+        }
+    }
+
+    /// `path_renamed` without telling the windows or writing `state.json`.
+    fn move_paths(&self, from: &Path, to: &Path) {
         let (tree, sidebars) = {
             let b = self.0.borrow();
             (
@@ -624,6 +957,7 @@ impl Vault {
                     e.path = p;
                 }
             }
+            vault::sort_entries(&mut b.entries);
             b.claims.renamed(from, to);
             let written = std::mem::take(&mut b.written);
             b.written = written
@@ -635,17 +969,6 @@ impl Vault {
             s.reapply_expanded();
         }
         self.reselect_all();
-        let ids: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
-        for id in ids {
-            self.send(
-                id,
-                WinMsg::PathRenamed {
-                    from: from.to_path_buf(),
-                    to: to.to_path_buf(),
-                },
-            );
-        }
-        self.save_state();
     }
 
     /// Every sidebar selects its window's note again (a row moved or went).
@@ -1029,4 +1352,274 @@ mod tests {
             Err(RenameFailure::Io(_))
         ));
     }
+
+    // VLT-08: `apply`, driven with the changes the watcher would report.
+
+    fn present(path: &str, is_dir: bool) -> Change {
+        Change::Present {
+            path: path.into(),
+            is_dir,
+        }
+    }
+
+    fn note_paths(v: &Vault) -> Vec<String> {
+        v.notes()
+            .iter()
+            .map(|p| p.to_string_lossy().into_owned())
+            .collect()
+    }
+
+    #[test]
+    fn outside_additions_reach_the_tree_and_has_notes() {
+        let dir = tempfile::tempdir().unwrap();
+        let v = vault_in(dir.path());
+        assert!(!v.has_notes());
+        write(dir.path(), "new.md", "x");
+        write(dir.path(), "pic.png", "x");
+        v.apply(vec![present("new.md", false), present("pic.png", false)]);
+        assert!(v.has_notes());
+        assert_eq!(note_paths(&v), ["new.md"]);
+        assert!(v.tree().contains(Path::new("new.md")));
+        // Images are known to the index, not the tree.
+        assert!(!v.tree().contains(Path::new("pic.png")));
+        assert!(v.knows(Path::new("pic.png")));
+        // The same event again changes nothing.
+        v.apply(vec![present("new.md", false)]);
+        assert_eq!(note_paths(&v), ["new.md"]);
+    }
+
+    #[test]
+    fn mkdir_p_with_a_file_is_found_through_the_folder() {
+        let dir = tempfile::tempdir().unwrap();
+        let v = vault_in(dir.path());
+        // The watcher reports only `a` (a Present folder), never the file.
+        write(dir.path(), "a/b/c/d.md", "x");
+        v.apply(vec![present("a", true)]);
+        assert_eq!(note_paths(&v), ["a/b/c/d.md"]);
+        assert!(v.tree().contains(Path::new("a/b/c/d.md")));
+        // A file reported under a folder the vault doesn't know yet.
+        write(dir.path(), "p/q/e.md", "x");
+        v.apply(vec![present("p/q/e.md", false)]);
+        assert!(v.tree().contains(Path::new("p/q/e.md")));
+    }
+
+    #[test]
+    fn outside_removals_leave_everything() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "x");
+        write(dir.path(), "F/b.md", "x");
+        let v = vault_in(dir.path());
+        v.note_viewed(Path::new("a.md"));
+        v.note_viewed(Path::new("F/b.md"));
+        v.note_written(Path::new("a.md"), content_hash(b"x"));
+        std::fs::remove_file(dir.path().join("a.md")).unwrap();
+        std::fs::remove_dir_all(dir.path().join("F")).unwrap();
+        v.apply(vec![
+            Change::Removed("a.md".into()),
+            Change::Removed("F".into()),
+        ]);
+        assert!(!v.has_notes());
+        assert!(!v.tree().contains(Path::new("a.md")));
+        assert!(!v.tree().contains(Path::new("F/b.md")));
+        assert!(v.0.borrow().state.recent.is_empty());
+        assert_eq!(v.last_written(Path::new("a.md")), None);
+        // Gone and back in one batch: it is there.
+        write(dir.path(), "a.md", "y");
+        v.apply(vec![Change::Removed("a.md".into()), present("a.md", false)]);
+        assert_eq!(note_paths(&v), ["a.md"]);
+    }
+
+    #[test]
+    fn outside_renames_follow_and_never_repeat_burrows_own() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "x");
+        write(dir.path(), "F/n.md", "x");
+        let v = vault_in(dir.path());
+        v.claim(WinId(1), Path::new("a.md")).unwrap();
+        std::fs::rename(dir.path().join("a.md"), dir.path().join("b.md")).unwrap();
+        v.apply(vec![Change::Renamed {
+            from: "a.md".into(),
+            to: "b.md".into(),
+        }]);
+        assert_eq!(v.0.borrow().claims.owner(Path::new("b.md")), Some(WinId(1)));
+        assert!(v.tree().contains(Path::new("b.md")));
+        assert!(!v.tree().contains(Path::new("a.md")));
+        // A folder, with what is in it.
+        std::fs::rename(dir.path().join("F"), dir.path().join("G")).unwrap();
+        v.apply(vec![Change::Renamed {
+            from: "F".into(),
+            to: "G".into(),
+        }]);
+        assert!(v.tree().contains(Path::new("G/n.md")));
+        assert_eq!(note_paths(&v), ["G/n.md", "b.md"]);
+        // Burrow's own rename was applied when it was made; the watcher's
+        // report of it afterwards changes nothing.
+        let to = v.rename_note(Path::new("b.md"), "c").unwrap();
+        assert_eq!(to, Path::new("c.md"));
+        v.apply(vec![Change::Renamed {
+            from: "b.md".into(),
+            to: "c.md".into(),
+        }]);
+        assert_eq!(note_paths(&v), ["G/n.md", "c.md"]);
+        assert_eq!(v.0.borrow().claims.owner(Path::new("c.md")), Some(WinId(1)));
+    }
+
+    #[test]
+    fn a_swap_in_one_batch_is_simultaneous() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "A");
+        write(dir.path(), "b.md", "B");
+        let v = vault_in(dir.path());
+        v.claim(WinId(1), Path::new("a.md")).unwrap();
+        v.claim(WinId(2), Path::new("b.md")).unwrap();
+        v.note_viewed(Path::new("a.md"));
+        let (a, b, t) = (
+            dir.path().join("a.md"),
+            dir.path().join("b.md"),
+            dir.path().join("t"),
+        );
+        std::fs::rename(&a, &t).unwrap();
+        std::fs::rename(&b, &a).unwrap();
+        std::fs::rename(&t, &b).unwrap();
+        v.apply(vec![
+            Change::Renamed {
+                from: "a.md".into(),
+                to: "b.md".into(),
+            },
+            Change::Renamed {
+                from: "b.md".into(),
+                to: "a.md".into(),
+            },
+        ]);
+        let c = v.0.borrow();
+        assert_eq!(c.claims.owner(Path::new("b.md")), Some(WinId(1)));
+        assert_eq!(c.claims.owner(Path::new("a.md")), Some(WinId(2)));
+        assert_eq!(c.state.recent, [PathBuf::from("b.md")]);
+        drop(c);
+        assert_eq!(note_paths(&v), ["a.md", "b.md"]);
+        assert!(v.tree().contains(Path::new("a.md")) && v.tree().contains(Path::new("b.md")));
+    }
+
+    #[test]
+    fn a_rename_over_a_note_is_a_removal_and_a_change() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "A");
+        write(dir.path(), "b.md", "B");
+        let v = vault_in(dir.path());
+        std::fs::rename(dir.path().join("a.md"), dir.path().join("b.md")).unwrap();
+        v.apply(vec![Change::Renamed {
+            from: "a.md".into(),
+            to: "b.md".into(),
+        }]);
+        assert_eq!(note_paths(&v), ["b.md"]);
+        assert_eq!(v.0.borrow().entries.len(), 1);
+    }
+
+    #[test]
+    fn a_rename_that_left_its_target_rescans() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "A");
+        let v = vault_in(dir.path());
+        // Moved on again before the batch ended: only c.md is there.
+        std::fs::rename(dir.path().join("a.md"), dir.path().join("c.md")).unwrap();
+        v.apply(vec![Change::Renamed {
+            from: "a.md".into(),
+            to: "b.md".into(),
+        }]);
+        assert_eq!(note_paths(&v), ["c.md"]);
+    }
+
+    #[test]
+    fn own_writes_are_told_from_outside_ones_by_hash() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "mine");
+        let v = vault_in(dir.path());
+        let a = Path::new("a.md");
+        assert!(v.is_outside_write(a), "never written by Burrow");
+        v.note_written(a, content_hash(b"mine"));
+        assert!(!v.is_outside_write(a), "the file is what Burrow wrote");
+        assert!(!v.is_outside_write(a), "and still is, however often asked");
+        write(dir.path(), "a.md", "theirs");
+        assert!(v.is_outside_write(a));
+        // The record went with it: the old text coming back is outside too.
+        write(dir.path(), "a.md", "mine");
+        assert!(v.is_outside_write(a));
+        // Gone is not a change of content.
+        std::fs::remove_file(dir.path().join(a)).unwrap();
+        assert!(!v.is_outside_write(a));
+    }
+    fn sent(v: &Vault) -> Vec<(WinId, String)> {
+        std::mem::take(&mut v.0.borrow_mut().sent)
+    }
+
+    #[test]
+    fn a_rename_onto_an_open_note_tells_its_window() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "open.md", "mine");
+        write(dir.path(), "other.md", "theirs");
+        let v = vault_in(dir.path());
+        v.claim(WinId(1), Path::new("open.md")).unwrap();
+        v.claim(WinId(2), Path::new("other.md")).unwrap();
+        std::fs::rename(dir.path().join("other.md"), dir.path().join("open.md")).unwrap();
+        v.apply(vec![Change::Renamed {
+            from: "other.md".into(),
+            to: "open.md".into(),
+        }]);
+        let sent = sent(&v);
+        assert!(
+            sent.contains(&(WinId(1), "ChangedOnDisk(\"open.md\")".into())),
+            "{sent:?}"
+        );
+        assert!(
+            sent.contains(&(WinId(2), "DeletedOnDisk(\"other.md\")".into())),
+            "{sent:?}"
+        );
+    }
+
+    #[test]
+    fn a_deleted_open_note_tells_its_window_and_a_change_does_too() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "x");
+        write(dir.path(), "b.md", "x");
+        let v = vault_in(dir.path());
+        v.claim(WinId(1), Path::new("a.md")).unwrap();
+        v.claim(WinId(2), Path::new("b.md")).unwrap();
+        std::fs::remove_file(dir.path().join("a.md")).unwrap();
+        write(dir.path(), "b.md", "y");
+        v.apply(vec![Change::Removed("a.md".into()), present("b.md", false)]);
+        let sent = sent(&v);
+        assert!(sent.contains(&(WinId(1), "DeletedOnDisk(\"a.md\")".into())));
+        assert!(sent.contains(&(WinId(2), "ChangedOnDisk(\"b.md\")".into())));
+        // Burrow's own write of b.md is not reported.
+        v.note_written(Path::new("b.md"), content_hash(b"y"));
+        v.apply(vec![present("b.md", false)]);
+        assert!(!sent_has(&v, "ChangedOnDisk"));
+    }
+
+    fn sent_has(v: &Vault, what: &str) -> bool {
+        sent(v).iter().any(|(_, m)| m.contains(what))
+    }
+
+    #[test]
+    fn a_deleted_note_on_show_doesnt_rescan_every_batch() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "x");
+        let v = vault_in(dir.path());
+        v.claim(WinId(1), Path::new("a.md")).unwrap();
+        std::fs::remove_file(dir.path().join("a.md")).unwrap();
+        v.apply(vec![Change::Removed("a.md".into())]);
+        // Made but never reported: only a rescan would find it.
+        write(dir.path(), "unreported.md", "x");
+        write(dir.path(), "seen.md", "x");
+        v.apply(vec![present("seen.md", false)]);
+        assert_eq!(note_paths(&v), ["seen.md"]);
+        // A batch with a rename does look at the whole vault.
+        write(dir.path(), "c.md", "x");
+        std::fs::rename(dir.path().join("c.md"), dir.path().join("d.md")).unwrap();
+        v.apply(vec![Change::Renamed {
+            from: "c.md".into(),
+            to: "d.md".into(),
+        }]);
+        assert!(note_paths(&v).contains(&"unreported.md".to_string()));
+    }
 }
```

`crates/burrow/src/app/app.rs`:

```diff
diff --git a/crates/burrow/src/app/app.rs b/crates/burrow/src/app/app.rs
index 689a8dc..aa0d3b2 100644
--- a/crates/burrow/src/app/app.rs
+++ b/crates/burrow/src/app/app.rs
@@ -104,6 +104,7 @@ impl App {
     fn switch_vault(&mut self, vault: Vault) {
         crate::settings::remember_vault(&self.settings, &vault.root());
         vault.restore_windows();
+        vault.start_watching();
         if let Some(n) = super::probe::requested() {
             super::probe::run(&vault, n);
         }
```

Run: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

Expect: `cargo test -p burrow vault` passes (13 new tests, `Vault` records the messages `send` is asked to deliver under `cfg(test)`: additions, `mkdir -p`, removals, renames incl. Burrow's own, swap, overwrite, missing target, hash-based own writes, rename onto an open note, delete and change messages, no rescan without renames); `cargo test -p burrow window` has the simultaneous-swap history test. `switch_vault` calls `start_watching` after `restore_windows`.

- [x] **Step 7: Spec §20**

`docs/superpowers/specs/2026-11-08-burrow-v1-design.md`:

```diff
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index e0881b9..4236dd6 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -1354,6 +1354,43 @@ with rabbit ears, in `design/icon/`).
     can't be read refuses the rename. Surrounding whitespace is trimmed from
     a committed title. Auto-titling follows the text last written to disk.
 
+- **Outside changes (Task 11, milestone 3).** Choices where VLT-08 and FILE-04
+  are silent:
+  - **Leaving with an unresolved conflict asks.** A note with unsaved edits
+    behind the changed-on-disk or deleted banner counts as unsaved: closing,
+    switching note or vault, and quitting show Unsaved Changes ("“Name”
+    couldn't be saved."), because the user's text isn't on disk. Try Again
+    can't help there (saving again hits the same banner), so it keeps the
+    window open with the banner showing, as Cancel does. A deleted note
+    nobody edited leaves silently.
+  - **Own writes are recognised by hash alone.** The record of what Burrow
+    last wrote is dropped once an outside change is passed on, so a later
+    outside change back to that text is still noticed.
+  - **A note deleted outside Burrow keeps its window's claim** until that
+    window closes it (Close Note, or opening another note), so no second
+    window can open the missing path. It leaves the tree, the recent list
+    and every window's history at once. Keep Mine re-creates it, and the
+    watcher puts it back in the tree.
+  - **Keep Mine on the deleted banner writes even a note nobody edited,**
+    since the user asked for the file back. It is not offered for a note
+    Burrow can't write (not UTF-8, or too large).
+  - **Close Note** shows the most recent note that exists and isn't open in
+    another window, or the empty state.
+  - **A rename over another note** (`mv a b`, b exists) isn't followed: the
+    window on `a` gets the deleted banner and the window on `b` the changed
+    one. Several renames in one batch move through temporary names, so a swap
+    works. Nested renames in one batch (a folder and a note inside it) have
+    no single answer; if that leaves an open note missing, the vault is
+    rescanned, and the note then shows the deleted banner.
+  - **Reload (E1) is one undo step,** so Ctrl+Z brings the replaced text
+    back; the note is clean against the disk after Reload, and dirty again
+    after the undo. A silent reload drops the undo history instead.
+    Known limit: if the disk version's line ending differs from the
+    buffer's, Ctrl+Z restores the text converted to the disk's ending.
+  - **The banner is its own widget** (an `AdwBanner` holds one button): the
+    same error tint as the welcome window's, 60 px high, Reload in solid
+    destructive red.
+
 ## 21. Revision history
 
 - **Rev 1** (2026-11-08): first complete draft.
```

Run: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

Expect: Decision log entry for Task 11.

- [x] **Step 8: Container runs**

```sh
export BURROW_XVFB_CONTAINER=burrow-m3-draft
mkdir -p target/t11vault/Homelab
printf '# Home server setup\n\nRunning on the old ThinkPad in the hall cupboard.\n\nSecond paragraph here with some text.\n' > "target/t11vault/Homelab/Home server setup.md"
printf '# NAS\n\nbody\n' > target/t11vault/Homelab/NAS.md
printf '# Shopping list\n\n- eggs\n' > "target/t11vault/Shopping list.md"
```

`app.sh` copies the vault into the container and its `sh` action writes into the copy while the app runs (coordinates are for the 1000x760 window; the note text's last line is at y 267).

| Check | Command | Expect |
|---|---|---|
| silent reload, cursor stays | `tools/xvfb/app.sh t11b "click 560,267; key End; wshot t11b-before; sh printf '# Home server setup\n\nRunning on the NEW outside-edited ThinkPad.\n\nSecond paragraph here with some text.\n' > 'Homelab/Home server setup.md'; wait 1; wshot t11b-after; key x; wait 2; wshot t11b-typed" target/t11vault` | `t11b-after`: line 2 is the new text, cursor still at the end of the last line, no banner; typing continues, autosave raises no banner |
| E1 | `tools/xvfb/app.sh t11c "click 560,267; key End; key x; sh printf '# Home server setup\n\nOUTSIDE version.\n\nSecond paragraph here with some text.\n' > 'Homelab/Home server setup.md'; wait 1.5; wshot t11c-e1" target/t11vault` | `t11c-e1.png`: pale red bar, one line "This note was changed by another app while you were editing it.", bold red Keep Mine, solid red Reload, as `design/mockups/E1-Changed-on-disk.png`; the buffer still shows the user's text |
| Keep Mine | the E1 run, then `click 796,81; wait 0.5; sh cat 'Homelab/Home server setup.md'` | the file holds the buffer ("…text.x"); banner gone; later typing saves |
| Reload, Ctrl+Z | the E1 run, then `click 898,81; wait 0.5; sh cat ...; key ctrl+z; wait 2.5; sh cat ...` | after Reload the buffer and the file show OUTSIDE; after Ctrl+Z the buffer shows the user's text and, once autosaved, so does the file |
| outside rename | `sh mv 'Homelab/Home server setup.md' 'Homelab/Renamed note.md'; wait 1` | title, breadcrumb and tree row follow, no banner; typing then saves to the new name |
| new file, `mkdir -p` | `sh echo hello > 'Brand new.md'` and `sh mkdir -p a/b/c && echo x > a/b/c/d.md`, `wait 1` | both are in the tree within 1 s (`a` expands to `d`) |
| folder rename | `sh mv Homelab Lab; wait 1` | the folder and the open note follow; expanded state kept; breadcrumb "Lab" |
| outside delete | `sh rm 'Homelab/Home server setup.md'; wait 1` | the row leaves the tree; banner "This note was deleted by another app." [Keep Mine] [Close Note] |
| Keep Mine (deleted) | then `click 615,81; wait 1; sh ls Homelab` | the file is back, the row is back, no banner |
| Close Note | then `click 731,81` | "No Note Open" (the note was the only one viewed) |
| own writes | `key ctrl+n` then 22 times `type LineN words; key Return; wait 1.4` (about 70 s) | no banner at any point; `grep -ci "changed on disk" shots/t11j.log` prints 0; the new note auto-titled itself on the way |
| scroll kept | open a 120-paragraph note, `key Page_Down Page_Down Page_Down`, `sh sed -i 's/number 40$/number 40 EDITED OUTSIDE/' Long.md; wait 1.5` | same top line, edited line visible |
| rename onto open note | open `Shopping list` (y 227), `sh mv Other.md 'Shopping list.md'; wait 1.5` | the window silently shows Other's text (t11m-moved.png) |
| banner after undo | E1 run, then `key BackSpace; wait 2.5` | banner gone, buffer shows OUTSIDE (t11n-undone.png) |
| Show Markdown Syntax | `key ctrl+m`, silent reload (t11o-silent), E1 Reload (t11o-reload), Ctrl+Z (t11o-undo) | markers stay visible after each; undo restores the user's text |
| leaving | E1 run, then `key ctrl+w; wait 1; shot t11l-dialog` | Unsaved Changes dialog over the window with the banner |

Finish with `tools/xvfb/down.sh`.

- [x] **Step 9: Commit**

```sh
git add -A crates docs
git commit -m "feat(app): outside changes, banners and reload (VLT-08, FILE-04)"
```

---

### Task 12: History and per-window syntax (NAV-07, ED-06, WIN-03)

**Files:**
- Create `crates/burrow-core/src/history.rs` (with tests); add `pub mod history;` to `crates/burrow-core/src/lib.rs`.
- Modify `crates/burrow/src/app/window/mod.rs`, `crates/burrow/src/app/vault.rs` (`open_elsewhere`), `crates/burrow/src/app/app.rs` (drop the Alt+Left/Right accelerators), the spec's §20.

**Interfaces (produces):**
```rust
// burrow_core::history
pub enum Step { Shown, Gone, Skip }
pub struct History { /* back, forward: Vec<PathBuf> */ }   // Default, Clone
impl History {
    pub fn visit(&mut self, from: Option<&Path>);
    pub fn back(&mut self, current: Option<&Path>, try_show: impl FnMut(&Path) -> Step) -> bool;
    pub fn forward(&mut self, current: Option<&Path>, try_show: impl FnMut(&Path) -> Step) -> bool;
    pub fn rename(&mut self, renames: &[(PathBuf, PathBuf)]);   // simultaneous, watch::remap
    pub fn remove(&mut self, gone: &Path);
    pub fn target(&self, back: bool, is_candidate: impl Fn(&Path) -> bool) -> bool;  // any entry that would show
}
// app::vault::Vault
pub fn open_elsewhere(&self, win: WinId, note: &Path) -> bool;  // claims nothing
pub fn is_confirming(&self) -> bool;                              // a leave confirmation is open
```
(The brief's `back(current) -> Option<PathBuf>` became a callback form so an entry is popped only after the window's `show()` succeeded, and `rename` takes a batch.)

**Verification:** container-verified (shots t12b-back1, t12d-busy, t12f-start/raw/menu/beta/win2/off/menu-off; runs t12b to t12f below), `--fidelity r1.md` all PASS.

- [x] **Step 1: Core history, test first.** Create `crates/burrow-core/src/history.rs` with the tests below failing (no impl), then the code; add `pub mod history;` after `pub mod fs;` in `lib.rs`. Run `cargo test -p burrow-core --lib history`: 10 pass.

```rust
//! A window's Back and Forward stacks (NAV-07): pure, so the rules are tested
//! without a window.

use std::path::{Path, PathBuf};

use crate::vault::watch::remap;

/// What showing a history entry came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The note is on screen now.
    Shown,
    /// The note no longer exists: the entry is dropped and the next is tried.
    Gone,
    /// The note can't show here now (another window has it): the entry is
    /// kept, in place, and the next is tried.
    Skip,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct History {
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
}

impl History {
    /// The window moved on from `from` to a note of its own choosing: `from`
    /// becomes the Back entry, and Forward is forgotten.
    pub fn visit(&mut self, from: Option<&Path>) {
        self.back.extend(from.map(Path::to_path_buf));
        self.forward.clear();
    }

    /// Back to the newest entry `try_show` says is `Shown`; `current` (if the
    /// window has a note) joins Forward. False if nothing showed, and then
    /// nothing changed except that `Gone` entries are dropped.
    pub fn back(&mut self, current: Option<&Path>, try_show: impl FnMut(&Path) -> Step) -> bool {
        go(&mut self.back, &mut self.forward, current, try_show)
    }

    /// As `back`, the other way.
    pub fn forward(&mut self, current: Option<&Path>, try_show: impl FnMut(&Path) -> Step) -> bool {
        go(&mut self.forward, &mut self.back, current, try_show)
    }

    /// Whether `back` (or `forward`) would show anything: some entry in that
    /// direction, is a candidate. Lets the caller
    /// decide before it saves the note or asks anything.
    pub fn target(&self, back: bool, is_candidate: impl Fn(&Path) -> bool) -> bool {
        let stack = if back { &self.back } else { &self.forward };
        stack.iter().any(|p| is_candidate(p))
    }

    /// Notes and folders were renamed, all at once (`watch::remap`).
    pub fn rename(&mut self, renames: &[(PathBuf, PathBuf)]) {
        for p in self.back.iter_mut().chain(self.forward.iter_mut()) {
            *p = remap(p, renames);
        }
    }

    /// The note was deleted: it leaves both stacks.
    pub fn remove(&mut self, gone: &Path) {
        self.back.retain(|p| p != gone);
        self.forward.retain(|p| p != gone);
    }
}

/// Walk `from` newest first. The entry that shows is popped, `current` goes
/// onto `to`, and so do the entries skipped on the way (after `current`, in
/// the order met), so the stacks still read in the order the notes were
/// visited.
fn go(
    from: &mut Vec<PathBuf>,
    to: &mut Vec<PathBuf>,
    current: Option<&Path>,
    mut try_show: impl FnMut(&Path) -> Step,
) -> bool {
    let mut skipped = Vec::new();
    let mut shown = false;
    while let Some(entry) = from.pop() {
        if Some(entry.as_path()) == current {
            continue; // a rename or a duplicate: already here
        }
        match try_show(&entry) {
            Step::Shown => {
                shown = true;
                break;
            }
            Step::Gone => {}
            Step::Skip => skipped.push(entry),
        }
    }
    if shown {
        to.extend(current.map(Path::to_path_buf));
        to.extend(skipped);
    } else {
        // Nothing moved: the skipped entries go back as they were.
        from.extend(skipped.into_iter().rev());
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    /// A history of `back` and `forward` (oldest first).
    fn hist(back: &[&str], forward: &[&str]) -> History {
        History {
            back: back.iter().map(|s| p(s)).collect(),
            forward: forward.iter().map(|s| p(s)).collect(),
        }
    }

    fn names(v: &[PathBuf]) -> Vec<&str> {
        v.iter().map(|p| p.to_str().unwrap()).collect()
    }

    #[test]
    fn visit_pushes_and_clears_forward() {
        let mut h = hist(&["a"], &["z"]);
        h.visit(Some(Path::new("b")));
        assert_eq!(names(&h.back), ["a", "b"]);
        assert!(h.forward.is_empty());
        h.visit(None);
        assert_eq!(names(&h.back), ["a", "b"]);
    }

    #[test]
    fn back_and_forward_walk_the_stacks() {
        let mut h = hist(&["a", "b"], &[]);
        assert!(h.back(Some(Path::new("c")), |_| Step::Shown));
        assert_eq!((names(&h.back), names(&h.forward)), (vec!["a"], vec!["c"]));
        assert!(h.back(Some(Path::new("b")), |_| Step::Shown));
        assert!(!h.back(Some(Path::new("a")), |_| panic!("empty")));
        assert!(h.forward(Some(Path::new("a")), |e| {
            assert_eq!(e, Path::new("b"));
            Step::Shown
        }));
        assert_eq!((names(&h.back), names(&h.forward)), (vec!["a"], vec!["c"]));
    }

    #[test]
    fn gone_notes_are_dropped_and_passed() {
        let mut h = hist(&["a", "gone", "gone2"], &[]);
        let mut tried = Vec::new();
        assert!(h.back(Some(Path::new("c")), |e| {
            tried.push(e.to_path_buf());
            if e == Path::new("a") {
                Step::Shown
            } else {
                Step::Gone
            }
        }));
        assert_eq!(names(&tried), ["gone2", "gone", "a"]);
        assert!(h.back.is_empty());
        assert_eq!(names(&h.forward), ["c"]);
    }

    #[test]
    fn all_gone_empties_the_stack_and_changes_nothing_else() {
        let mut h = hist(&["x", "y"], &["f"]);
        assert!(!h.back(Some(Path::new("c")), |_| Step::Gone));
        assert!(h.back.is_empty());
        assert_eq!(names(&h.forward), ["f"]);
    }

    #[test]
    fn busy_notes_are_skipped_but_kept_in_order() {
        // visited a, c, b, then d is open.
        let mut h = hist(&["a", "c", "b"], &[]);
        assert!(h.back(Some(Path::new("d")), |e| {
            if e == Path::new("a") {
                Step::Shown
            } else {
                Step::Skip
            }
        }));
        assert!(h.back.is_empty());
        // Forward from a: c, then b, then d.
        assert_eq!(names(&h.forward), ["d", "b", "c"]);
        let mut order = Vec::new();
        let mut here = p("a");
        while h.forward(Some(&here), |e| {
            order.push(e.to_path_buf());
            Step::Shown
        }) {
            here = order.last().unwrap().clone();
        }
        assert_eq!(names(&order), ["c", "b", "d"]);
    }

    #[test]
    fn nothing_shown_restores_skipped_entries() {
        let mut h = hist(&["a", "b"], &["f"]);
        assert!(!h.back(Some(Path::new("c")), |_| Step::Skip));
        assert_eq!(names(&h.back), ["a", "b"]);
        assert_eq!(names(&h.forward), ["f"]);
    }

    #[test]
    fn the_current_note_is_not_a_destination() {
        let mut h = hist(&["a", "c"], &[]);
        assert!(h.back(Some(Path::new("c")), |e| {
            assert_eq!(e, Path::new("a"));
            Step::Shown
        }));
        assert_eq!(names(&h.forward), ["c"]);
    }

    #[test]
    fn rename_follows_notes_and_folders() {
        let mut h = hist(&["A/x.md", "AB/y.md"], &["A"]);
        h.rename(&[(p("A"), p("Z/Q"))]);
        assert_eq!(names(&h.back), ["Z/Q/x.md", "AB/y.md"]);
        assert_eq!(names(&h.forward), ["Z/Q"]);
    }

    #[test]
    fn rename_batch_is_simultaneous() {
        let mut h = hist(&["a.md", "b.md", "c.md"], &[]);
        h.rename(&[(p("a.md"), p("b.md")), (p("b.md"), p("a.md"))]);
        assert_eq!(names(&h.back), ["b.md", "a.md", "c.md"]);
    }

    #[test]
    fn remove_leaves_both_stacks() {
        let mut h = hist(&["a", "b", "a"], &["a", "c"]);
        h.remove(Path::new("a"));
        assert_eq!((names(&h.back), names(&h.forward)), (vec!["b"], vec!["c"]));
    }

    #[test]
    fn target_is_false_for_an_empty_stack() {
        let h = hist(&[], &[]);
        assert!(!h.target(true, |_| true));
        assert!(!h.target(false, |_| true));
    }

    #[test]
    fn target_is_false_when_all_are_gone_or_busy() {
        let h = hist(&["a", "b"], &["c"]);
        assert!(!h.target(true, |_| false));
        assert!(!h.target(false, |_| false));
        assert!(!h.target(true, |e| e == Path::new("c")), "wrong stack");
    }

    #[test]
    fn target_is_true_for_a_mix_and_skips_the_current_note() {
        let h = hist(&["a", "gone", "busy"], &["a"]);
        assert!(h.target(true, |e| e == Path::new("a")));
        assert!(h.target(false, |e| e == Path::new("a")));
        let h = hist(&["a"], &[]);
        assert!(!h.target(true, |_| false));
    }

    #[test]
    fn forward_skips_busy_and_keeps_them_in_order() {
        // visited a (now here), then b, c, d; Forward from a with b busy.
        let mut h = hist(&[], &["d", "c", "b"]);
        assert!(h.forward(Some(Path::new("a")), |e| {
            if e == Path::new("b") {
                Step::Skip
            } else {
                Step::Shown
            }
        }));
        // c is here now: back reads a, b (in visit order), forward d.
        assert_eq!(names(&h.back), ["a", "b"]);
        assert_eq!(names(&h.forward), ["d"]);
    }
}
```

- [x] **Step 2: Window, vault and app changes.** Apply the diff below (it is the complete change to the three files; `use burrow_core::history::{History, Step};` is added to the window's imports, `remap_history` and its two tests are deleted, `back`/`forward` fields become `history: History`).

```diff
diff --git a/crates/burrow/src/app/app.rs b/crates/burrow/src/app/app.rs
index aa0d3b2..d61fd71 100644
--- a/crates/burrow/src/app/app.rs
+++ b/crates/burrow/src/app/app.rs
@@ -245,8 +245,6 @@ pub fn run() -> gtk::glib::ExitCode {
             ("win.new-note", &["<Control>n"]),
             ("win.show-syntax", &["<Control>m"]),
             ("win.toggle-sidebar", &["F9"]),
-            ("win.back", &["<Alt>Left"]),
-            ("win.forward", &["<Alt>Right"]),
             ("window.close", &["<Control>w"]),
         ] {
             app.set_accels_for_action(action, accels);
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index 60d3b04..f1c3a95 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -365,6 +365,16 @@ impl Vault {
         self.0.borrow_mut().claims.claim(win, note)
     }
 
+    /// Whether a window other than `win` has `note` (WIN-01). Unlike `claim`,
+    /// it takes nothing.
+    pub fn open_elsewhere(&self, win: WinId, note: &Path) -> bool {
+        self.0
+            .borrow()
+            .claims
+            .owner(note)
+            .is_some_and(|owner| owner != win)
+    }
+
     /// The window's note is no longer open there.
     pub fn release(&self, win: WinId) {
         self.0.borrow_mut().claims.release(win);
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index c9a0be2..718c60e 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -13,6 +13,7 @@ use super::switcher::switcher_button;
 use super::vault::{RenameFailure, Vault, WinId, restored_size};
 use crate::i18n::{gettext, gettext_f};
 use crate::note_header::TitleEvent;
+use burrow_core::history::{History, Step};
 use burrow_core::title;
 use burrow_core::vault::state::{NewNotesIn, WindowState};
 use burrow_core::vault::watch::remap;
@@ -115,8 +116,7 @@ pub struct NoteWindow {
     sidebar_button: gtk::Button,
     sidebar_shown: bool,
     raw: gio::SimpleAction,
-    back: Vec<PathBuf>,
-    forward: Vec<PathBuf>,
+    history: History,
     closed: bool,
     /// Counts the panes this window has made, to tell their messages apart.
     serial: u32,
@@ -127,13 +127,6 @@ pub struct NoteWindow {
     char_toast: Option<adw::Toast>,
 }
 
-/// `list` with every path at or under `from` moved under `to`.
-fn remap_history(list: &mut [PathBuf], renames: &[(PathBuf, PathBuf)]) {
-    for p in list.iter_mut() {
-        *p = remap(p, renames);
-    }
-}
-
 /// The note's name: its file name without `.md`.
 fn stem(rel: &Path) -> String {
     rel.file_stem()
@@ -377,6 +370,23 @@ impl Component for NoteWindow {
             Some(gtk::NamedAction::new("win.rename-note")),
         ));
         root.add_controller(f2);
+        // Alt+Left and Alt+Right (NAV-07) are also GtkSourceView's
+        // `move-words`: the focused view would take them. A capture-phase
+        // window shortcut sees them first (not an app accelerator, which
+        // §6.1 G16 keeps for keys the widgets don't want) and the editor
+        // never moves the cursor (docs/editor-notes.md, binding audit).
+        let nav = gtk::ShortcutController::new();
+        nav.set_propagation_phase(gtk::PropagationPhase::Capture);
+        for (keys, action) in [
+            ("<Alt>Left|<Alt>KP_Left", "win.back"),
+            ("<Alt>Right|<Alt>KP_Right", "win.forward"),
+        ] {
+            nav.add_shortcut(gtk::Shortcut::new(
+                gtk::ShortcutTrigger::parse_string(keys),
+                Some(gtk::NamedAction::new(action)),
+            ));
+        }
+        root.add_controller(nav);
         let new_window = gio::SimpleAction::new("new-window", None);
         let v = init.vault.clone();
         new_window.connect_activate(move |_, _| {
@@ -433,8 +443,7 @@ impl Component for NoteWindow {
             sidebar_button,
             sidebar_shown: true,
             raw,
-            back: Vec::new(),
-            forward: Vec::new(),
+            history: History::default(),
             closed: false,
             serial: 0,
             siblings: None,
@@ -488,36 +497,13 @@ impl Component for NoteWindow {
             WinMsg::PathRenamed { from, to } => self.apply_renamed(&[(from, to)]),
             WinMsg::PathsRenamed(pairs) => self.apply_renamed(&pairs),
             WinMsg::PathRemoved(gone) => {
-                self.back.retain(|p| *p != gone);
-                self.forward.retain(|p| *p != gone);
+                self.history.remove(&gone);
             }
             WinMsg::NewNote => self.new_note(&sender),
             WinMsg::Title(serial, ev) if serial == self.serial => self.title_event(ev),
             WinMsg::Title(..) => {}
-            WinMsg::Back => {
-                // Pop only once the note shows: if another window has it,
-                // the entry stays.
-                if let Some(prev) = self.back.last().cloned()
-                    && self.leave_ok(&sender, || WinMsg::Back)
-                {
-                    let cur = self.shown_rel();
-                    if self.show(prev, &sender) {
-                        self.back.pop();
-                        self.forward.extend(cur);
-                    }
-                }
-            }
-            WinMsg::Forward => {
-                if let Some(next) = self.forward.last().cloned()
-                    && self.leave_ok(&sender, || WinMsg::Forward)
-                {
-                    let cur = self.shown_rel();
-                    if self.show(next, &sender) {
-                        self.forward.pop();
-                        self.back.extend(cur);
-                    }
-                }
-            }
+            WinMsg::Back => self.step_history(true, &sender),
+            WinMsg::Forward => self.step_history(false, &sender),
             WinMsg::ToggleSidebar => self.set_sidebar_shown(!self.sidebar_shown),
             WinMsg::Edited => self.restart_autosave(&sender),
             WinMsg::Autosave => self.save_current(),
@@ -601,13 +587,42 @@ impl NoteWindow {
             return false;
         }
         if self.show(rel, sender) {
-            self.back.extend(cur);
-            self.forward.clear();
+            self.history.visit(cur.as_deref());
             return true;
         }
         false
     }
 
+    /// NAV-07: Back (`back`) or Forward to the nearest note that can show.
+    /// Notes that are gone are dropped from the history; notes another
+    /// window has are skipped and stay in it, without bringing that window
+    /// forward (§20). The note that shows is popped only once it does.
+    fn step_history(&mut self, back: bool, sender: &ComponentSender<Self>) {
+        let redo = if back { WinMsg::Back } else { WinMsg::Forward };
+        if !self.leave_ok(sender, || redo) {
+            return;
+        }
+        let cur = self.shown_rel();
+        let mut history = std::mem::take(&mut self.history);
+        let try_show = |rel: &Path| {
+            if !self.vault.root().join(rel).exists() {
+                Step::Gone
+            } else if self.vault.open_elsewhere(self.id, rel)
+                || !self.show(rel.to_path_buf(), sender)
+            {
+                Step::Skip
+            } else {
+                Step::Shown
+            }
+        };
+        if back {
+            history.back(cur.as_deref(), try_show);
+        } else {
+            history.forward(cur.as_deref(), try_show);
+        }
+        self.history = history;
+    }
+
     /// FILE-02: opening another note saves this one first. True when the
     /// pane can be replaced: it's saved, clean, or absent. False when it has
     /// changes that couldn't be written (a failed save, FILE-04): the
@@ -792,8 +807,7 @@ impl NoteWindow {
     /// `from` is now `to` (the vault has moved everything else): this
     /// window's note and history follow. Safe to run twice.
     fn apply_renamed(&mut self, renames: &[(PathBuf, PathBuf)]) {
-        remap_history(&mut self.back, renames);
-        remap_history(&mut self.forward, renames);
+        self.history.rename(renames);
         self.siblings = None;
         if let Some(cur) = self.shown_rel()
             && let new = remap(&cur, renames)
@@ -819,8 +833,7 @@ impl NoteWindow {
         match self.vault.new_note(&folder) {
             Ok(rel) => {
                 if self.show(rel.clone(), sender) {
-                    self.back.extend(cur);
-                    self.forward.clear();
+                    self.history.visit(cur.as_deref());
                 } else {
                     self.vault.delete_empty_note(&rel);
                 }
@@ -1132,21 +1145,4 @@ mod tests {
         assert_eq!(tilde(Path::new("/home/bennett/x"), home), "/home/bennett/x");
         assert_eq!(tilde(Path::new("/srv/notes"), home), "/srv/notes");
     }
-
-    #[test]
-    fn history_follows_a_rename() {
-        let mut h: Vec<PathBuf> = ["A/x.md", "AB/y.md", "A"].map(PathBuf::from).into();
-        remap_history(&mut h, &[("A".into(), "Z/Q".into())]);
-        assert_eq!(h, ["Z/Q/x.md", "AB/y.md", "Z/Q"].map(PathBuf::from));
-    }
-    #[test]
-    fn history_follows_a_swap_simultaneously() {
-        let mut h: Vec<PathBuf> = ["a.md", "b.md", "c.md"].map(PathBuf::from).into();
-        let swap = [
-            ("a.md".into(), "b.md".into()),
-            ("b.md".into(), "a.md".into()),
-        ];
-        remap_history(&mut h, &swap);
-        assert_eq!(h, ["b.md", "a.md", "c.md"].map(PathBuf::from));
-    }
 }
```

- [x] **Step 3: Spec §20.** Add the "History and syntax (Task 12, milestone 3)" entry before "## 21. Revision history" (see commit): gone notes drop from history; notes open in another window are skipped without presenting it and stay in order; Show Markdown Syntax is per window and only seeded by the setting.

- [x] **Step 4: Gates.** `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` all pass. `cargo run -q -p burrow-core --example fixtures -- target/fixtures; tools/xvfb/run.sh --fidelity target/fixtures/r1.md` prints only PASS.

- [x] **Step 5: Container checks.** `export BURROW_XVFB_CONTAINER=...`; make `target/t12vault` with Alpha.md `# Alpha\n\nalpha **one** two\n`, Beta.md `# Beta\n\nbeta **bold** one\n`, Gamma.md `# Gamma\n\ngamma one two three\n` (coordinates for the 1000x760 window; sidebar rows Alpha 75, Beta 113, Gamma 151).

| Check | Command | Expect |
|---|---|---|
| move-words doesn't run | `tools/xvfb/app.sh t12b "click 480,228; key End; key alt+Left; key alt+Left; type X; wait 2; sh cat Alpha.md; ..." target/t12vault` (Alpha body `alpha one two three`) | file ends `alpha one two threeX`: cursor never moved |
| Back/Forward from the editor | same run, then `click 78,113; click 90,151; click 600,228; key End; key alt+Left; list; key alt+Left; list; key alt+Right; key alt+Right; list; key alt+Right; list` | titles Beta, Alpha, Gamma, Gamma |
| gone note | `tools/xvfb/app.sh t12c "click 78,113; click 90,151; sh rm Beta.md; wait 1.5; key alt+Left; list; key alt+Right; list" target/t12vault` | Alpha, then Gamma |
| busy note | `tools/xvfb/app.sh t12d "click 78,113; click 90,151; ctrlclick 70,75; wait 1; win 1; key alt+Left; list; key alt+Left; list; win 2; key ctrl+w; wait 1; win 1; key alt+Left; list; key alt+Right; list" target/t12vault` | window 1: Beta, Beta (Alpha skipped, window 2 not raised), then after window 2 closes Alpha, Beta |
| Ctrl+M, menu, per window | `tools/xvfb/app.sh t12f "click 480,228; key ctrl+m; wshot t12f-raw; click 932,28; wait 1; shot t12f-menu; key Escape; click 78,113; click 600,300; wshot t12f-beta; key ctrl+shift+n; wait 1.5; win 2; wshot t12f-win2; win 1; key ctrl+m; click 78,151; click 600,300; wshot t12f-off; click 932,28; wait 1; shot t12f-menu-off" target/t12vault` | t12f-raw: `alpha **one** two` with markers; t12f-menu: check mark by Show Markdown Syntax, Ctrl+M; t12f-beta: markers still shown after the note switch; t12f-win2 (new window): `alpha one two`, no markers; t12f-menu-off: no check mark, Gamma plain |

- [x] **Step 6 (fix round 1): no candidate, no dialog.** `History::target` (code and its 4 new tests are in Step 1's file above; the tests were seen failing to compile first). In `Vault` add `is_confirming` (returns `self.0.borrow().confirming`). At the top of `NoteWindow::step_history`, before `leave_ok`:

```rust
        // Not behind an open Unsaved Changes dialog, and not for nothing:
        // with no note to go to, the note isn't saved or asked about.
        let reachable = |rel: &Path| {
            self.vault.root().join(rel).exists() && !self.vault.open_elsewhere(self.id, rel)
        };
        if self.vault.is_confirming() || !self.history.target(back, reachable) {
            return;
        }
```
§20 gains two bullets (unreadable note stays as Skip and its toast repeats; nothing to go to means nothing happens). Check: `BURROW_APP_UID=65534 tools/xvfb/app.sh t12g "click 480,228; sh chmod 555 .; type X; wait 2; key alt+Left; wait 1; shot t12g-altleft; click 78,113; wait 1; shot t12g-click" target/t12vault`: t12g-altleft shows only the "Couldn't save" toast, no dialog; t12g-click shows the Unsaved Changes dialog.

---

### Task 13: Milestone 2's carried items (ED-04, ED-08, ED-09, TEST-02, PERF-01)

**Files:** `crates/burrow/src/editor/{mod,restyle,view,overlays}.rs`, `crates/burrow/src/dev/{fidelity,nav,window}.rs`, `crates/burrow/src/note_header.rs`.

**Interfaces:**
- Produces: `LiveEditor::style_mismatches_all()`, `LiveEditor::strip_pill_tags()`, `LiveEditorView::callout_icon_sizes(a, b)` (checks only); `Report::skip(name, why)` (fails on `r1.md`); `fidelity::run(ed, text, strict)`; `nav::run(ed) -> bool`.

Container-verified (`tools/xvfb/run.sh --fidelity` on r1, spacing, home-server, long-5000: 0 FAIL; `--nav` r1; `--release --bench` long-5000; `app.sh` smoke).

- [x] **Step 1: Add the failing checks** (RED: pill mismatches, icon sizes, re-parse with the button down). Apply the diff below to `dev/fidelity.rs` first.
- [x] **Step 2: Make them pass.** Apply the rest of the diff.
- [x] **Step 3: Verify.** `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo run -q -p burrow-core --example fixtures -- target/fixtures`, `cp docs/spike/home-server.md target/fixtures/`, then `tools/xvfb/run.sh --fidelity target/fixtures/{r1,spacing,home-server,long-5000}.md` (expect no FAIL) and `--nav target/fixtures/r1.md` (six PASS lines).
- [x] **Step 4: Commit** `fix(editor): milestone 2's carried editor items`.

The complete code is the diff of this task's two commits (7e4a5fe, then 712377e with the review fixes):

```diff
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index c8b9ba1..a674046 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -8,11 +8,26 @@ use relm4::gtk::{self, prelude::*};
 
 pub struct Report {
     failed: usize,
+    /// The note is the full element reference (`r1.md`): it holds every
+    /// element a check looks for, so a check that finds none has failed
+    /// to run, not been skipped.
+    strict: bool,
 }
 
 impl Report {
-    pub fn new() -> Self {
-        Self { failed: 0 }
+    pub fn new(strict: bool) -> Self {
+        Self { failed: 0, strict }
+    }
+
+    /// A check that has nothing to look at in this note. Fails on the
+    /// reference note, which has everything (TEST-02).
+    pub fn skip(&mut self, name: &str, why: &str) {
+        if self.strict {
+            self.failed += 1;
+            println!("FAIL {name}: nothing to check ({why}), but this note has every element");
+        } else {
+            println!("SKIP {name}: {why}");
+        }
     }
 
     pub fn check(&mut self, name: &str, ok: bool, why: impl FnOnce() -> String) {
@@ -31,8 +46,8 @@ impl Report {
 
 /// Run every check against a freshly loaded `original`. Leaves the editor
 /// holding `original` again.
-pub fn run(ed: &LiveEditor, original: &str) -> Report {
-    let mut r = Report::new();
+pub fn run(ed: &LiveEditor, original: &str, strict: bool) -> Report {
+    let mut r = Report::new(strict);
     ed.load(original);
     r.check(
         "open keeps the text byte-identical",
@@ -46,6 +61,9 @@ pub fn run(ed: &LiveEditor, original: &str) -> Report {
     g11_guard(ed, "after the reveal sweep", &mut r);
     reveal_pills_match_full(ed, &mut r);
     type_then_undo(ed, original, &mut r);
+    save_round_trip(ed, original, &mut r);
+    pill_mismatches(ed, original, &mut r);
+    icon_cache(ed, &mut r);
     copy_rendered_line(ed, original, &mut r);
     ed.load(original);
     copy_hidden_markers(ed, original, &mut r);
@@ -633,7 +651,7 @@ fn tables(ed: &LiveEditor, original: &str, r: &mut Report) {
         })
     });
     let Some((first, last)) = table else {
-        println!("SKIP tables: no table in this note");
+        r.skip("tables", "no table in this note");
         return;
     };
     let start = Pos::new((first - 2).max(0), 0);
@@ -671,7 +689,7 @@ fn images(ed: &LiveEditor, r: &mut Report) {
     pump(1000);
     let states = ed.image_states();
     if states.is_empty() {
-        println!("SKIP images: no images in this note");
+        r.skip("images", "no images in this note");
         return;
     }
     for (i, (size, picture)) in states.iter().enumerate() {
@@ -715,7 +733,7 @@ fn images(ed: &LiveEditor, r: &mut Report) {
 /// restores it.
 fn checkbox_toggle(ed: &LiveEditor, r: &mut Report) {
     if ed.task_count() == 0 {
-        println!("SKIP checkbox: no tasks in this note");
+        r.skip("checkbox", "no tasks in this note");
         return;
     }
     // A pointer can only click what's on screen.
@@ -888,14 +906,27 @@ fn far_task_overlays(ed: &LiveEditor, r: &mut Report) {
 /// the first body character can't delete into it.
 fn front_matter_guard(ed: &LiveEditor, original: &str, r: &mut Report) {
     let Some(fm) = ed.with_model(|m| m.front_matter) else {
-        println!("SKIP front matter: this note has none");
+        r.skip("front matter", "this note has none");
         return;
     };
     let body = ed.first_body_pos();
+    // Worked out from the text, not the model the editor placed it from:
+    // the line after the closing `---`.
+    let after_fence = original
+        .split_inclusive('\n')
+        .enumerate()
+        .skip(1)
+        .find(|(_, l)| l.trim_end() == "---")
+        .map(|(i, _)| Pos::new(i as i32 + 1, 0));
     r.check(
         "opening puts the cursor at the first body position",
-        ed.cursor_pos() == body,
-        || format!("cursor at {:?}, body starts at {body:?}", ed.cursor_pos()),
+        ed.cursor_pos() == body && after_fence == Some(body),
+        || {
+            format!(
+                "cursor at {:?}, model says the body starts at {body:?}, the text says {after_fence:?}",
+                ed.cursor_pos()
+            )
+        },
     );
     let inside = (fm.start.line..fm.end.line).all(|l| {
         ed.place_cursor(Pos::new(l, 1));
@@ -930,7 +961,7 @@ fn front_matter_guard(ed: &LiveEditor, original: &str, r: &mut Report) {
 /// second must not join the body to the closing fence.
 fn front_matter_guard_pending(ed: &LiveEditor, original: &str, r: &mut Report) {
     if ed.with_model(|m| m.front_matter).is_none() {
-        println!("SKIP front matter while pending: this note has none");
+        r.skip("front matter while pending", "this note has none");
         return;
     }
     let b = ed.buffer().clone();
@@ -957,7 +988,7 @@ fn front_matter_guard_pending(ed: &LiveEditor, original: &str, r: &mut Report) {
 /// raw off, then undo: the buffer must return to the original.
 fn undo_front_matter_edit(ed: &LiveEditor, original: &str, r: &mut Report) {
     let Some(fm) = ed.with_model(|m| m.front_matter) else {
-        println!("SKIP undo in front matter: this note has none");
+        r.skip("undo in front matter", "this note has none");
         return;
     };
     let b = ed.buffer().clone();
@@ -1021,13 +1052,17 @@ fn deferred_reveal(ed: &LiveEditor, r: &mut Report) {
             .map(|i| (i, m.elements[i].range))
     });
     let Some((i, range)) = target else {
-        println!("SKIP deferred reveal: no inline style in this note");
+        r.skip("deferred reveal", "no inline style in this note");
         return;
     };
     ed.place_cursor(Pos::new(range.start.line + 1, 0));
     ed.set_pointer_down(true);
     ed.place_cursor(Pos::new(range.start.line, range.start.col + 3));
     let held = ed.active()[i];
+    // A re-parse with the button down (an edit elsewhere) mustn't reveal
+    // what the held-back cursor sits in either.
+    ed.reparse_now();
+    let held_after_parse = ed.active()[i];
     ed.set_pointer_down(false);
     let released = ed.active()[i];
     r.check(
@@ -1035,6 +1070,12 @@ fn deferred_reveal(ed: &LiveEditor, r: &mut Report) {
         !held && released,
         || format!("active while held {held}, after release {released}"),
     );
+    r.check(
+        "a re-parse with the button down reveals nothing either",
+        !held_after_parse,
+        || "the re-parse revealed the element under the held-back cursor".into(),
+    );
+    keep_revealed_through_reparse(ed, r);
 }
 
 /// §6.1 G11: every pixel of every line on screen maps to an iter without
@@ -1149,15 +1190,23 @@ fn reveal_pills_match_full(ed: &LiveEditor, r: &mut Report) {
 /// FILE-03: revealing and hiding never change the text.
 fn reveal_sweep(ed: &LiveEditor, original: &str, r: &mut Report) {
     let b = ed.buffer().clone();
+    let mut ever_active = 0usize;
     for line in 0..b.line_count() {
         for col in [0, 1, 2, 5, 9, 1000] {
             ed.place_cursor(Pos::new(line, col));
+            ever_active += ed.active().iter().filter(|a| **a).count();
         }
         // Select the whole line, as a triple-click does.
         let s = ed.view().iter_at(Pos::new(line, 0));
         let e = ed.view().iter_at(Pos::new(line + 1, 0));
         b.select_range(&s, &e);
     }
+    let elements = ed.with_model(|m| m.elements.len());
+    r.check(
+        "the reveal sweep revealed elements, and hid them again",
+        elements == 0 || (ever_active > 0 && ed.active().iter().filter(|a| **a).count() <= 1),
+        || format!("{ever_active} reveals over {elements} elements"),
+    );
     ed.set_raw(true);
     g11_guard(ed, "in raw mode", r);
     ed.set_raw(false);
@@ -1307,7 +1356,7 @@ fn rendered_line(ed: &LiveEditor, not: i32) -> Option<i32> {
 /// from the file, on the clipboard.
 fn copy_rendered_line(ed: &LiveEditor, original: &str, r: &mut Report) {
     let Some(line) = rendered_line(ed, -1) else {
-        println!("SKIP copy: no wikilink or inline style in this note");
+        r.skip("copy", "no wikilink or inline style in this note");
         return;
     };
     let b = ed.buffer().clone();
@@ -1330,7 +1379,10 @@ fn copy_rendered_line(ed: &LiveEditor, original: &str, r: &mut Report) {
 fn copy_hidden_markers(ed: &LiveEditor, original: &str, r: &mut Report) {
     let last = ed.buffer().line_count() - 1;
     let Some(line) = rendered_line(ed, last) else {
-        println!("SKIP copy with hidden markers: no wikilink or inline style in this note");
+        r.skip(
+            "copy with hidden markers",
+            "no wikilink or inline style in this note",
+        );
         return;
     };
     let b = ed.buffer().clone();
@@ -1423,3 +1475,95 @@ fn placeholders(ed: &LiveEditor, r: &mut Report) {
         || format!("{fits:?}"),
     );
 }
+
+/// FILE-01, VLT-08: what autosave writes is `text()`, hidden syntax and
+/// all, and reading the file back gives the same bytes, after typing too.
+fn save_round_trip(ed: &LiveEditor, original: &str, r: &mut Report) {
+    ed.load(original);
+    let path = std::env::temp_dir().join(format!("burrow-fidelity-{}.md", std::process::id()));
+    let saved = ed.text();
+    let ok = burrow_core::fs::write_note(&path, &saved)
+        .and_then(|_| std::fs::read(&path))
+        .map(|bytes| bytes == original.as_bytes())
+        .unwrap_or(false);
+    r.check(
+        "saving an untouched note writes the file byte for byte",
+        ok,
+        || "the file read back differs from the original".into(),
+    );
+    // An edit at the end, then the same trip: only that edit differs.
+    let b = ed.buffer().clone();
+    b.begin_user_action();
+    b.insert(&mut b.end_iter(), "x");
+    b.end_user_action();
+    ed.reparse_now();
+    let typed = ed.text();
+    let ok = burrow_core::fs::write_note(&path, &typed)
+        .and_then(|_| std::fs::read_to_string(&path))
+        .map(|t| t == format!("{original}x"))
+        .unwrap_or(false);
+    let _ = std::fs::remove_file(&path);
+    r.check(
+        "saving after typing writes the original plus the edit",
+        ok,
+        || "the file read back is not the original plus the typed character".into(),
+    );
+    ed.load(original);
+}
+
+/// PERF-01: the bench's mismatch count sees a missing pill room or indent
+/// tag, not only body, style and hiding tags.
+fn pill_mismatches(ed: &LiveEditor, original: &str, r: &mut Report) {
+    ed.load("a `code` b #tag c\n#tag first, `code` `more`\n");
+    ed.reparse_now();
+    ed.drain_restyle();
+    let before = ed.style_mismatches_all();
+    let broke = ed.strip_pill_tags();
+    let after = ed.style_mismatches_all();
+    r.check(
+        "style mismatches notice missing pill room and indent tags",
+        broke > 0 && before == 0 && after > 0,
+        || format!("{broke} tags stripped, mismatches {before} then {after}"),
+    );
+    ed.load(original);
+}
+
+/// The callout icon cache keys on size as well as scale and kind.
+fn icon_cache(ed: &LiveEditor, r: &mut Report) {
+    let (small, large) = ed.view().callout_icon_sizes(16, 32);
+    r.check(
+        "callout icons are cached per size",
+        small > 0 && large > small,
+        || format!("a 16 px icon measures {small}, a 32 px icon {large}"),
+    );
+}
+
+/// ED-04: what was revealed before the button went down stays revealed
+/// through a re-parse that inserts a line above it (the held ranges move
+/// past the edit).
+fn keep_revealed_through_reparse(ed: &LiveEditor, r: &mut Report) {
+    let Some(range) = ed.with_model(|m| {
+        m.elements
+            .iter()
+            .find(|e| e.kind == ElementKind::Inline)
+            .map(|e| e.range)
+    }) else {
+        return; // the caller already skipped for this note
+    };
+    ed.place_cursor(Pos::new(range.start.line, range.start.col + 3));
+    let before = ed.active().iter().filter(|a| **a).count();
+    ed.set_pointer_down(true);
+    let b = ed.buffer().clone();
+    let at = ed.first_body_pos();
+    b.begin_user_action();
+    b.insert(&mut ed.view().iter_at(Pos::new(at.line, 0)), "\n");
+    b.end_user_action();
+    ed.reparse_now();
+    let kept = ed.active().iter().filter(|a| **a).count();
+    ed.set_pointer_down(false);
+    r.check(
+        "a revealed element stays revealed through a re-parse that adds a line above",
+        before > 0 && kept == before,
+        || format!("{before} revealed before, {kept} after the re-parse"),
+    );
+}
diff --git a/crates/burrow/src/dev/nav.rs b/crates/burrow/src/dev/nav.rs
index 385d0ec..db0d845 100644
--- a/crates/burrow/src/dev/nav.rs
+++ b/crates/burrow/src/dev/nav.rs
@@ -25,7 +25,25 @@ pub fn walk(
         .collect()
 }
 
-fn show(label: &str, start: Pos, path: &[Pos]) {
+/// Print a walk, and say whether `ok` held for it (TEST-02: the walks are
+/// checks, not only a printout).
+fn show(label: &str, start: Pos, path: &[Pos], ok: bool, failed: &mut bool) {
+    println!("{} nav {label}", if ok { "PASS" } else { "FAIL" });
+    *failed |= !ok;
+    show_path(label, start, path);
+}
+
+/// Strictly moving forward (`dir` 1) or back (-1) at every step.
+fn moves(start: Pos, path: &[Pos], dir: i32) -> bool {
+    let mut prev = start;
+    path.iter().all(|&p| {
+        let ok = if dir > 0 { p > prev } else { p < prev };
+        prev = p;
+        ok
+    })
+}
+
+fn show_path(label: &str, start: Pos, path: &[Pos]) {
     let p: Vec<String> = path
         .iter()
         .map(|p| format!("{}:{}", p.line, p.col))
@@ -38,7 +56,9 @@ fn show(label: &str, start: Pos, path: &[Pos]) {
     );
 }
 
-pub fn run(ed: &LiveEditor) {
+/// Returns whether every walk behaved.
+pub fn run(ed: &LiveEditor) -> bool {
+    let mut failed = false;
     let (first_body, inline, wiki, table, code, table_end) = ed.with_model(|m| {
         let find = |k: ElementKind| m.elements.iter().find(|e| e.kind == k).map(|e| e.range);
         let table = m.widgets.iter().find_map(|w| match w {
@@ -65,34 +85,41 @@ pub fn run(ed: &LiveEditor) {
     let chars = gtk::MovementStep::VisualPositions;
     if let Some(p) = first_body {
         let start = Pos::new(p.line, 0);
-        show(
-            "up into front matter",
-            start,
-            &walk(ed, start, lines, -1, 3),
-        );
+        let path = walk(ed, start, lines, -1, 3);
+        // The cursor can't enter the hidden front matter, going up.
+        let ok = path.iter().all(|q| *q >= p);
+        show("up into front matter", start, &path, ok, &mut failed);
     }
     if let Some(r) = inline {
         let start = Pos::new(r.start.line, (r.start.col - 1).max(0));
-        show("right through inline", start, &walk(ed, start, chars, 1, 8));
+        let path = walk(ed, start, chars, 1, 8);
+        let ok = moves(start, &path, 1);
+        show("right through inline", start, &path, ok, &mut failed);
     }
     if let Some(r) = wiki {
         let start = Pos::new(r.end.line, r.end.col + 1);
-        show(
-            "left out of wikilink",
-            start,
-            &walk(ed, start, chars, -1, 10),
-        );
+        let path = walk(ed, start, chars, -1, 10);
+        let ok = moves(start, &path, -1);
+        show("left out of wikilink", start, &path, ok, &mut failed);
     }
     if let Some(l) = table {
         let start = Pos::new((l - 2).max(0), 0);
-        show("down into table", start, &walk(ed, start, lines, 1, 6));
+        let path = walk(ed, start, lines, 1, 6);
+        // Entering a collapsed table lands on its first row (G6).
+        let ok = moves(start, &path, 1) && path.iter().any(|q| q.line == l);
+        show("down into table", start, &path, ok, &mut failed);
     }
     if let Some(l) = table_end {
         let start = Pos::new(l + 2, 0);
-        show("up into table", start, &walk(ed, start, lines, -1, 6));
+        let path = walk(ed, start, lines, -1, 6);
+        let ok = moves(start, &path, -1) && path.iter().any(|q| q.line == l);
+        show("up into table", start, &path, ok, &mut failed);
     }
     if let Some(r) = code {
         let start = Pos::new((r.start.line - 2).max(0), 0);
-        show("down into code block", start, &walk(ed, start, lines, 1, 5));
+        let path = walk(ed, start, lines, 1, 5);
+        let ok = moves(start, &path, 1);
+        show("down into code block", start, &path, ok, &mut failed);
     }
+    !failed
 }
diff --git a/crates/burrow/src/dev/window.rs b/crates/burrow/src/dev/window.rs
index 88e54a9..d33542e 100644
--- a/crates/burrow/src/dev/window.rs
+++ b/crates/burrow/src/dev/window.rs
@@ -97,21 +97,27 @@ impl SimpleComponent for DevWindow {
 /// results, and quit.
 fn run_mode(args: &DevArgs, editor: &LiveEditor, text: &str) {
     let (ed, text, mode) = (editor.clone(), text.to_string(), args.mode);
+    // The reference note has every element: a check with nothing to look
+    // at must fail there, not skip.
+    let strict = args.file.file_name().is_some_and(|n| n == "r1.md");
     if mode == Mode::Open {
         return;
     }
     gtk::glib::timeout_add_local_once(Duration::from_millis(800), move || {
         let code = match mode {
             Mode::Fidelity => {
-                if super::fidelity::run(&ed, &text).ok() {
+                if super::fidelity::run(&ed, &text, strict).ok() {
                     0
                 } else {
                     1
                 }
             }
             Mode::Nav => {
-                super::nav::run(&ed);
-                0
+                if super::nav::run(&ed) {
+                    0
+                } else {
+                    1
+                }
             }
             Mode::Bench => {
                 if super::bench::run(&ed, &text) {
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index bc1ac2f..6375d47 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -93,6 +93,9 @@ struct Inner {
     space_tags: RefCell<std::collections::HashMap<(bool, i32), gtk::TextTag>>,
     /// Measured table grid heights, by (rows hash, column width).
     table_heights: RefCell<std::collections::HashMap<(u64, i32), i32>>,
+    /// Width of a space in the body font, with the font and scale it was
+    /// measured at; remeasured when either changes (or the monospace font does).
+    space_width: RefCell<Option<(String, f32)>>,
     /// An idle overlay-positioning pass is queued.
     position_pending: Cell<bool>,
     /// An idle restyle-chunk handler is queued.
@@ -173,6 +176,7 @@ impl LiveEditor {
             textures: RefCell::default(),
             space_tags: RefCell::default(),
             table_heights: RefCell::default(),
+            space_width: RefCell::new(None),
             position_pending: Cell::new(false),
             chunks_pending: Cell::new(false),
             moved: Cell::new(0),
@@ -430,6 +434,15 @@ impl LiveEditor {
             });
             inner.style_handlers.borrow_mut().push(h);
         }
+        // THEME-03: the system monospace font changed.
+        let w = Rc::downgrade(&inner);
+        let h = sm.connect_notify_local(Some("monospace-font-name"), move |_, _| {
+            if let Some(i) = w.upgrade() {
+                i.tags.set_monospace(&tags::monospace_family());
+                *i.space_width.borrow_mut() = None;
+            }
+        });
+        inner.style_handlers.borrow_mut().push(h);
         Self { inner }
     }
 
@@ -738,6 +751,28 @@ impl LiveEditor {
         self.inner.style_mismatches(first, last)
     }
 
+    /// `visible_style_mismatches` over the whole note (a check, not the bench).
+    pub fn style_mismatches_all(&self) -> usize {
+        self.inner
+            .style_mismatches(0, self.inner.buffer.line_count() - 1)
+    }
+
+    /// Remove every pill room and indent tag, as a check's way of breaking
+    /// the styling. Returns how many characters had one.
+    pub fn strip_pill_tags(&self) -> usize {
+        let b = &self.inner.buffer;
+        let mut n = 0;
+        let mut it = b.start_iter();
+        while !it.is_end() {
+            n += self.inner.tags.pill_tags().any(|t| it.has_tag(t)) as usize;
+            it.forward_char();
+        }
+        for t in self.inner.tags.pill_tags() {
+            b.remove_tag(t, &b.start_iter(), &b.end_iter());
+        }
+        n
+    }
+
     /// Each image widget's displayed size, and whether its picture (rather
     /// than a placeholder) shows, in model order.
     pub fn image_states(&self) -> Vec<((i32, i32), bool)> {
@@ -1336,6 +1371,11 @@ impl Inner {
                 }
             }
         }
+        for (tag, from, _) in self.pill_plan(&st, first, last.min(self.buffer.line_count() - 1)) {
+            if !from.has_tag(&tag) {
+                bad += 1;
+            }
+        }
         bad
     }
 
@@ -1429,6 +1469,21 @@ impl Inner {
         for t in self.tags.pill_tags() {
             self.buffer.remove_tag(t, &s, &e);
         }
+        for (tag, from, to) in self.pill_plan(st, first, last) {
+            self.buffer.apply_tag(&tag, &from, &to);
+        }
+    }
+
+    /// The pill room and indent tags lines `first..=last` should carry, as
+    /// (tag, from, to). `restyle_pills` applies them; the bench's mismatch
+    /// count checks them.
+    fn pill_plan(
+        &self,
+        st: &State,
+        first: i32,
+        last: i32,
+    ) -> Vec<(gtk::TextTag, gtk::TextIter, gtk::TextIter)> {
+        let mut plan = Vec::new();
         let mut pills = Vec::new();
         for si in st.index.styles(&st.model, first, last + 1) {
             let (style, r) = &st.model.styles[si];
@@ -1443,6 +1498,10 @@ impl Inner {
                 pills.push((kind, *r));
             }
         }
+        if pills.is_empty() {
+            return plan;
+        }
+        let space = self.space_width();
         // A pill's horizontal padding and the gap between pills are letter
         // spacing on the space beside it (the buffer text stays as is,
         // ED-01). A space between two pills serves both.
@@ -1455,7 +1514,7 @@ impl Inner {
                 .then_some((
                     it.line(),
                     it.line_index(),
-                    if c == ' ' { view::SPACE_WIDTH } else { 0.0 },
+                    if c == ' ' { space } else { 0.0 },
                 ))
         };
         for (kind, r) in pills {
@@ -1472,7 +1531,7 @@ impl Inner {
                 // Flush with the text column, as on R1.
                 if let Some(tag) = self.tags.pill_indent(kind) {
                     let from = self.iter(Pos::new(r.start.line, 0));
-                    self.buffer.apply_tag(tag, &from, &self.iter(r.end));
+                    plan.push((tag.clone(), from, self.iter(r.end)));
                 }
             } else if before.backward_char()
                 && let Some((l, c, base)) = beside(&before, r.start.line)
@@ -1492,9 +1551,32 @@ impl Inner {
             next.forward_char();
             // Where the character is already wide enough, nothing is added.
             if let Some(tag) = self.tags.pill_room(want - base) {
-                self.buffer.apply_tag(tag, &it, &next);
+                plan.push((tag.clone(), it, next));
             }
         }
+        plan
+    }
+
+    /// Width of a space in the body font, in px (the pill gap builds on it).
+    /// Measured, so a different font or text size gives the right room.
+    fn space_width(&self) -> f32 {
+        let font = self
+            .view
+            .pango_context()
+            .font_description()
+            .map(|d| d.to_string())
+            .unwrap_or_default();
+        let key = format!("{font}@{}", self.view.scale_factor());
+        if let Some((k, w)) = &*self.space_width.borrow()
+            && *k == key
+        {
+            return *w;
+        }
+        let layout = self.view.create_pango_layout(Some(" "));
+        let w = layout.pixel_size().0 as f32;
+        let w = if w >= 1.0 { w } else { view::SPACE_WIDTH };
+        *self.space_width.borrow_mut() = Some((key, w));
+        w
     }
 
     fn set_pointer_down(&self, down: bool) {
diff --git a/crates/burrow/src/editor/overlays.rs b/crates/burrow/src/editor/overlays.rs
index 871e468..04b1ab7 100644
--- a/crates/burrow/src/editor/overlays.rs
+++ b/crates/burrow/src/editor/overlays.rs
@@ -661,6 +661,11 @@ impl Inner {
         // or an image whose size changed, needs its space re-reserved before
         // anything is positioned against it.
         let mut resized = Vec::new();
+        // A cache keyed by width grows with every width a window drag passes
+        // through: start again past 256, once per pass.
+        if self.table_heights.borrow().len() > 256 {
+            self.table_heights.borrow_mut().clear();
+        }
         {
             let st = self.state.borrow();
             let mut pools = self.overlays.borrow_mut();
diff --git a/crates/burrow/src/editor/restyle.rs b/crates/burrow/src/editor/restyle.rs
index 77e6d37..6654d8b 100644
--- a/crates/burrow/src/editor/restyle.rs
+++ b/crates/burrow/src/editor/restyle.rs
@@ -288,7 +288,7 @@ impl Inner {
         let lines = self.buffer.line_count();
         let sigs = line_signatures(&model, lines);
         let index = LineIndex::build(&model, lines);
-        let active = active_elements(&model, self.cursor());
+        let revealed = active_elements(&model, self.cursor());
         let (dirty, full) = {
             let mut st = self.state.borrow_mut();
             let edit = st.pending_edit.take().unwrap_or(Edit {
@@ -296,6 +296,37 @@ impl Inner {
                 last: lines - 1,
                 delta: 0,
             });
+            // ED-04: with a button down the held-back cursor reveals
+            // nothing yet. Keep what was revealed (matched by its range
+            // moved past the edit), and reveal the rest on release.
+            let active = if st.pointer_down {
+                st.deferred = true;
+                let held: Vec<burrow_core::markdown::Range> = st
+                    .active
+                    .iter()
+                    .zip(&st.model.elements)
+                    .filter(|(on, _)| **on)
+                    .map(|(_, e)| {
+                        burrow_core::markdown::Range::new(
+                            burrow_core::markdown::Pos::new(
+                                edit.map_line(e.range.start.line),
+                                e.range.start.col,
+                            ),
+                            burrow_core::markdown::Pos::new(
+                                edit.map_line(e.range.end.line),
+                                e.range.end.col,
+                            ),
+                        )
+                    })
+                    .collect();
+                model
+                    .elements
+                    .iter()
+                    .map(|e| held.contains(&e.range))
+                    .collect()
+            } else {
+                revealed
+            };
             // A full restyle when asked, on the first parse, or when the
             // edit's line count doesn't add up (an inserted `\n` that joined
             // a `\r` before it into one `\r\n`, say).
diff --git a/crates/burrow/src/editor/view.rs b/crates/burrow/src/editor/view.rs
index f1447a6..1cf0874 100644
--- a/crates/burrow/src/editor/view.rs
+++ b/crates/burrow/src/editor/view.rs
@@ -90,7 +90,9 @@ mod imp {
         pub width: Cell<i32>,
         pub on_width: RefCell<Option<MarginCallback>>,
         /// Callout icons by kind and scale: looked up once, not per draw.
-        pub icon_cache: RefCell<Vec<(CalloutKind, i32, gtk::IconPaintable)>>,
+        pub icon_cache: RefCell<Vec<(CalloutKind, i32, i32, gtk::IconPaintable)>>,
+        /// The icon theme the cache was filled from; a different one empties it.
+        pub icon_theme: RefCell<String>,
     }
 
     #[glib::object_subclass]
@@ -285,14 +287,33 @@ impl LiveView {
         (top.line(), bottom.line())
     }
 
+    /// The intrinsic widths of one callout icon fetched at two sizes (a
+    /// check that the cache keys on size).
+    pub fn callout_icon_sizes(&self, a: i32, b: i32) -> (i32, i32) {
+        let kind = CalloutKind::Note;
+        let a = self.callout_paintable(kind, a).intrinsic_width();
+        let b = self.callout_paintable(kind, b).intrinsic_width();
+        (a, b)
+    }
+
     /// The icon for a callout kind, from the cache or the icon theme.
     fn callout_paintable(&self, kind: CalloutKind, size: i32) -> gtk::IconPaintable {
         let scale = self.scale_factor();
+        let theme = gtk::IconTheme::for_display(&self.display());
         let mut cache = self.imp().icon_cache.borrow_mut();
-        if let Some((_, _, p)) = cache.iter().find(|(k, s, _)| *k == kind && *s == scale) {
+        // The cache follows the icon theme, the scale and the size.
+        let name = theme.theme_name().to_string();
+        if *self.imp().icon_theme.borrow() != name {
+            cache.clear();
+            *self.imp().icon_theme.borrow_mut() = name;
+        }
+        if let Some((.., p)) = cache
+            .iter()
+            .find(|(k, sc, sz, _)| *k == kind && *sc == scale && *sz == size)
+        {
             return p.clone();
         }
-        let p = gtk::IconTheme::for_display(&self.display()).lookup_icon(
+        let p = theme.lookup_icon(
             callout_icon(kind),
             &[],
             size,
@@ -300,7 +321,7 @@ impl LiveView {
             gtk::TextDirection::None,
             gtk::IconLookupFlags::empty(),
         );
-        cache.push((kind, scale, p.clone()));
+        cache.push((kind, scale, size, p.clone()));
         p
     }
 
diff --git a/crates/burrow/src/note_header.rs b/crates/burrow/src/note_header.rs
index 66b4ed3..3a00b36 100644
--- a/crates/burrow/src/note_header.rs
+++ b/crates/burrow/src/note_header.rs
@@ -84,6 +84,14 @@ pub enum TitleEvent {
     Commit { text: String, explicit: bool },
 }
 
+/// The width the header gets: the view's width less its margins, or `None`
+/// while the view has none (an unallocated view is 0 wide, and measuring the
+/// header at 1 px wraps it to a huge height).
+fn header_width(view: i32, left: i32, right: i32) -> Option<i32> {
+    let w = view - left - right;
+    (w > 0).then_some(w)
+}
+
 /// `text` without the characters a title can't hold, and those characters
 /// (each once, in the order they appear).
 pub fn strip_forbidden(text: &str) -> (String, Vec<char>) {
@@ -310,10 +318,13 @@ impl NoteHeader {
         let (v, a, r) = (view.clone(), adj.clone(), reserved.clone());
         overlay.connect_get_child_position(move |_, child| {
             let x = v.left_margin();
-            let width = (v.width() - x - v.right_margin()).max(1);
-            let (_, height, _, _) = child.measure(gtk::Orientation::Vertical, width);
+            let avail = header_width(v.width(), x, v.right_margin());
+            let width = avail.unwrap_or(1);
+            // Before the view has a width the header can't be measured at
+            // one: measure it unconstrained, and don't reserve room yet.
+            let (_, height, _, _) = child.measure(gtk::Orientation::Vertical, avail.unwrap_or(-1));
             let want = HEADER_TOP + height + HEADER_GAP;
-            if r.get() != want {
+            if avail.is_some() && r.get() != want {
                 r.set(want);
                 // Changing the margin re-lays out the view; never do that from
                 // inside an allocation.
@@ -413,6 +424,14 @@ impl NoteHeader {
 mod tests {
     use super::*;
 
+    #[test]
+    fn no_header_width_before_the_view_has_one() {
+        assert_eq!(header_width(0, 0, 0), None);
+        assert_eq!(header_width(0, 48, 48), None);
+        assert_eq!(header_width(96, 48, 48), None);
+        assert_eq!(header_width(500, 48, 48), Some(404));
+    }
+
     #[test]
     fn forbidden_characters_are_stripped_and_named_once() {
         let (clean, refused) = strip_forbidden("a/b:c/d");
```

---

### Task 14a: Declarative window shells with Relm4 `view!` (§16)

Added during Task 14 at Ben's request (2026-11-12): static UI is declared with Relm4's `view!`, and hand-built GTK is only for dynamic parts (§20). The brief is the record; it is not reproduced as code here, because the commits are the implementation.

**Files:** `crates/burrow/src/app/{welcome.rs, switcher.rs, sidebar.rs, window/mod.rs, window/notice.rs}`, the spec (§20), `AGENTS.md`.

**Verification:** container-verified. Screenshots F3, A1, E5, No Note Open, D3 and E1 were compared with the pre-refactor shots (F3 and E5 match pixel for pixel). Real keys were tested: F9, Ctrl+Shift+N, Ctrl+M, F2 in the tree and in the editor, Alt+Left and Ctrl+W.

- [x] **Step 1: Convert** `Welcome`, the `NoteWindow` shell and both status pages, the conflict banner (a `NoticeModel` component), the vault switcher, and the sidebar row layout (a standalone `view!` in the factory setup). These stay imperative: the per-note `Pane`, the tree's `ListView`/`TreeListModel` wiring, the actions, and the G16 key controllers.
- [x] **Step 2: Review fixes.**
  - Deferred focus (`PendingFocus`), so F2 in the tree leaves the title focused.
  - The window title is set only when it changes.
  - `update_view` is skipped after Close.

### Task 14: Close out milestone 3

**Files:** Modify `docs/superpowers/plans/2026-11-11-burrow-m3-vault.md` (ticks, As built), `docs/superpowers/plans/2026-11-08-burrow-m2-editor.md` (retarget the deferred items Task 13 moved), `po/burrow.pot`.

**Verification:** by the controller, on `m3-vault` after the merge.

- [x] **Step 1: Merge.** With Ben's approval of this plan, fast-forward or merge `m3-draft` into `m3-vault`. The draft commits are the implementation, already reviewed task by task (see "How this plan was built").
- [x] **Step 2: Full verification.**
  ```sh
  cargo fmt --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  cargo run -q -p burrow-core --example fixtures -- target/fixtures
  cp docs/spike/home-server.md target/fixtures/
  for f in r1 spacing home-server long-5000; do tools/xvfb/run.sh --fidelity target/fixtures/$f.md; done
  tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md
  tools/i18n/update-pot.sh && git diff --stat po/
  ```
  Expected: all clean, zero FAIL, every bench check PASS, and the pot has no changes (or only line-number churn).
- [x] **Step 3: The known limit from Task 9.** Make `App` keep a switched-away vault alive until its last window closes, so a window whose final save failed after a vault switch is still reachable by Ctrl+Q. Do this only if it's small (one `Vec<Vault>` of retiring vaults, with `close_all` and `quit` covering it). Otherwise, leave it in the As built section as a known limit.
- [x] **Step 4: Final review.** Run a whole-branch review on the most capable model, `m3-vault` against `main`. Do one fix dispatch and one scoped re-review, then adjudicate what's left.
- [x] **Step 5: As built.**
  - Tick every box in this plan.
  - Add an "As built" section listing each task's commits, every ruling from the ledger (what, why, and the cost if wrong), the deferred items with their targets, and the known limits.
  - Retarget the M2 plan's deferred rows that Task 13 deferred again.
- [x] **Step 6: Ben's checklist.** Hand it over in fish, below. Anything Ben reports is fixed or logged before the merge.

**Ben's checklist** (TEST-05 and the roadmap's exit list):

```fish
cd $HOME/source/burrow
git switch m3-vault
cargo run -q -p burrow-core --example test_vault -- $HOME/burrow-test-vault
cargo run --release -p burrow
```

1. **First run (VLT-03).**
   - Burrow opens the welcome window (F3).
   - Try **Create a Vault**. The dialog should start in Documents with "Notes" filled in; the test container couldn't check that. If a Notes folder already exists, it asks "Replace?". Replace only opens the existing folder and deletes nothing, but judge the wording.
   - Then quit, and choose **Open Existing Folder…** on `$HOME/burrow-test-vault`.
2. **The tree (NAV-01, NAV-03).**
   - Folders come first, and the natural sort puts Note 2 before Note 10. `Äpfel`-style names sit beside their letter.
   - Expand some folders, quit, and relaunch: they're remembered.
   - Use the arrow keys, Enter, Shift+Enter, F2, and Ctrl+click.
   - Check after Shift+Enter that the new window selects its own note, not the row under the pointer. That looked wrong under Xvfb, which has no window manager.
3. **Edit in two windows (WIN-01).**
   - Open a note in one window, then try to open it from another: the first window comes to the front.
   - Ctrl+Shift+N opens a new window on a recent note.
   - Alt+Left and Alt+Right go back and forward, including while typing in the editor.
4. **Outside changes (VLT-08).** Open a note in Burrow and edit the same file in another editor:
   - With no local edits, the note reloads quietly and the cursor stays.
   - With local edits, the conflict banner appears. Keep Mine keeps your text; Reload takes theirs, and Ctrl+Z brings yours back.
   - `mv` the open note in a terminal: the window follows it.
   - `rm` it: the deleted banner appears.
   - `mkdir -p a/b/c; echo hi > a/b/c/x.md`: it appears in the tree within a second.
5. **Titles (NOTE-01 to NOTE-04).**
   - Ctrl+N, then type a first line: after a second the note renames itself, and its title stays faint.
   - Commit a title with Enter, and revert with Esc.
   - Type `/` in the title with the pointer elsewhere: a toast explains it.
   - Use an existing name: red outline.
   - Ctrl+N, then close at once: no file is left behind.
6. **Line endings and odd files (FILE-01, VLT-01).**
   - Type in `CRLF note`; `file` should still report CRLF.
   - `Not UTF-8` opens read-only with a banner.
   - `Huge` opens read-only in a plain view.
   - The symlinked note saves through to its target.
7. **Quit while a save has failed (FILE-04).**
   - `chmod 555` a folder, then edit a note in it: the "Couldn't save" toast appears with Retry.
   - Try Ctrl+W and Ctrl+Q, and switching notes: each asks Unsaved Changes. Try Esc and Enter in that dialog, which the container couldn't test.
   - `chmod 755` it back afterwards.
8. **Feel.**
   - Dark mode, including the banner tint.
   - A narrow window.
   - Clicking and dragging in the editor (real pointer).
   - Anything in the sidebar or header that looks off next to A1.
9. **Declarative shells (Task 14a).** These should look and behave exactly as before. Check:
   - the welcome window
   - the header and sidebar
   - the conflict banner
   - the vault switcher
   - F2 on the open note's row in the tree: the title is focused with its text selected.
10. **Switching with a kept window (VLT-05).**
    - Fail a save, as in item 7, then switch vault and Cancel the Unsaved Changes question for that window.
    - Ctrl+Q still asks about it.
    - Switching back to the first vault brings that window forward.


## As built

### Commits by task
| Task | Commits |
|---|---|
| 0 Plan, decisions, branch | 3436504, 1b9e163 |
| 1 Vault scan, natural sort, test vault | 41cdf0a, 51cfecd, ff63b0d, 87830dc |
| 2 `.burrow/` settings and state | 3ee8407, c4b336a |
| 3 Note documents | 0f82385, 9981798 |
| 4 Watcher | c3674e9, 511d4c7 |
| 5 Auto-title and rename checks | 2f31783, f3f79e4 |
| 6 App foundation, welcome | eebb6ad, 71be31b |
| 7 Vault service, note windows | e35adc8, 65597ad |
| 8 Sidebar tree, vault switcher | 34fe123 |
| 9 Notes in windows, saves | 91f87f3, 1968476 |
| 10 Titles | 02649af, 6de1e4b, 0d9377f |
| 11 Outside changes | 21e23d8, fb55e94 |
| 12 History, per-window syntax | c83e688, b8418f5 |
| 13 M2's carried items | 7e4a5fe, 712377e |
| 14 Close out | 7482500 (pot), f516b6a (retiring vaults), 9cb6f56 and 91ba1eb (final review) |
| 14a Declarative shells | cb9e17e, 97887a9 |

### How it differs from the original plan
- **Drafted from code.** The plan was written from code that drafter-implementers built and that was reviewed task by task on `m3-draft`. Execution was merging `m3-draft` (67aaf4e) plus Task 14.
- **Task 14a was added.** Ben ruled that static UI uses Relm4's `view!` (§20).
- **Task 14 Step 3 is done, with a change.**
  - A vault you switch away from stays in `App::retiring` until its last window closes. Ctrl+Q confirms and closes it too.
  - Switching back to that folder brings the kept window forward instead of resuming the vault. The re-review found that resuming raced with the window closing, so it was dropped.

### Rulings (what, why, cost if wrong)
- **Unchanged files stay unchanged.** An unedited file is never "changed": an equal raw hash means Clean. After a real edit, the whole file's line endings are normalised (FILE-01). Cost: none.
- **Keep Mine and recreating a deleted note** both use `prepare_forced_save`. Cost: a disk change made between the conflict and the click is overwritten, which is what Keep Mine means.
- **Natural sort folds accents** (NFD with the marks stripped), like GNOME Files. Cost: kana with dakuten fold together, and the tiebreak orders them.
- **Watcher remap is longest-`from`, applied simultaneously.** After a nested batch, `apply` checks the remapped paths and rescans if one is missing. Cost: a rare outside rename of a folder and a file at once shows the deleted banner instead of following.
- **Create a Vault uses `FileDialog::save`**, starting in `~/Documents` with "Notes" filled in. Cost: the dialog looks like a save dialog, and an existing Notes folder asks "Replace?", which only opens it (Ben to judge, checklist item 1).
- **New copy, logged in §20.** "Couldn't create the folder at {path}." and "Couldn't open the folder chooser." Cost: a copy tweak.
- **Two empty pages.** "No Note Open" shows when the vault has notes; E5 "No Notes Yet" only when it is empty. A vault with no recent list opens its first note. Cost: a copy tweak.
- **Renames use `renameat2(RENAME_NOREPLACE)`.**
  - It falls back to checking whether the target exists.
  - A case-only rename of the same inode is a plain rename.
  - A failure to read the siblings refuses the rename.

  Cost: none.
- **A refused title character shows a toast** ("“{char}” can't be used in a note title"). A taken title is marked accessible-Invalid with a description. Cost: toast noise.
- **An unreadable note stays in history as Skip**, and its toast repeats. Cost: repeated toasts.
- **Task 13 deferrals.**
  - Space tags growing back on resize: v1.x.
  - Real-pointer fidelity: M7 and Ben's checklist.
  - The fence after a heading sitting 2 px low, and the adjacent fenced reveal: M7.
  - Wide images at a narrow width: M4.
- **Final review.** Findings 1–3 and 5–7 were fixed. Symlinked notes are a known limit (below), because keying claims by resolved path is a design change this late. Cost: no live reload for symlinked notes.

### Known limits
- **Symlinked notes don't follow outside edits live.** The link and its target can also be open in two windows (§20, v1.x). The FILE-02 hash check turns the next save into a conflict, so nothing is lost.
- **Leaving a vault, then switching back.** If a final save fails while leaving a vault and the user keeps the window, switching back to that folder only brings the kept window forward. The note has to be settled first.
- **Some paths are not driven automatically.** A stale Deleted banner after an outside `mv` races autosave, and F2 on a note open in another window, are verified by reading the code only.

### Deferred items
| Item | Target |
|---|---|
| NOTE-03 "fixed when linked to"; NAV-01 Tags section | M4 (index) |
| Wide real images at narrow width | M4 |
| Fence after a heading 2 px low; adjacent fenced reveal; real-pointer fidelity | M7 |
| Space tags and table heights growing back on resize | v1.x |
| Symlinked notes and VLT-08/WIN-01 | v1.x |

### Final verification (91ba1eb)
- **Checks:** `cargo fmt --check`, clippy `-D warnings` and `cargo test --workspace` are all clean.
- **Fidelity:** r1 83/0, spacing 69/0 (4 SKIP), home-server 81/0, long-5000 83/0.
- **Bench:** every check passes. Keystroke median 7.18 ms; open, first screen styled, median 21.16 ms.
- **pot:** the same strings, reordered only.

### After Ben's checklist (2026-11-15)
Ben found no crashes. These fixes came out of his checklist:
- **Large notes painted under the title while loading** (68843a4). The header's top margin was queued at default idle priority, behind GTK's line validation. It's now queued at `HIGH_IDLE`. `BURROW_TRACE_OPEN=1` prints the first line's clearance below the header.
- **Breadcrumb** (5b32401, 6728c42). It has the 18 px inset from A1 and shows the full folder path from the vault name. When narrow, it drops whole leading folders behind "… / " (§20, WIN-02).
- **Sidebar highlight followed hover** (6c01845, 9d0938b). Rows no longer activate on a single click, and a selected note goes back to the open note when focus leaves the tree.
  - A selected folder keeps its highlight, because it's the New Note target (§20).
  - The selection follows renames.
  - Clicks with Shift or Ctrl, and quick double clicks, behave as expected.
  - New Note and Hide Sidebar no longer take focus.
- **Ben's decisions:**
  - The attachments folder is hidden from the tree while it has no notes (M7).
  - The sidebar collapsing or floating at narrow widths goes to M8 planning.
- **Already planned for later:** dragging to move notes and folders (NOTE-06, M4) and context menus (NAV-02, M4).
- **For M8's accessibility pass:**
  - Tree rows are no longer activatable (Enter is handled by the key controller), so check activation through assistive technology.
  - The right-to-left breadcrumb hasn't been run under an RTL locale.
