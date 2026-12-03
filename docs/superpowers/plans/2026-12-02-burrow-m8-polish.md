# Burrow Milestone 8: Adaptive and Polish Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Burrow works as a complete narrow side window (WIN-04, boards G1–G5), has its Preferences (§12, F1, F2) and Keyboard Shortcuts (§14) dialogs, passes an accessibility pass across every screen (ED-23), and its copy is reviewed against the HIG and the mockups (§15).

**Architecture:**
- **Adaptive layout:** the window's `AdwNavigationSplitView` gets `AdwBreakpoint`s on the window:
  - below 600 sp it collapses into separate sidebar and note pages (G3, G1);
  - below 500 sp backlinks open in an `AdwBottomSheet` (G5) and the properties block collapses to a summary row (G1).
  - F9's hide-while-expanded is kept for wide windows.
  - The minimum size is 360 × 360.
- **Preferences:** an `AdwPreferencesDialog` (a Relm4 component) with an Editor page bound to the existing GSettings keys and a Vault page that edits `.burrow/settings.json` through the vault service. Open editors follow font and line-width changes live.
- **Keyboard Shortcuts:** an `AdwShortcutsDialog` declared from §14's table, with a guard test that every accelerator the app registers is listed.
- **Accessibility:**
  - An AT-SPI audit under Xvfb checks that every control has an accessible name and role and can be reached from the keyboard.
  - The editor's accessible text is checked for hidden markers (ED-23's open question).
  - Ben does the Orca pass on his desktop.
- **Copy:** a unit test over `po/burrow.pot` enforces §15's punctuation. Each msgid is then reviewed against the HIG and the mockups.

**Tech Stack:** Rust 2024, Relm4 0.11 (`libadwaita`, `gnome_49`), gtk4-rs 0.11, libadwaita-rs 0.9 (`AdwBreakpoint`, `AdwBottomSheet`, `AdwPreferencesDialog`, `AdwShortcutsDialog`), sourceview5 0.11 (`v5_22`), gettext-rs 0.8. GNOME 51 runtime (GTK 4.24, libadwaita 1.10, GtkSourceView 5.22).

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Read these first:
- WIN-04 (§10)
- PROP-01's narrow summary row
- LINK-03's bottom sheet
- the breadcrumb (WIN-02)
- ED-23
- §12 Preferences
- §13 Theming (THEME-03 fonts)
- §14 Shortcuts
- §15 Copy
- ED-09 (line widths)
- §6.1 G12 (the text view's minimum width)
- §20, especially "Decided while planning milestone 8".

**Roadmap:** `docs/superpowers/plans/2026-11-08-burrow-v1.md`, milestone 8. Boards G1–G5, F1, F2, D4 (main menu), A1/A2 for comparison.

## Global Constraints

The constraints are in `.superpowers/sdd/2026-12-02-burrow-m8-polish/global-constraints.md`, and every task is bound by them. In short:
- Milestone 7's constraints still hold:
  - versions
  - files on disk are the truth
  - buffer integrity
  - GTK safety (G1, G2, G3, G11, G12)
  - no colour literals
  - §15 copy through gettext
  - `view!` for static UI
  - re-entrancy
  - GUI runs only under Xvfb
  - helper edits are one undo step.
- **Every narrow layout is checked at 360 × 640 and 480 × 640 under Xvfb in light and dark, next to its G board.**
- **Popovers** still go through `popover_anchor` (the guard test enforces it). This includes the narrow layouts.
- **Unbuilt controls rule ends here:** M8 builds Preferences, Keyboard Shortcuts, the bottom sheet, the summary row and the narrow search. Nothing visible is left for later milestones except packaging.

## Execution order and parallelism

| Stage | Tasks | How |
|---|---|---|
| A | 1, 2, 3 | In parallel, each in its own worktree off `m8-draft`, then merged. Task 1 owns the window layout; 2 and 3 only add menu items, actions and their dialogs. |
| B | 4, then 5 | On `m8-draft`, in order. Both sweep every screen, so they run after the layout and the dialogs exist. |
| C | 6 | The close-out, on `m8-polish` after Ben approves the plan. |

Each task is drafted by building it for real, test-first, on `m8-draft`, then its section is written from the verified code. Each task is reviewed, and its fixes are folded into its section.

## Tasks

### Task 1: Adaptive layout (WIN-04, boards G1–G5)

**Requirements:**
- **WIN-04:**
  - `AdwBreakpoint` at 600 sp: the split view collapses into separate sidebar and note pages, with a back arrow in the note header (G1, G3).
  - At 500 sp: backlinks in an `AdwBottomSheet` (LINK-03, G5) and the properties block as a summary row that expands when tapped (PROP-01, G1).
  - Minimum size 360 × 360.
  - "Narrow side windows must feel complete, not cramped."
- **Ben, 2026-12-02:** separate pages, as drawn, not a floating sidebar.
- **Ben's M3 feedback:**
  - The sidebar collapses on its own.
  - Opening it never widens the window.
  - At the minimum width the sidebar no longer takes two thirds of the window.
- **Search and tag filter narrow (G4).**
- **The breadcrumb's narrow behaviour (WIN-02):** check it, and finish it if it isn't done.
- **§6.1 G12:** the window can still shrink back after a wide note.

**Files (expected):**
- `crates/burrow/src/app/window/mod.rs`: breakpoints, the back button, F9.
- `crates/burrow/src/app/window/backlinks.rs`: popover or bottom sheet.
- `crates/burrow/src/note_header.rs` and `crates/burrow/src/properties/mod.rs`: the summary row (its text built in burrow-core, test-first).
- `crates/burrow/src/style.css`
- New fidelity checks in `crates/burrow/src/dev/`: the layout at 360/480/700/1000 px, the page shown after picking a note, F9 in both modes, the minimum size, the sheet, the summary row.

**Planning rulings (§20, "Decided while planning milestone 8"):**
- **Narrow pages:**
  - Below 600 sp, picking a note in the tree, the switcher, search or a link shows the note page.
  - The note header's back arrow and Alt+Left at the top of history show the sidebar page. Alt+Left elsewhere is history, as now.
  - F9 switches between the two pages.
  - A window opened narrow shows the note page when a note is open, otherwise the sidebar page.
- **Crossing the breakpoint** keeps the wide choice: a sidebar hidden with F9 at a wide size is still hidden after narrowing and widening again. `sidebar_shown` in `.burrow` window state stays the wide choice.
- **Summary row:** PROP-01's text, up to three non-empty values joined by " · ", then a chevron (G1). Tapping it opens the full block in place, and it stays open for that note until the window is wide again or another note opens.

**Draft steps:** follow the standard steps below.

### Task 2: Preferences dialog (§12, boards F1, F2)

**Requirements:**
- **§12 Editor page** (app-wide, GSettings):
  - Use System Font
  - Editor Font, insensitive while Use System Font is on
  - Line Width: Narrow 640, Medium 760, Wide 960, Full (ED-09)
  - Spell Check
  - Show Markdown Syntax (what new windows start with; Ben, 2026-11-11)
- **§12 Vault page** (per vault, `.burrow/settings.json`):
  - Location, with Show in Files
  - Create New Notes In
  - Attachment Folder (folder chooser, default `attachments`)
  - Use Obsidian Property Types
- **§14:** Ctrl+, and **Preferences** in the main menu (D4).
- **THEME-03:** the system font by default, base size 12 pt.

**Planning rulings (controller):**
- **Every change applies at once** to every open window. Nothing needs a restart.
- **Editor Font** chooses a family and a size. The size is the body size that the headings and code scale from (THEME-03's 12 pt is the default).
- **Location** is read-only. Changing a vault's folder is Open Folder as Vault…, not this field.
- **A new Attachment Folder** applies to new attachments only. Existing files aren't moved, and links aren't rewritten.
- **Use Obsidian Property Types:** off, properties show the types Burrow infers (or stored in `.burrow/types.json`, PROP-03). On, Obsidian's `.obsidian/types.json` wins. Open notes re-render.
- **Spell Check off** stops checking in every open editor and hides the right-click language menu. Show Markdown Syntax doesn't change open windows (Ctrl+M stays per window).
- **Draft rulings** for Ben are in spec §20 (the Bold-face limit noted there), "Drafting Preferences": the Editor Font row, what the font reaches, refused attachment folders, Obsidian's folder, a failed save, the dialog's size, no vault open.

**Files:**
- Create:
  - `crates/burrow/src/app/preferences.rs`: the `Preferences` component (`#[relm4::component(pub)]`, root `adw::PreferencesDialog`, 660 × 700).
  - `crates/burrow/src/editor/prefs.rs`: line-width nicks and labels, `font_css`, `font_label`, `system_font`, `current_font`, and `EditorFont`, the CSS provider that follows the font keys.
  - `crates/burrow/src/dev/prefs.rs`: the fidelity checks.
- Modify:
  - `burrow-core/src/attach.rs`: `folder_setting`, `FolderError` (`Outside`, `Hidden`, `NotUtf8`, `OuterSpace`), `obsidian_override`.
  - `app/app.rs`: the `app.preferences` action, `App::show_preferences`, `EditorFont` installed at startup, the dialog force-closed and its controller dropped on a vault switch.
  - `app/window/mod.rs`: one menu item, "Preferences", before About Burrow.
  - `app/vault.rs`: `Vault::set_settings`. `app/vault/properties.rs`: the types file follows the setting (the `USE_OBSIDIAN` constant is gone).
  - `app/window/pane.rs`: each editor calls `follow_preferences`.
  - `editor/view.rs`: `connect_font_changed`, `font_key`, and a font check in `size_allocate`. `editor/mod.rs`: `follow_preferences`, and `font_changed`, which clears the measured caches and restyles.
  - `dev/fidelity.rs`, `dev/mod.rs`, `po/POTFILES`, `po/burrow.pot`.
- `editor/tags.rs` is unchanged: tag scales already multiply the body font. The gschema is unchanged: every key existed.

**Interfaces other tasks rely on:**
- `app.preferences` (no parameter). Its accelerator `<Control>comma` is **not** registered on this branch. It goes into Task 3's `ACCELS` at merge, and in the Shortcuts dialog under General.
- The main menu's last section is Preferences, then About Burrow. Task 3 adds Keyboard Shortcuts between them (D4).
- `LiveEditor::follow_preferences(&gio::Settings)`. `LiveView::connect_font_changed(Fn())`, called when the view's font changes for any reason (the preference, the system font, the text scale).
- `Vault::set_settings(VaultSettings) -> io::Result<()>`. It writes nothing when the settings are unchanged.
- `PrefsMsg::FontChosen(pango::FontDescription)` and `PrefsMsg::AttachmentFolderChosen(PathBuf)` are what the choosers send. The fidelity checks send them directly.

**How it works:**
- The Editor page's rows are bound to GSettings (`settings.bind`). Line Width uses a nick ↔ index mapping, and the font label a mapping that shows "Family Size".
- **The font:** GTK only sets a text view's font through CSS. `EditorFont` keeps a rule like `textview.burrow-editor { font-family: "Serif"; font-size: 18pt; font-weight: 400; font-style: normal; }` on a display provider at APPLICATION+1. With Use System Font on, or no font chosen, the rule is empty, and `style.css`'s 12 pt applies.
- **Restyling after a font change:** GTK applies the new font at the next layout. `LiveView::size_allocate` compares the font key (the description, the scale factor and `gtk-xft-dpi`, so Large Text counts), and on a change the editor clears the table heights, the space width and the code tab key, then schedules a full restyle and an overlay pass. gtk4-rs has no `css_changed` vfunc.
- **Vault settings:** `Vault::set_settings` saves atomically. Then:
  - A new attachment folder updates the sidebar's hidden-attachments rule.
  - A new Use Obsidian Property Types reloads the types file, which sends `PropertyTypesChanged` if a type changed.
  - New notes and attachments read `vault.settings()` when they are made, so they follow at once.

**Tests (written first; seen failing):**

burrow-core, `attach.rs` (they failed to compile before the functions existed):

```rust
    #[test]
    fn a_chosen_folder_becomes_a_vault_relative_setting() {
        let setting = |p: &str| folder_setting(Path::new(V), Path::new(p));
        assert_eq!(setting("/v/attachments").as_deref(), Ok("attachments"));
        assert_eq!(setting("/v/Media/Files").as_deref(), Ok("Media/Files"));
        assert_eq!(setting("/v/Media/Files/").as_deref(), Ok("Media/Files"));
        // The vault's own folder is Obsidian's `/`.
        assert_eq!(setting("/v").as_deref(), Ok("/"));
        // Whatever is chosen, attachments then go there.
        for p in ["/v/attachments", "/v/Media/Files", "/v"] {
            let s = setting(p).unwrap();
            assert_eq!(folder("/v/A/n.md", &s, None), PathBuf::from(p), "{p}");
        }
    }

    #[test]
    fn a_chosen_folder_outside_the_vault_or_hidden_is_refused() {
        let setting = |p: &str| folder_setting(Path::new(V), Path::new(p));
        assert_eq!(setting("/elsewhere"), Err(FolderError::Outside));
        assert_eq!(setting("/vault2/img"), Err(FolderError::Outside));
        assert_eq!(setting("/v/../w"), Err(FolderError::Outside));
        assert_eq!(setting("/v/.burrow"), Err(FolderError::Hidden));
        assert_eq!(setting("/v/a/.git/x"), Err(FolderError::Hidden));
    }

    #[test]
    fn a_chosen_folder_whose_setting_would_be_trimmed_is_refused() {
        let setting = |p: &str| folder_setting(Path::new(V), Path::new(p));
        // The setting is read trimmed, so these would put files elsewhere.
        assert_eq!(setting("/v/ img"), Err(FolderError::OuterSpace));
        assert_eq!(setting("/v/img "), Err(FolderError::OuterSpace));
        assert_eq!(setting("/v/ a/b"), Err(FolderError::OuterSpace));
        assert_eq!(setting("/v/a/b\t"), Err(FolderError::OuterSpace));
        // Spaces inside the setting are kept, and files go where chosen.
        for p in ["/v/My Files", "/v/a/ b", "/v/a /b"] {
            let s = setting(p).unwrap();
            assert_eq!(folder("/v/A/n.md", &s, None), PathBuf::from(p), "{p}");
        }
    }

    #[test]
    fn obsidian_overrides_only_with_a_usable_setting() {
        assert_eq!(obsidian_override(None), None);
        assert_eq!(obsidian_override(Some("{}")), None);
        assert_eq!(obsidian_override(Some("{not json")), None);
        let json = r#"{"attachmentFolderPath": "../outside"}"#;
        assert_eq!(obsidian_override(Some(json)), None);
        let json = r#"{"attachmentFolderPath": "Media/Files"}"#;
        assert_eq!(
            obsidian_override(Some(json)).as_deref(),
            Some("Media/Files")
        );
        let json = r#"{"attachmentFolderPath": "./"}"#;
        assert_eq!(obsidian_override(Some(json)).as_deref(), Some("./"));
    }
```

`app/vault.rs` (they failed to compile before `set_settings` existed):

```rust
    #[test]
    fn unchanged_vault_settings_write_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        v.set_settings(v.settings()).unwrap();
        assert!(!dir.path().join(".burrow/settings.json").exists());
    }

    #[test]
    fn vault_settings_are_saved_and_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let v = vault_in(dir.path());
        let mut s = v.settings();
        s.new_notes_in = state::NewNotesIn::VaultRoot;
        s.attachment_folder = "Media/img".into();
        s.use_obsidian_property_types = false;
        v.set_settings(s.clone()).unwrap();
        assert_eq!(v.settings(), s);
        assert_eq!(state::load_settings(dir.path()), s);
        assert_eq!(vault_in(dir.path()).settings(), s);
    }

    #[test]
    fn a_new_attachment_folder_moves_nothing_and_shows_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "attachments/pic.png", "png");
        write(dir.path(), "Media/x.png", "png");
        write(dir.path(), "a.md", "a");
        let v = vault_in(dir.path());
        assert_eq!(top_names(&v), ["Media", "a"]);
        let mut s = v.settings();
        s.attachment_folder = "Media".into();
        v.set_settings(s).unwrap();
        // The old folder is an ordinary folder now; the new one is left out.
        assert_eq!(top_names(&v), ["attachments", "a"]);
        assert!(dir.path().join("attachments/pic.png").is_file());
    }

    #[test]
    fn obsidian_property_types_follow_the_setting() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            ".obsidian/types.json",
            r#"{"types": {"due": "date"}}"#,
        );
        write(
            dir.path(),
            ".burrow/types.json",
            r#"{"types": {"due": "text"}}"#,
        );
        let v = vault_in(dir.path());
        assert_eq!(v.property_type("due"), Some(PropType::Date));
        let mut s = v.settings();
        s.use_obsidian_property_types = false;
        v.set_settings(s.clone()).unwrap();
        assert_eq!(v.property_type("due"), Some(PropType::Text));
        // Stored types go to Burrow's own file now.
        v.set_property_type("size", PropType::Number).unwrap();
        let burrow = std::fs::read_to_string(dir.path().join(".burrow/types.json")).unwrap();
        assert!(burrow.contains("\"size\""), "{burrow}");
        let obsidian = std::fs::read_to_string(dir.path().join(".obsidian/types.json")).unwrap();
        assert!(!obsidian.contains("size"), "{obsidian}");
        // Reopened, the vault reads the file the setting names.
        assert_eq!(
            vault_in(dir.path()).property_type("due"),
            Some(PropType::Text)
        );
        s.use_obsidian_property_types = true;
        v.set_settings(s).unwrap();
        assert_eq!(v.property_type("due"), Some(PropType::Date));
    }
```

`editor/prefs.rs` unit tests cover these:
- line-width nicks round-trip
- the system font needs no rule
- a chosen font gives its family, its size in pt, and its weight and style
- `font_label` falls back to 12 pt
- CSS string escaping.

Fidelity (`dev/prefs.rs`, run at the end of `fidelity::run`). It uses in-memory GSettings and a temporary vault; the dialog is presented over the dev window. The checks:
- Preferences opens on its Editor page (F1)
- Line Width in Preferences changes an open editor's column at once (ED-09)
- the Line Width row follows its setting
- Editor Font is insensitive while Use System Font is on (F1)
- a chosen Editor Font is the open editor's body font at once (§12)
- the body and headings scale from the chosen size (THEME-03)
- a font change restyles the note: tags and overlays are a full restyle's
- Use System Font goes back to the system font at 12 pt (THEME-03)
- Spell Check off stops checking open editors and hides the menu (ED-22)
- Show Markdown Syntax in Preferences saves what new windows start with
- the Vault page shows the vault's folder (F2)
- Create New Notes In is saved and in force at once (§12)
- Use Obsidian Property Types is saved and in force at once (PROP-03)
- a chosen Attachment Folder is saved vault-relative and shown (ED-18)
- a folder outside the vault, hidden, or named with outer spaces is refused, and nothing changes
- the vault settings round-trip through .burrow/settings.json
- Obsidian's attachment folder shows (Files/img; an empty setting shows `/`), and the row can't change it (ED-18)

With `follow_preferences` and the font check stubbed out, "Line Width … at once" and "a font change restyles the note" FAIL, and the rest of the run passes.

**Commands and expected output:**
- `cargo test --workspace`: all pass (burrow 407, burrow-core 433, …).
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `BURROW_XVFB_CONTAINER=burrow-xvfb-t2 tools/xvfb/run.sh --fidelity target/fixtures/r1.md`: 421 PASS, 0 FAIL.
- `BURROW_XVFB_CONTAINER=burrow-xvfb-t2 tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md`: every line PASS (keystroke median 8.8 ms).
- Screenshots: `tools/xvfb/app.sh` on a `tools/sample-vault.sh` vault, opened with `key ctrl+comma` (light, and dark with `BURROW_APP_ENV=ADW_DEBUG_COLOR_SCHEME=prefer-dark`; 1000, 480 and 360 wide). The 480 and 360 runs need the accelerator from the merge, or the menu.

**Deviations:**
- Editor Font is an activatable row (font and chevron, as F1 draws it) that opens `GtkFontDialog`, not a `GtkFontDialogButton`, whose raised "Adwaita Sans Regular 12" button doesn't match F1. A chosen face applies too.
- New copy uses straight apostrophes, like the existing msgids (Task 5's copy review rules on quotes).

### Task 3: Keyboard Shortcuts dialog (§14)

**Requirements:**
- **§14:** an `AdwShortcutsDialog` listing every shortcut in §14's table, opened with Ctrl+? and from **Keyboard Shortcuts** in the main menu (D4).

**Files:**
- Create `crates/burrow/src/app/shortcuts.rs`: `sections()` (the table of every shortcut, by section: General, Notes, Editing, Tables, Sidebar), `present(parent)` (builds `adw::ShortcutsDialog` / `ShortcutsSection` / `ShortcutsItem` from it) and the guard tests. libadwaita-rs 0.9 exposes all three types, so no `.ui` string is needed. The dialog is built in code, not `view!`, because its rows are data shared with the guard tests (one row per key), not static layout.
- Modify `crates/burrow/src/app/app.rs`: the window accelerators move out of `run()` into `pub(super) const ACCELS` (so the test can read them) and gain `("win.shortcuts", &["<Control>question"])`.
- Modify `crates/burrow/src/app/window/mod.rs`: the `win.shortcuts` action (opens the dialog over the window) and one menu item, **Keyboard Shortcuts**, in the last section before About.
- Modify `crates/burrow/src/app/mod.rs`, `po/POTFILES`, `po/burrow.pot`.

**Interfaces other tasks rely on:**
- `shortcuts::sections()` (returns `Section { id, title, entries }`, each `Entry { title, accel, scope }`): a new shortcut anywhere must be added here. The Preferences row (`<Control>comma`) is already listed; Task 2 adds its Preferences menu item and `app.preferences` with `<Control>comma` to `ACCELS` at merge, and the guard then checks it.
- The menu change is one `app.append(...)` line.

**Tests (crates/burrow/src/app/shortcuts.rs, `cargo test -p burrow shortcuts`):**
- `every_app_accelerator_is_listed`: every accelerator in `app::ACCELS` is in `sections()`.
- `every_spec_key_is_listed_in_its_scope`: `include_str!`s the spec, parses §14's table, and requires every (scope, key) pair (scope: tables, sidebar, other, from the Scope column) to be in the dialog under the same scope, spelled as §14 spells it (`display()` turns `<Control><Shift>n` into `Ctrl+Shift+N`). Covers the editor keys the app doesn't set as accelerators; removing the Tables "Next cell" row fails it although Editing still has Tab.
- `scoped_rows_say_where_they_work`: checks the rows' `Scope` data (section ids, not translated text): Tables rows are `InsideTables`, Sidebar rows `SidebarOnly`, Editing's Tab and Shift+Tab `OutsideTables`, and every scoped row's title has a parenthesised place.
- `accelerators_are_set_only_from_the_listed_table`: walks `src/`; exactly one `set_accels_for_action` (the `ACCELS` loop) and `ShortcutController::new` only in `app/window/mod.rs` (3) and `dev/window.rs` (1), so a new key binding outside the table fails until it is added to the dialog and the allowlist.
- `display_matches_spec_spelling`.
- Fix round 1 also adds Ctrl+G / Ctrl+Shift+G (find next / previous, ED-21) to §14 (corrected in §20) and to Editing.
- Failed first: with the Show Markdown Syntax row removed, both guard tests fail (`win.show-syntax: accelerator <Control>m is not in the Keyboard Shortcuts dialog`; `§14 key Ctrl+M is not in the dialog`).

**Commands:**
- `cargo test -p burrow shortcuts`: 5 passed.
- Under Xvfb (`BURROW_XVFB_CONTAINER=burrow-xvfb-t3 tools/xvfb/app.sh NAME "wait 2; size 1000,700; act shortcuts; wait 2; shot NAME" target/fixtures`): the dialog opens; `key ctrl+question` also opens it; the menu shows **Keyboard Shortcuts** with Ctrl+? beside it.

**Rulings (controller, draft):** recorded in §20 (window action; sentence-case titles; scope suffixes; table-key titles from the B6 hints).

**Deviations:** none from the brief. The menu item sits before About; Task 2's Preferences item goes above it, as D4 shows.

### Task 4: Accessibility pass (ED-23)

**Requirements:**
- **ED-23:**
  - Every control can be reached from the keyboard.
  - The overlay widgets have keyboard equivalents.
  - Screen readers read the rendered text without the hidden markers. This is still unverified; settle it now.
- **Every screen:**
  - main window, wide and narrow
  - every popover and menu
  - dialogs: Preferences, Keyboard Shortcuts, Move To…, rename, delete
  - the welcome window, the quick switcher, search, the tag filter, find, banners and toasts.

**Files (expected):**
- A dev mode or script that walks the AT-SPI tree under Xvfb. It adds `at-spi2-core` and python3-gi Atspi to `tools/xvfb/Containerfile` if missing. It reports controls with no name, icon-only buttons with no label, and widgets the keyboard can't reach (focus chain).
- Fixes across the app.
- A finding on the editor's accessible text: what GTK 4.24's `GtkTextView` `AccessibleText` exposes for invisible-tagged text, and a fix or a documented limit, brought to Ben as a ruling if it can't be fixed.

**Planning rulings (controller):**
- The automated audit is the gate. Ben's Orca pass on his desktop is on the exit checklist. Orca isn't run under Xvfb unless its debug output proves useful for the editor question.

**Draft steps:** follow the standard steps below.

### Task 5: Copy review (§15)

**Requirements:**
- **§15:**
  - Header capitalisation for buttons and menu items, sentence case for body text.
  - Real ellipses (…) and typographic quotes (“ ”).
  - Every string through gettext.
- **The mockups' wording, where they draw a string.**

**Files (expected):**
- A unit test over `po/burrow.pot`: no `...` or straight quotes in msgids, plus the header-capitalisation rule for strings marked as menu items or buttons (by msgctxt or a list).
- String fixes across the app.
- A regenerated `po/burrow.pot`.
- A table in the task's section: every changed string, old → new, and why.

**Draft steps:** follow the standard steps below.

### Task 6: Close out milestone 8

- [ ] **Step 1: Merge** `m8-draft` into `m8-polish`.
- [ ] **Step 2: Verify:**
  - `cargo test --workspace`, clippy and fmt
  - fidelity r1, spacing, home-server (`docs/spike/home-server.md`), eof-quote, eof-callout and long-5000 (release), all at 0 FAIL
  - the bench
  - PERF-05 (`cargo run --release -p burrow-core --example index_bench`)
  - the leak probe
  - the pot.
- [ ] **Step 3: Final review** of the whole branch on the most capable model, then one fix round and one scoped re-review.
- [ ] **Step 4: As built.** Append an "As built" section to this plan.
- [ ] **Step 5: Ben's checklist.** Hand it to Ben, in fish. Anything he reports is fixed or logged before the merge.

**Ben's checklist (exit):**
1. Use Burrow in a narrow side window for a day:
   - 360 and 480 px wide
   - the tree page and the note page
   - the back arrow and F9
   - backlinks in the bottom sheet
   - the properties summary row
   - search and the tag filter.
2. Dark mode on every screen, wide and narrow.
3. Keyboard only:
   - every control reached with Tab
   - every popover and dialog opened and closed without the mouse
   - the shortcuts dialog with Ctrl+?.
4. Preferences:
   - each Editor setting changes open notes at once
   - each Vault setting is kept after a restart.
5. Orca: read a note with links, a table and a callout. No `[[`, `**` or `|` is read aloud.

## Standard draft steps (Tasks 1–5)

- [ ] Read the spec sections and boards named in the task, the global constraints and §20.
- [ ] Write failing tests first: burrow-core unit tests for pure rules, fidelity checks for GTK behaviour. Run them and see them fail.
- [ ] Build the task. Run fmt, clippy, the tests, and fidelity r1 at 0 FAIL. Run the release bench if editor code changed.
- [ ] Screenshot every changed screen under Xvfb (light and dark; 360, 480 and 1000 px where layout changed) and compare it with its board.
- [ ] Record new rulings in spec §20 under "Decided while planning milestone 8", in the same commit as the code.
- [ ] Commit, naming the requirement IDs.
- [ ] Write the task's section here from the verified code: files, interfaces, the tests and their code, the commands with expected output, and any deviation.
