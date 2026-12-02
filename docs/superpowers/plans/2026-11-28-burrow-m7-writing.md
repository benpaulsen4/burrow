# Burrow Milestone 7: Writing Helpers Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Helpers for writing Markdown: the insert menu (`/`, Ctrl+/, Insert…), tables with keyboard helpers, callouts with the type picker, list and quote continuation, formatting shortcuts and URL paste, pasted and dropped images and files, spell check, and code block highlighting.

**Architecture:**
- **burrow-core gains the pure text rules, test-first:**
  - `edit`: what Enter does on a list, task, quote or callout line (continue, outdent an empty nested item, end), list indent and outdent (ordered items renumbered so they stay lists), wrapping and unwrapping formatting markers, Ctrl+K's link, URL paste, and `place_block` for ED-13's blank lines.
  - `table`: cell spans, Tab/Enter stepping, new rows and columns, re-alignment, and the inserted table. Pipes in inline code split cells, as GFM does.
  - `callout`: a callout's `[!type]` header and its rewrite. `insert`: the insert menu's items, fuzzy filter and placement.
  - `attach`: the attachments folder rules (vault setting, Obsidian's `attachmentFolderPath`, `./`), Windows-safe names with Obsidian's ` 1` suffix, note-relative links, and storing without ever overwriting.
  - `markdown` records where a table starts on its line, and reads a lone list marker nested in a list item as an empty item rather than a heading underline (Ben).
- **burrow:**
  - The editor's keys go through one capture-phase router, `Inner::editor_key`: the callout picker while it is open, Ctrl+Enter, Alt+Enter, the insert menu (`/`, Ctrl+/), tables, then lists and formatting. Keys a helper doesn't use fall through.
  - The insert menu (B5), the table hint bar (B6) and the Callout Type picker (B7) are popovers anchored at Burrow's own G1/G2-safe positions.
  - Paste and drop go through a capture-phase drop target that keeps GTK's format check, with drop positions from `LiveView::pos_at`, never `get_iter_at_location`.
  - Spell check is libspelling's buffer adapter, with Burrow's no-spell-check tag on code, URLs, wikilink targets, tags and markers. Burrow draws the wavy underline itself, because an underlined tag makes GTK re-measure lines.
  - Code blocks are highlighted from GtkSourceView's language definitions in a hidden buffer, copied across as Burrow token tags in idle time, for blocks up to 150 lines.
  - Overlays set an image placeholder's icon only when it changes, which removed a per-keystroke icon lookup.

**Tech Stack:** Rust 2024, Relm4 0.11 (`libadwaita`, `gnome_49`), gtk4-rs 0.11, libadwaita-rs 0.9, sourceview5 0.11 (`v5_22`), comrak 0.59, saphyr =0.3.4, gettext-rs 0.8, libspelling 0.4. GNOME 51 runtime (GTK 4.24, libadwaita 1.10, GtkSourceView 5.22).

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Read these first:
- §6: ED-12 to ED-15, ED-17, ED-18, ED-20, ED-22, ED-23; §6.1 (G1, G2, G11); §6.2 PERF-01
- §5: FILE-01, FILE-03
- §14 (shortcuts), §15 (copy)
- §20, especially "Decided while planning milestone 7".

**Roadmap:** `docs/superpowers/plans/2026-11-08-burrow-v1.md`, milestone 7. Boards B5, B6 and B7; R1 and R2 for code blocks.

## Global Constraints

The constraints are in `.superpowers/sdd/2026-11-28-burrow-m7-writing/global-constraints.md`, and every task is bound by them. In short:
- Milestone 6's constraints still hold: versions, files on disk are the truth, buffer integrity, GTK safety (G1, G2, G3, G11), no colour literals, §15 copy through gettext, `view!` for static UI, re-entrancy, and the Xvfb-only GUI.
- Every helper edit is one undo step, and helpers never change text they aren't about (FILE-03).
- Editor helper keys are handled in the capture phase, after the link popup and find take theirs; keys a helper doesn't use fall through.
- libspelling is a new system dependency (the Xvfb container now, the Flatpak in milestone 9).
- Controls for later milestones stay out: Preferences (with the spell-check switch and the attachments folder field) and Keyboard Shortcuts (M8).

## Execution order and parallelism

| Stage | Tasks | How |
|---|---|---|
| A | 5, 6, 7 | In parallel, each in its own worktree off `m7-draft`, then merged. |
| B | 4, 2, 3, 1 | In order on `m7-draft`: the key helpers first, then tables and callouts, and the insert menu last, since it inserts their blocks. |
| C | 8 | The close-out, on `m7-writing` after Ben approves the plan. |

Each task is drafted by building it for real, test-first, on `m7-draft`, then writing its section from the verified code; each is reviewed, and its fixes are folded into its section.

## Tasks

### Task 1: The insert menu

**Requirements:** ED-13 (opening with `/` at the start of an empty line,
Ctrl+/ over GtkTextView's `select-all` in the capture phase while Ctrl+A
still selects all, and **Insert…** in the main menu; on a line with text
the block goes on a new line after it; B5's items and groups with their
Markdown shortcuts; fuzzy filtering after `/`, callout type names matching
(`/warn` offers Warning Callout); Enter replaces the `/query`; Esc closes
and leaves the text; blank lines around the block where needed, `---`
under a paragraph and at the top of a note; `/` elsewhere never opens it,
board **B5**), §14 (Ctrl+/; Insert… in the main menu, board **D4**), §15
(copy through gettext), ED-18 (Image… attaches as a drop does; Ben's §20
ruling: other files are attached too, so the chooser offers images first
and all files second), FILE-01 (the block takes the note's line ending),
FILE-03 (opening and closing without a choice changes nothing), §6.1 G1/G2
(the menu is Burrow's own popover, pointed with cursor locations).

**Files:**
- Create: `crates/burrow-core/src/insert.rs` (+ 6 unit tests): `Group`,
  `Item`, `ITEMS`, `Item::{group, shortcut, block}`, `Block`, `Hit`,
  `Filtered`, `filter`, `Inserted`, `place`.
- Modify: `crates/burrow-core/src/lib.rs` (`pub mod insert`),
  `crates/burrow-core/src/vault/mod.rs` (`IMAGE_EXTENSIONS`, shared by
  `is_image_path` and the chooser's filter).
- Create: `crates/burrow/src/editor/insert_menu.rs`: B5's popover (declared
  with `view!`), the `/` trigger, Ctrl+/, its keys, the choice,
  `insert_block`, Image…'s file dialog, `LiveEditor::open_insert_menu` and
  test hooks.
- Modify (review fixes, PERF-01): `crates/burrow/src/editor/overlays.rs`
  (`fill` sets only a changed icon name or label; an image goes back to the
  slot already showing it, `ImageSlot::source`; `image_slot_icons` for the
  bench), `crates/burrow/src/editor/view.rs` (the callout icon cache
  empties on the theme's `changed` signal), `crates/burrow/src/dev/bench.rs`
  (counts image icon sets during timed keystrokes; must be 0),
  `crates/burrow/src/main.rs` (`add_source_icons`, used by `app::run` and
  the dev window in every mode), `crates/burrow/src/app/app.rs`.
- Modify: `crates/burrow/src/editor/mod.rs` (the `insert_menu` field, its
  dispose and install, first in `Inner::editor_key`, closed by a load, a
  reload and focus leaving, placed by the position idle),
  `crates/burrow/src/editor/writing.rs` (`LineKind`, `line_kind` and
  `latin_key` are `pub(super)`), `crates/burrow/src/editor/attach.rs`
  (`attach_files_at` is `pub(super)`; `Spot::block`: the menu's Image…
  links placed by `edit::place_block`), `crates/burrow/src/editor/callout.rs`
  (`Inner::callout_list`), `crates/burrow/src/style.css`
  (`popover.insert-menu`).
- Modify: `crates/burrow/src/app/window/mod.rs` (`win.insert`, Insert… in
  the main menu with Ctrl+/ shown, `WinMsg::Insert`, enabled while the note
  can be edited), `crates/burrow/src/app/window/pane.rs`
  (`Pane::attach_files` replaced by `can_insert`, `connect_can_insert`,
  `open_insert_menu`). Ctrl+/ is the editor's own key, not an accelerator
  (see decisions); `app/app.rs` changes only for the shared icon path.
- Create: `data/icons/hicolor/scalable/actions/burrow-insert-{heading,quote,table,code,divider}-symbolic.svg`.
- Create: `crates/burrow/src/dev/insert_menu.rs`: 18 fidelity checks.
- Modify: `crates/burrow/src/dev/fidelity.rs` (one call),
  `crates/burrow/src/dev/mod.rs`, `crates/burrow/src/dev/window.rs`
  (Burrow's icons, as the app adds them), `docs/editor-notes.md` (binding
  and G2 audit rows; the icon-name finding),
  `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§20: the insert
  menu), `po/POTFILES`, `po/burrow.pot`.

**Interfaces:**
```rust
// burrow_core::insert
pub enum Group { Text, Blocks }
pub enum Item { Heading, BulletedList, NumberedList, TaskList, Quote, Table,
                Callout(Option<CalloutKind>), CodeBlock, Divider, Image }
pub const ITEMS: [Item; 10];                     // B5's order
impl Item {
    pub fn group(self) -> Group;
    pub fn shortcut(self) -> &'static str;       // "#", "-", "1.", "[ ]", ">", "```", "---"; "" for none
    pub fn block(self) -> Option<Block>;          // None: Table, Callout, Image
}
pub struct Block { pub text: &'static str, pub cursor: (usize, usize) }
pub struct Hit { pub item: Item, pub positions: Vec<usize> }
pub struct Filtered { pub hits: Vec<Hit>, pub best: Option<usize> }
pub fn filter(query: &str, label: impl Fn(Item) -> String,
              type_name: impl Fn(CalloutKind) -> String) -> Filtered;
pub struct Inserted { pub splice: Splice, pub cursor: (usize, usize) }
pub fn place(block: Block, prev: Option<&str>, line: &str, next: Option<&str>) -> Inserted;
// burrow_core::vault
pub const IMAGE_EXTENSIONS: [&str; 8];
// editor
// attach::Spot gains `block: bool` (the menu's Image…: place_block).
impl LiveEditor {
    pub fn open_insert_menu(&self) -> bool;       // Insert…: focus the view, open at the cursor
    pub fn insert_menu_rows(&self) -> Option<(Vec<String>, Option<usize>)>; // tests
    pub fn insert_menu_shown(&self) -> bool;      // tests
    pub fn flush_insert_menu(&self);              // tests
    pub fn click_insert_row(&self, at: usize);    // tests
    pub fn set_insert_picks(&self, files: Vec<gio::File>); // tests: Image… without a dialog
    pub fn image_slot_icons(&self) -> Vec<gtk::Image>;     // bench: count icon-name sets
}
// crate root: pub fn add_source_icons(display: &gdk::Display)
// app
impl Pane {
    pub fn can_insert(&self) -> bool;
    pub fn connect_can_insert(&self, f: impl Fn(bool) + 'static);
    pub fn open_insert_menu(&self);
}
// Removed: Pane::attach_files (nothing called it; Image… attaches inside the editor).
// win.insert (WinMsg::Insert); Insert… in the main menu shows "<Control>slash".
```

**Verification:** container-verified. `cargo test --workspace` 1134 pass
(6 new); clippy and fmt clean; fidelity r1 **351 PASS / 0 FAIL** (333
before, 18 new); release bench on long-5000, with Burrow's icon folder in
the search path as the app has it: **6 of 6 runs 18 PASS / 0 FAIL**,
keystroke p95 10.97, 10.71, 11.76, 10.91, 11.61, 11.78 ms, and 0 image
icon sets over the 20 timed keystrokes (before the fix: 425 and 437; p95
18.8–20.0 ms in three runs). Screenshots `shots/t1-b5-light.png`,
`shots/t1-b5-dark.png` (B5), `shots/t1-warn-dark.png` (`/warn`),
`shots/t1-fix-li.png` and `shots/t1-fix-none.png` (filtering, "No matches"),
`shots/t1-d4-menu.png` (D4: Insert… Ctrl+/), `shots/t1-insert-open.png`
(Insert… opens the menu at the cursor), `shots/t1-task-filter.png`,
`shots/t1-built.png` (a note built with the keyboard only, real app),
`shots/t1-ctrl-a.png` (real Ctrl+A selects all), `shots/t1-image-dialog.png`
and `shots/t1-image-filters.png` (Insert Image, Images then All Files),
`shots/t1-image-block.png` (a file chosen through the dialog, placed as a
block).

Work in `/home/ben/source/burrow-m7-draft` on `m7-draft`, after Task 3
(`3e31862`). The steps reproduce `721764c` and its review fixes `d905128` and
`2609a7c` together.
`export BURROW_XVFB_CONTAINER=burrow-m7-draft` for every container run.

**Decisions this task made** are recorded in spec §20 ("The insert
menu", Step 9). In short:
- A blank line is one that is empty or only spaces and tabs; `/` there
  opens the menu, except in a code block, a table or the front matter
  (shown or hidden). The `/` is always typed as usual; the menu opens once
  it is in the text.
- The query is the rest of the `/`'s line; the menu closes when the `/`
  goes or the cursor leaves the `/query` (Left within it keeps it open).
- With nothing matching, a "No matches" row that can't be chosen; Enter
  then closes the menu and makes its line break, and typing on may bring
  matches back.
- Matches keep B5's order and groups; the best-scoring one is selected. A
  callout type is offered ("Warning Callout", after Callout) only when its
  own name matches, so `/call` doesn't list all four.
- Opened by Ctrl+/ or Insert…, there is nothing to filter: "Type to filter"
  is hidden, and any other key closes the menu and goes on, as the Callout
  Type picker does.
- In a code block, a table or the front matter, Ctrl+/ and Insert… open
  nothing and ring the bell; Ctrl+/ is still taken, so it never selects
  all.
- Ctrl+/ is not an application accelerator: Insert… shows it as its
  `accel` attribute (as Rename Note… shows F2), so Ctrl+/ in an entry is
  still `select-all`. Ctrl+KP_Divide and Ctrl+Shift+/ (a shifted `/`)
  count.
- Code Block inserts an opening and a closing fence with the cursor on the
  info string; Divider inserts `---` and a line after it with the cursor
  (between paragraphs an empty cursor line stays if nothing is typed).
- Image… allows several files; the chooser is titled "Insert Image" with
  an "Insert" button, images first then all files (Ben). Cancelled, the
  `/query` stays. Chosen, the files are attached as ED-18 says, but the
  links are a block like every menu item: they replace the `/query` with
  ED-13's blank lines, or go on a new line after a line with text, whatever
  the files' type. Drops and pastes keep ED-18's placement.
- Icons: Adwaita's for the lists, the task (`checkbox-checked`), Callout
  (B5's triangle, `dialog-warning`) and Image… (`image-x-generic`);
  Burrow's own for Heading, Quote, Table, Code Block and Divider. A callout
  type the filter offers has the editor's icon for it in its colour.
- The bench, the checks and the real app run with the same icon search
  path; a keystroke sets no icon (`overlays::fill`).

- [ ] **Step 1: Core: the items, the filter and the blocks (TDD)**

Create `crates/burrow-core/src/insert.rs`:

````rust
//! The insert menu (spec ED-13, board B5): its items, the filter, and the
//! text of each simple block with the blank lines around it. Pure: the
//! editor (`editor/insert_menu.rs`) shows the menu and makes the edit.
//! Tables, callouts and images have helpers of their own (ED-14, ED-15,
//! ED-18), which the editor calls.
//!
//! - **Items,** in B5's order and groups: Text (Heading, Bulleted List,
//!   Numbered List, Task List, Quote) and Blocks (Table, Callout, Code
//!   Block, Divider, Image…). Each shows its Markdown shortcut on the right
//!   where it has one.
//! - **Filtering** is fuzzy over the labels the user sees (translated, so
//!   the editor passes them in). A callout type's name matching the query
//!   offers that type too, after Callout: `/warn` offers "Warning Callout".
//!   Matches keep the menu's order; the best one is selected.
//! - **Placing** (`place`): on a blank line the block replaces it; on a
//!   line with text it goes on a new line after it; a blank line separates
//!   it from text before and after, and a divider at the very top of a note
//!   gets one before it too (`edit::place_block`).

use crate::callout::KINDS;
use crate::edit::{self, Splice};
use crate::fuzzy::fuzzy_match;
use crate::markdown::CalloutKind;

/// B5's two groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Text,
    Blocks,
}

/// What the menu inserts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Heading,
    BulletedList,
    NumberedList,
    TaskList,
    Quote,
    Table,
    /// `None`: "Callout", a Note with the Callout Type picker open (ED-15).
    /// `Some`: a type the filter offers ("Warning Callout"), inserted with
    /// no picker.
    Callout(Option<CalloutKind>),
    CodeBlock,
    Divider,
    /// "Image…": a file chooser, then the file is attached (ED-18).
    Image,
}

/// The menu with nothing typed, in B5's order.
pub const ITEMS: [Item; 10] = [
    Item::Heading,
    Item::BulletedList,
    Item::NumberedList,
    Item::TaskList,
    Item::Quote,
    Item::Table,
    Item::Callout(None),
    Item::CodeBlock,
    Item::Divider,
    Item::Image,
];

/// A simple block's text (lines joined with `"\n"`) and where the cursor
/// goes in it: (line in the block, byte column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub text: &'static str,
    pub cursor: (usize, usize),
}

impl Item {
    pub fn group(self) -> Group {
        match self {
            Item::Heading
            | Item::BulletedList
            | Item::NumberedList
            | Item::TaskList
            | Item::Quote => Group::Text,
            _ => Group::Blocks,
        }
    }

    /// The Markdown shortcut shown on the right (B5); empty for the items
    /// that have none.
    pub fn shortcut(self) -> &'static str {
        match self {
            Item::Heading => "#",
            Item::BulletedList => "-",
            Item::NumberedList => "1.",
            Item::TaskList => "[ ]",
            Item::Quote => ">",
            Item::CodeBlock => "```",
            Item::Divider => "---",
            Item::Table | Item::Callout(_) | Item::Image => "",
        }
    }

    /// The text a simple item inserts. `None` for a table, a callout and
    /// an image, which their own helpers insert.
    ///
    /// - A heading, list, task or quote: its marker, the cursor after it.
    /// - A code block: an opening and a closing fence, the cursor on the
    ///   info string, so a language can be typed and Enter goes on to the
    ///   body (Enter in a code block is a plain line break, ED-17).
    /// - A divider: `---` and a line after it with the cursor, so typing
    ///   goes on below the rule rather than onto it.
    pub fn block(self) -> Option<Block> {
        let (text, cursor) = match self {
            Item::Heading => ("## ", (0, 3)),
            Item::BulletedList => ("- ", (0, 2)),
            Item::NumberedList => ("1. ", (0, 3)),
            Item::TaskList => ("- [ ] ", (0, 6)),
            Item::Quote => ("> ", (0, 2)),
            Item::CodeBlock => ("```\n```", (0, 3)),
            Item::Divider => ("---\n", (1, 0)),
            Item::Table | Item::Callout(_) | Item::Image => return None,
        };
        Some(Block { text, cursor })
    }
}

/// An item that matches what is typed, with the characters of its label
/// that matched (indices into `label.chars()`, for highlighting).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub item: Item,
    pub positions: Vec<usize>,
}

/// The menu for a query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filtered {
    /// In the menu's order, the callout types after Callout.
    pub hits: Vec<Hit>,
    /// The best match, which the menu selects: the highest score, the first
    /// on a tie. `None` when nothing matches.
    pub best: Option<usize>,
}

/// The items matching `query` (what is typed after the `/`). `label` is an
/// item's label as the menu shows it, `type_name` a callout type's name
/// ("Warning"), both in the user's language. An empty query lists every
/// item. A callout type is offered only when its own name matches, so
/// `/call` doesn't list all four.
pub fn filter(
    query: &str,
    label: impl Fn(Item) -> String,
    type_name: impl Fn(CalloutKind) -> String,
) -> Filtered {
    let query = query.trim();
    if query.is_empty() {
        return Filtered {
            hits: ITEMS
                .iter()
                .map(|&item| Hit {
                    item,
                    positions: Vec::new(),
                })
                .collect(),
            best: Some(0),
        };
    }
    let mut scored: Vec<(Hit, i32)> = Vec::new();
    for item in ITEMS {
        if let Some(m) = fuzzy_match(query, &label(item)) {
            scored.push((
                Hit {
                    item,
                    positions: m.positions,
                },
                m.score,
            ));
        }
        if item != Item::Callout(None) {
            continue;
        }
        for kind in KINDS {
            let Some(own) = fuzzy_match(query, &type_name(kind)) else {
                continue;
            };
            let item = Item::Callout(Some(kind));
            // The label holds the name, so it matches too; if a translation
            // doesn't, the row shows unhighlighted.
            let (positions, score) = fuzzy_match(query, &label(item))
                .map_or((Vec::new(), own.score), |m| (m.positions, m.score));
            scored.push((Hit { item, positions }, score));
        }
    }
    let mut best: Option<(usize, i32)> = None;
    for (i, (_, score)) in scored.iter().enumerate() {
        if best.is_none_or(|(_, s)| *score > s) {
            best = Some((i, *score));
        }
    }
    Filtered {
        hits: scored.into_iter().map(|(h, _)| h).collect(),
        best: best.map(|(i, _)| i),
    }
}

/// A simple block placed at the cursor's line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inserted {
    /// On the cursor's line (`edit::place_block`).
    pub splice: Splice,
    /// Where the cursor goes: (lines below the cursor's line, byte column).
    pub cursor: (usize, usize),
}

/// Put `block` at the cursor's line `line`, with `prev` and `next` the
/// lines around it (`None` at the note's start or end), as
/// `edit::place_block` places blocks: in place of a blank line or on a new
/// line after a line with text, a blank line between it and text before
/// and after, and a divider at the very top of the note after a blank line
/// (or it would open front matter). Line breaks are `"\n"`; the editor
/// converts them to the note's (FILE-01).
pub fn place(block: Block, prev: Option<&str>, line: &str, next: Option<&str>) -> Inserted {
    let placed = edit::place_block(prev, line, next, block.text);
    let down = placed.splice.text[..placed.block_at].matches('\n').count();
    Inserted {
        splice: placed.splice,
        cursor: (down + block.cursor.0, block.cursor.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(item: Item) -> String {
        match item {
            Item::Heading => "Heading".into(),
            Item::BulletedList => "Bulleted List".into(),
            Item::NumberedList => "Numbered List".into(),
            Item::TaskList => "Task List".into(),
            Item::Quote => "Quote".into(),
            Item::Table => "Table".into(),
            Item::Callout(None) => "Callout".into(),
            Item::Callout(Some(k)) => format!("{} Callout", type_name(k)),
            Item::CodeBlock => "Code Block".into(),
            Item::Divider => "Divider".into(),
            Item::Image => "Image…".into(),
        }
    }

    fn type_name(kind: CalloutKind) -> String {
        match kind {
            CalloutKind::Note => "Note",
            CalloutKind::Tip => "Tip",
            CalloutKind::Warning => "Warning",
            CalloutKind::Danger => "Danger",
        }
        .into()
    }

    fn items(query: &str) -> (Vec<Item>, Option<Item>) {
        let f = filter(query, label, type_name);
        let best = f.best.map(|b| f.hits[b].item);
        (f.hits.into_iter().map(|h| h.item).collect(), best)
    }

    /// The note after placing `item`'s block at `line` of `note`, and the
    /// cursor as (line, column).
    fn placed(note: &str, line: usize, item: Item) -> (String, (usize, usize)) {
        let lines: Vec<&str> = note.split('\n').collect();
        let p = place(
            item.block().unwrap(),
            line.checked_sub(1).map(|l| lines[l]),
            lines[line],
            lines.get(line + 1).copied(),
        );
        let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        out[line].replace_range(p.splice.range.clone(), &p.splice.text);
        (out.join("\n"), (line + p.cursor.0, p.cursor.1))
    }

    #[test]
    fn nothing_typed_lists_every_item_in_b5s_order_and_groups() {
        let (all, best) = items("");
        assert_eq!(all, ITEMS.to_vec());
        assert_eq!(best, Some(Item::Heading));
        assert_eq!(items("  ").0.len(), 10);
        let groups: Vec<Group> = ITEMS.iter().map(|i| i.group()).collect();
        assert_eq!(groups[..5], [Group::Text; 5]);
        assert_eq!(groups[5..], [Group::Blocks; 5]);
        let shortcuts: Vec<&str> = ITEMS.iter().map(|i| i.shortcut()).collect();
        assert_eq!(
            shortcuts,
            ["#", "-", "1.", "[ ]", ">", "", "", "```", "---", ""]
        );
    }

    #[test]
    fn the_filter_is_fuzzy_and_selects_the_best_match() {
        assert_eq!(items("code").1, Some(Item::CodeBlock));
        assert_eq!(items("div").0, vec![Item::Divider]);
        assert_eq!(items("img").1, Some(Item::Image));
        // Several match; they keep the menu's order, the best selected.
        let (hits, best) = items("list");
        assert_eq!(
            hits,
            vec![Item::BulletedList, Item::NumberedList, Item::TaskList]
        );
        assert_eq!(best, Some(Item::BulletedList));
        assert_eq!(items("task").1, Some(Item::TaskList));
        // Case and spaces don't matter.
        assert_eq!(items("Code B").1, Some(Item::CodeBlock));
        // Nothing matches: nothing to choose.
        assert_eq!(items("zzz"), (vec![], None));
    }

    #[test]
    fn a_callout_types_name_offers_that_type() {
        // ED-13: `/warn` offers Warning Callout.
        let (hits, best) = items("warn");
        assert_eq!(hits, vec![Item::Callout(Some(CalloutKind::Warning))]);
        assert_eq!(best, Some(Item::Callout(Some(CalloutKind::Warning))));
        let f = filter("warn", label, type_name);
        assert_eq!(f.hits[0].positions, vec![0, 1, 2, 3]);
        assert_eq!(
            items("danger").1,
            Some(Item::Callout(Some(CalloutKind::Danger)))
        );
        // After Callout, in B7's order.
        let (hits, _) = items("tip");
        assert_eq!(hits, vec![Item::Callout(Some(CalloutKind::Tip))]);
        // "Callout" alone lists Callout, not the four types.
        assert_eq!(items("call").0, vec![Item::Callout(None)]);
        assert_eq!(items("callout").1, Some(Item::Callout(None)));
    }

    #[test]
    fn simple_blocks_and_where_the_cursor_goes() {
        let text = |i: Item| i.block().map(|b| (b.text, b.cursor));
        assert_eq!(text(Item::Heading), Some(("## ", (0, 3))));
        assert_eq!(text(Item::BulletedList), Some(("- ", (0, 2))));
        assert_eq!(text(Item::NumberedList), Some(("1. ", (0, 3))));
        assert_eq!(text(Item::TaskList), Some(("- [ ] ", (0, 6))));
        assert_eq!(text(Item::Quote), Some(("> ", (0, 2))));
        // The cursor on the info string.
        assert_eq!(text(Item::CodeBlock), Some(("```\n```", (0, 3))));
        assert_eq!(text(Item::Divider), Some(("---\n", (1, 0))));
        assert_eq!(text(Item::Table), None);
        assert_eq!(text(Item::Callout(None)), None);
        assert_eq!(text(Item::Image), None);
    }

    #[test]
    fn blocks_get_blank_lines_where_needed() {
        // On a blank line between paragraphs: blank lines both sides.
        assert_eq!(
            placed("a\n\nb", 1, Item::Heading),
            ("a\n\n## \n\nb".into(), (2, 3))
        );
        // On a line with text: on a new line after it.
        assert_eq!(
            placed("a\nb", 0, Item::BulletedList),
            ("a\n\n- \n\nb".into(), (2, 2))
        );
        // At the end of the note, nothing after.
        assert_eq!(placed("a\n", 1, Item::Quote), ("a\n\n> ".into(), (2, 2)));
        // A blank line already there is kept, not doubled.
        assert_eq!(
            placed("a\n\n\n\nb", 2, Item::TaskList),
            ("a\n\n- [ ] \n\nb".into(), (2, 6))
        );
        // A code block: the cursor on its info string.
        assert_eq!(
            placed("a\n", 1, Item::CodeBlock),
            ("a\n\n```\n```".into(), (2, 3))
        );
    }

    #[test]
    fn a_divider_is_never_read_as_a_heading_underline_or_front_matter() {
        // Under a paragraph: a blank line first, or `a` / `---` would be a
        // setext heading. The cursor goes on the line after the rule.
        assert_eq!(
            placed("a\n", 1, Item::Divider),
            ("a\n\n---\n".into(), (3, 0))
        );
        // After a line with text.
        assert_eq!(
            placed("a\nb", 0, Item::Divider),
            ("a\n\n---\n\n\nb".into(), (3, 0))
        );
        // At the very top of the note: a blank line first, or it would
        // open front matter.
        assert_eq!(placed("", 0, Item::Divider), ("\n---\n".into(), (2, 0)));
        assert_eq!(
            placed("\nb", 0, Item::Divider),
            ("\n---\n\n\nb".into(), (2, 0))
        );
        // Other blocks can start the note.
        assert_eq!(placed("", 0, Item::Heading), ("## ".into(), (0, 3)));
    }
}
````

Register it in `crates/burrow-core/src/lib.rs` and share the image
extensions in `crates/burrow-core/src/vault/mod.rs`:

```diff
diff --git a/crates/burrow-core/src/lib.rs b/crates/burrow-core/src/lib.rs
index 9f9839b..1c611d1 100644
--- a/crates/burrow-core/src/lib.rs
+++ b/crates/burrow-core/src/lib.rs
@@ -10,6 +10,7 @@ pub mod fs;
 pub mod fuzzy;
 pub mod history;
 pub mod index;
+pub mod insert;
 pub mod links;
 pub mod markdown;
 pub mod search;
diff --git a/crates/burrow-core/src/vault/mod.rs b/crates/burrow-core/src/vault/mod.rs
index b2c3c02..b758607 100644
--- a/crates/burrow-core/src/vault/mod.rs
+++ b/crates/burrow-core/src/vault/mod.rs
@@ -57,9 +57,13 @@ pub fn is_note_path(p: &Path) -> bool {
     has_extension(p, |e| e.eq_ignore_ascii_case("md"))
 }
 
+/// The extensions an image file has (ED-11, ED-18), lower-case.
+pub const IMAGE_EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp"];
+
 pub fn is_image_path(p: &Path) -> bool {
-    const EXTS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "bmp"];
-    has_extension(p, |e| EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
+    has_extension(p, |e| {
+        IMAGE_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x))
+    })
 }
 
 /// The whole vault, sorted.
```

Run: `cargo test -p burrow-core --lib insert`
Expected: the six tests in `insert::tests` pass.

- [ ] **Step 2: Editor: the helpers the menu uses, and Image…'s block placement**

`line_kind`, `LineKind` and `latin_key` (writing) and `attach_files_at`
(attach) become `pub(super)`; `Spot` gains `block`, which `insert_links`
places with `edit::place_block`; the picker's list is reachable for the
view's `Controls` relation:

```diff
diff --git a/crates/burrow/src/editor/attach.rs b/crates/burrow/src/editor/attach.rs
index 7c30f7a..5e8a4e4 100644
--- a/crates/burrow/src/editor/attach.rs
+++ b/crates/burrow/src/editor/attach.rs
@@ -87,6 +87,11 @@ impl Pending {
 pub(super) struct Spot {
     pub(super) start: gtk::TextMark,
     pub(super) end: gtk::TextMark,
+    /// The insert menu's Image… (ED-13, §20): the links are a block, placed
+    /// as the menu places every block (`edit::place_block`: in place of a
+    /// blank line or on a new line after a line with text, blank lines
+    /// around them), whatever their type. Drops and pastes leave it false.
+    pub(super) block: bool,
 }
 
 /// The name a file is called in messages.
@@ -126,7 +131,8 @@ impl LiveEditor {
     /// ED-18: attach `files` at the cursor, as a drop there would: files
     /// outside the vault are copied into the attachments folder, files
     /// inside it are linked in place, one link per line, as one undo step.
-    /// The insert menu's Image… (ED-13) calls this with the chosen file.
+    /// The insert menu's Image… (ED-13) does the same in place of its
+    /// `/query` (`attach_files_at`).
     pub fn attach_files(&self, files: &[gio::File]) {
         let spot = self.inner.cursor_spot(false);
         self.inner.attach_files_at(files, spot);
@@ -156,6 +162,7 @@ impl Inner {
         Spot {
             start: self.buffer.create_mark(None, &it, true),
             end: self.buffer.create_mark(None, &it, false),
+            block: false,
         }
     }
 
@@ -172,6 +179,7 @@ impl Inner {
         Spot {
             start: b.create_mark(None, &s, true),
             end: b.create_mark(None, &e, false),
+            block: false,
         }
     }
 
@@ -297,7 +305,7 @@ impl Inner {
     /// Attach `files` at `spot` (ED-18, §20): outside the vault, copied into
     /// the attachments folder under a Windows-safe name; inside, linked in
     /// place. A URI that isn't a local file goes in as text.
-    fn attach_files_at(&self, files: &[gio::File], spot: Spot) {
+    pub(super) fn attach_files_at(&self, files: &[gio::File], spot: Spot) {
         if files.is_empty() || !self.view.is_editable() {
             self.drop_spot(&spot);
             return;
@@ -401,8 +409,9 @@ impl Inner {
     }
 
     /// Put `links` at `spot` (`attach::insertion`: at the point when
-    /// `inline`, else on lines of their own), as one undo step, and the
-    /// cursor after them.
+    /// `inline`, else on lines of their own; for the insert menu's block
+    /// spot, `edit::place_block`), as one undo step, and the cursor after
+    /// them.
     fn insert_links(&self, spot: &Spot, links: &[String], inline: bool) {
         let b = &self.buffer;
         b.begin_user_action();
@@ -428,14 +437,49 @@ impl Inner {
         let line = line_text(at.line);
         let prev = (at.line > 0).then(|| line_text(at.line - 1));
         // "\n": the insert handler converts it to the note's ending (FILE-01).
-        let (col, text) = attach::insertion(
-            prev.as_deref(),
-            &line,
-            at.col.max(0) as usize,
-            links,
-            "\n",
-            inline,
-        );
+        let (col, text) = if spot.block {
+            let next = (at.line + 1 < b.line_count()).then(|| line_text(at.line + 1));
+            let placed = burrow_core::edit::place_block(
+                prev.as_deref(),
+                &line,
+                next.as_deref(),
+                &links.join("\n"),
+            );
+            // A blank line is replaced: its spaces go first.
+            let mut s = self.iter(Pos::new(at.line, placed.splice.range.start as i32));
+            let mut e = self.iter(Pos::new(at.line, placed.splice.range.end as i32));
+            if s != e {
+                b.delete(&mut s, &mut e);
+            }
+            // The cursor goes after the links, before the blank line after.
+            let text = placed.splice.text;
+            let end = text.trim_end_matches('\n').len();
+            let (links_part, rest) = text.split_at(end);
+            // Marks, because the line-ending handler re-inserts converted
+            // text (FILE-01): `end` follows the text in, `cursor` stays
+            // before what goes in after it.
+            let it = self.iter(Pos::new(at.line, placed.splice.range.start as i32));
+            let end = b.create_mark(None, &it, false);
+            b.insert(&mut b.iter_at_mark(&end), links_part);
+            let cursor = b.create_mark(None, &b.iter_at_mark(&end), true);
+            b.insert(&mut b.iter_at_mark(&end), rest);
+            b.end_user_action();
+            b.place_cursor(&b.iter_at_mark(&cursor));
+            b.delete_mark(&cursor);
+            b.delete_mark(&end);
+            self.view.scroll_mark_onscreen(&b.get_insert());
+            self.view.grab_focus();
+            return;
+        } else {
+            attach::insertion(
+                prev.as_deref(),
+                &line,
+                at.col.max(0) as usize,
+                links,
+                "\n",
+                inline,
+            )
+        };
         let mut it = self.iter(Pos::new(at.line, col as i32));
         let after = b.create_mark(None, &it, false);
         b.insert(&mut it, &text);
diff --git a/crates/burrow/src/editor/callout.rs b/crates/burrow/src/editor/callout.rs
index 0e244b3..5095de5 100644
--- a/crates/burrow/src/editor/callout.rs
+++ b/crates/burrow/src/editor/callout.rs
@@ -360,6 +360,12 @@ impl Inner {
         }
     }
 
+    /// The picker's list (the view's `Controls` relation names it with the
+    /// link popup's and the insert menu's, ED-23).
+    pub(super) fn callout_list(&self) -> &gtk::ListBox {
+        &self.callouts.list
+    }
+
     /// Focus left the view, or the note is going: the picker closes,
     /// changing nothing.
     pub(super) fn close_callout_picker(&self) {
diff --git a/crates/burrow/src/editor/writing.rs b/crates/burrow/src/editor/writing.rs
index 61d2b08..a38be97 100644
--- a/crates/burrow/src/editor/writing.rs
+++ b/crates/burrow/src/editor/writing.rs
@@ -31,11 +31,11 @@ const LIST_WINDOW: i32 = 400;
 /// What the parser says about a line (ED-17: the text alone can't tell a
 /// list item from a `- - -` rule or a line in a code block).
 #[derive(Default)]
-struct LineKind {
+pub(super) struct LineKind {
     /// In a code block or the front matter: Enter and Tab are plain.
-    plain: bool,
+    pub(super) plain: bool,
     /// In a table (ED-14).
-    table: bool,
+    pub(super) table: bool,
     /// In a quote or callout.
     quote: bool,
     /// The columns where list items' markers start (bullets, numbers and
@@ -59,7 +59,7 @@ impl Inner {
 
     /// What the model says about `line`. Re-parses first if an edit is
     /// waiting for one, so the model is the text's (docs/editor-notes.md).
-    fn line_kind(&self, line: i32) -> LineKind {
+    pub(super) fn line_kind(&self, line: i32) -> LineKind {
         self.reparse_if_stale();
         let st = self.state.borrow();
         let m = &st.model;
@@ -237,7 +237,7 @@ impl Inner {
     /// The key a formatting shortcut means: on a layout whose letters
     /// aren't Latin (Cyrillic, Greek…), the key in the same place on the
     /// first layout, as GTK's own accelerators fall back to (ED-17).
-    fn latin_key(&self, key: gdk::Key, code: u32) -> gdk::Key {
+    pub(super) fn latin_key(&self, key: gdk::Key, code: u32) -> gdk::Key {
         if code == 0 || key.to_unicode().is_none_or(|c| c.is_ascii()) {
             return key;
         }
```

- [ ] **Step 3: Editor: the menu**

Create `crates/burrow/src/editor/insert_menu.rs`:

```rust
//! The insert menu (spec ED-13, board B5): the editor's side. The items,
//! the filter and the blocks' text are `burrow_core::insert`.
//!
//! - **Opening:** `/` typed on a blank line (outside code, a table and the
//!   front matter) opens it under the `/`, and what is typed after the `/`
//!   filters it. Ctrl+/ (over GtkTextView's `select-all`, §14) and the main
//!   menu's Insert… open it at the cursor, with nothing to filter: the
//!   block goes in place of a blank line, or on a new line after a line
//!   with text. In a code block, a table or the front matter they open
//!   nothing (an error bell): a block can't go there.
//! - **Keys:** the editor keeps the focus. While the menu shows, Up and
//!   Down (wrapping), Enter and Esc go to it from the editor's
//!   capture-phase key controller (`Inner::editor_key`), first among its
//!   keys. After a `/`, typing and Backspace edit the `/query` as text,
//!   and the menu follows it; it closes when the `/` goes, or the cursor
//!   leaves the `/query`. Opened from Ctrl+/ or Insert…, any other key
//!   closes it and goes on, as the Callout Type picker does.
//! - **Choosing** replaces the `/query` with the block, as one undo step
//!   (the table, callout and image helpers' own edits included). Esc, a
//!   click elsewhere, focus leaving and a load close it, changing nothing
//!   (FILE-03). With nothing matching it shows "No matches": Enter then
//!   closes it and makes a line break as usual.
//! - **Image…** opens a file chooser (images first, all files as a second
//!   filter, §20) and attaches the chosen files as ED-18 does (copied in
//!   from outside the vault, linked in place inside it). The links are a
//!   block like the menu's others (§20): they replace the `/query`, placed
//!   with ED-13's blank lines. Cancelled, the text stays as it was.

use super::attach::Spot;
use super::callout::kind_label;
use super::complete::highlight;
use super::view::callout_icon;
use super::{Inner, LiveEditor, to_pos};
use crate::i18n::{gettext, gettext_f};
use burrow_core::callout::KINDS;
use burrow_core::insert::{self, Group, Item};
use burrow_core::markdown::Pos;
use relm4::gtk::{self, gdk, gio, glib, prelude::*};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::view;
use std::cell::{Cell, RefCell};

/// An open menu.
struct Session {
    /// Opened by a typed `/`: a mark just before it. Left gravity, so the
    /// `/` typed at it goes after it. `None`: opened by Ctrl+/ or Insert….
    slash: Option<gtk::TextMark>,
    /// The `/` hasn't reached the text yet (an input method can commit it
    /// after the key is handled).
    waiting: bool,
    /// What the rows were made for (`None`: not made yet).
    query: Option<String>,
}

pub(super) struct InsertMenu {
    popover: gtk::Popover,
    scroller: gtk::ScrolledWindow,
    list: gtk::ListBox,
    /// "Type to filter": only after a `/`.
    filter_hint: gtk::Box,
    session: RefCell<Option<Session>>,
    /// Every row the menu can show, made once: B5's ten items, with the
    /// four callout types after Callout. A query shows, hides and
    /// re-highlights them.
    rows: Vec<MenuRow>,
    /// "No matches", shown while nothing matches.
    none: gtk::ListBoxRow,
    /// The rows on show, as indices into `rows`, in order. Empty while "No
    /// matches" shows.
    shown: RefCell<Vec<usize>>,
    /// An idle update is queued.
    pending: Cell<bool>,
    /// Tests: what the next Image… gets instead of a file chooser.
    picks: RefCell<Option<Vec<gio::File>>>,
}

/// An item's label in the menu.
pub(super) fn item_label(item: Item) -> String {
    match item {
        // Translators: insert menu items (board B5).
        Item::Heading => gettext("Heading"),
        Item::BulletedList => gettext("Bulleted List"),
        Item::NumberedList => gettext("Numbered List"),
        Item::TaskList => gettext("Task List"),
        Item::Quote => gettext("Quote"),
        Item::Table => gettext("Table"),
        Item::Callout(None) => gettext("Callout"),
        // Translators: an insert menu item offered when a callout type's
        // name is typed after "/"; {type} is the type ("Warning Callout").
        Item::Callout(Some(k)) => gettext_f("{type} Callout", &[("type", &kind_label(k))]),
        Item::CodeBlock => gettext("Code Block"),
        Item::Divider => gettext("Divider"),
        Item::Image => gettext("Image…"),
    }
}

/// An item's icon (B5). Burrow's own where Adwaita has none.
fn item_icon(item: Item) -> &'static str {
    match item {
        Item::Heading => "burrow-insert-heading-symbolic",
        Item::BulletedList => "view-list-bullet-symbolic",
        Item::NumberedList => "view-list-ordered-symbolic",
        Item::TaskList => "checkbox-checked-symbolic",
        Item::Quote => "burrow-insert-quote-symbolic",
        Item::Table => "burrow-insert-table-symbolic",
        // B5's triangle for Callout; a type offered by the filter has the
        // editor's icon for it, in its colour (ED-07).
        Item::Callout(None) => "dialog-warning-symbolic",
        Item::Callout(Some(k)) => callout_icon(k),
        Item::CodeBlock => "burrow-insert-code-symbolic",
        Item::Divider => "burrow-insert-divider-symbolic",
        Item::Image => "image-x-generic-symbolic",
    }
}

fn group_name(group: Group) -> &'static str {
    match group {
        Group::Text => "text",
        Group::Blocks => "blocks",
    }
}

/// B5's menu: the rows (made per query) and the key hints.
fn menu() -> (gtk::Popover, gtk::ScrolledWindow, gtk::ListBox, gtk::Box) {
    view! {
        popover = gtk::Popover {
            // The editor keeps the focus and the keys; the menu only shows
            // (ED-13, as the link popup, ED-16).
            set_autohide: false,
            set_focusable: false,
            set_position: gtk::PositionType::Bottom,
            set_halign: gtk::Align::Start,
            set_offset: (-12, 4),
            add_css_class: "insert-menu",

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_width_request: 286,

                #[name = "scroller"]
                gtk::ScrolledWindow {
                    set_hscrollbar_policy: gtk::PolicyType::Never,
                    set_propagate_natural_height: true,
                    set_max_content_height: 440,

                    #[name = "list"]
                    gtk::ListBox {
                        set_selection_mode: gtk::SelectionMode::Browse,
                        set_focusable: false,
                        add_css_class: "navigation-sidebar",
                        update_property: &[gtk::accessible::Property::Label(&gettext("Insert"))],
                    },
                },

                gtk::Box {
                    add_css_class: "complete-hints",
                    set_spacing: 12,

                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: "↑↓",
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Choose"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Enter"),
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Insert"),
                            add_css_class: "dim-label",
                        },
                    },
                    #[name = "filter_hint"]
                    gtk::Box {
                        gtk::Label {
                            set_label: &gettext("Type to filter"),
                            add_css_class: "dim-label",
                        },
                    },
                },
            }
        }
    }
    // A group's caption heads its first row; a rule goes above the second
    // group's (B5).
    list.set_header_func(|row, before| {
        // Item rows are named by group; "No matches" has GTK's default
        // name, and no caption.
        let group = row.widget_name();
        let grouped = group == group_name(Group::Text) || group == group_name(Group::Blocks);
        let same = before.is_some_and(|b| b.widget_name() == group);
        if !grouped || same {
            row.set_header(None::<&gtk::Widget>);
            return;
        }
        let caption = if group == group_name(Group::Text) {
            // Translators: the insert menu's group captions (board B5): the
            // text blocks (heading, lists, quote), then the other blocks.
            gettext("Text")
        } else {
            gettext("Blocks")
        };
        view! {
            header = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                add_css_class: "insert-group",

                gtk::Separator {
                    set_visible: before.is_some(),
                },
                gtk::Label {
                    set_label: &caption,
                    set_xalign: 0.0,
                    add_css_class: "caption-heading",
                    add_css_class: "dim-label",
                },
            }
        }
        row.set_header(Some(&header));
    });
    (popover, scroller, list, filter_hint)
}

/// One of the menu's rows, and its label (re-highlighted per query).
struct MenuRow {
    item: Item,
    row: gtk::ListBoxRow,
    label: gtk::Label,
}

/// Every item the menu can show, in its order: the callout types the
/// filter offers come after Callout (`insert::filter`).
fn all_items() -> Vec<Item> {
    let mut items = Vec::with_capacity(insert::ITEMS.len() + KINDS.len());
    for item in insert::ITEMS {
        items.push(item);
        if item == Item::Callout(None) {
            items.extend(KINDS.iter().map(|k| Item::Callout(Some(*k))));
        }
    }
    items
}

/// An item's row: its icon, its label and its Markdown shortcut.
fn row(item: Item) -> MenuRow {
    let label = item_label(item);
    let shortcut = item.shortcut();
    view! {
        row = gtk::ListBoxRow {
            set_focusable: false,
            set_widget_name: group_name(item.group()),

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 12,

                #[name = "icon"]
                gtk::Image {
                    set_icon_name: Some(item_icon(item)),
                },
                #[name = "text"]
                gtk::Label {
                    set_label: &label,
                    set_xalign: 0.0,
                    set_hexpand: true,
                },
                gtk::Label {
                    set_label: shortcut,
                    set_visible: !shortcut.is_empty(),
                    add_css_class: "dim-label",
                    add_css_class: "shortcut",
                },
            },
        }
    }
    if let Item::Callout(Some(k)) = item {
        icon.add_css_class(&format!("callout-{}", k.name()));
    }
    row.update_property(&[gtk::accessible::Property::Label(&label)]);
    MenuRow {
        item,
        row,
        label: text,
    }
}

/// The row that says nothing matches what is typed: it can't be chosen.
fn no_matches() -> gtk::ListBoxRow {
    view! {
        row = gtk::ListBoxRow {
            set_focusable: false,
            set_activatable: false,
            set_selectable: false,
            set_visible: false,

            #[wrap(Some)]
            set_child = &gtk::Label {
                set_label: &gettext("No matches"),
                set_xalign: 0.0,
                add_css_class: "dim-label",
            },
        }
    }
    row
}

/// A key that only modifies others: it leaves the menu open.
fn is_modifier(key: gdk::Key) -> bool {
    use gdk::Key as K;
    matches!(
        key,
        K::Shift_L
            | K::Shift_R
            | K::Control_L
            | K::Control_R
            | K::Alt_L
            | K::Alt_R
            | K::Meta_L
            | K::Meta_R
            | K::Super_L
            | K::Super_R
            | K::ISO_Level3_Shift
            | K::Caps_Lock
            | K::Num_Lock
    )
}

impl InsertMenu {
    /// The menu is parented to `view`, as the link popup is.
    pub(super) fn new(view: &gtk::TextView) -> Self {
        let (popover, scroller, list, filter_hint) = menu();
        popover.set_parent(view);
        let rows: Vec<MenuRow> = all_items().into_iter().map(row).collect();
        for r in &rows {
            list.append(&r.row);
        }
        let none = no_matches();
        list.append(&none);
        Self {
            popover,
            scroller,
            list,
            filter_hint,
            session: RefCell::new(None),
            rows,
            none,
            shown: RefCell::default(),
            pending: Cell::new(false),
            picks: RefCell::new(None),
        }
    }

    /// Before the view goes: a popover left parented to it would warn.
    pub(super) fn dispose(&self) {
        self.close();
        self.popover.unparent();
    }

    fn is_open(&self) -> bool {
        self.session.borrow().is_some()
    }

    /// Close without a choice: nothing changes.
    fn close(&self) {
        let s = self.session.borrow_mut().take();
        if let Some(m) = s.and_then(|s| s.slash)
            && !m.is_deleted()
            && let Some(b) = m.buffer()
        {
            b.delete_mark(&m);
        }
        self.popover.popdown();
    }

    /// Where `row` is among the rows on show.
    fn position(&self, row: &gtk::ListBoxRow) -> Option<usize> {
        let r = self.rows.iter().position(|r| &r.row == row)?;
        self.shown.borrow().iter().position(|s| *s == r)
    }

    /// The item of the row `at` on show.
    fn item(&self, at: usize) -> Option<Item> {
        self.shown.borrow().get(at).map(|r| self.rows[*r].item)
    }

    /// The selected row's place among the rows on show, if one can be
    /// chosen.
    fn selected(&self) -> Option<usize> {
        self.position(&self.list.selected_row()?)
    }

    /// Select the row `at` on show, and scroll the list to it.
    fn select(&self, at: usize) {
        let Some(r) = self.shown.borrow().get(at).copied() else {
            return;
        };
        let row = &self.rows[r].row;
        self.list.select_row(Some(row));
        // The focus stays in the editor, so the list doesn't scroll to the
        // row by itself.
        if let Some(b) = row.compute_bounds(&self.list) {
            let adj = self.scroller.vadjustment();
            // A group's caption above its first row shows with it.
            let top = if at == 0 { 0.0 } else { b.y() as f64 };
            adj.clamp_page(top, (b.y() + b.height()) as f64);
        }
    }

    /// Show the items matching `query`, the best one selected. The rows
    /// are made once; a query shows, hides and re-highlights them.
    fn fill(&self, query: &str) {
        let f = insert::filter(query, item_label, kind_label);
        let mut shown = Vec::with_capacity(f.hits.len());
        for (k, r) in self.rows.iter().enumerate() {
            let hit = f.hits.iter().find(|h| h.item == r.item);
            r.row.set_visible(hit.is_some());
            if let Some(h) = hit {
                let text = r.label.label();
                r.label
                    .set_attributes(Some(&highlight(&text, &h.positions)));
                shown.push(k);
            }
        }
        let none = shown.is_empty();
        if none && !self.none.is_visible() {
            self.popover.announce(
                &gettext("No matches"),
                gtk::AccessibleAnnouncementPriority::Medium,
            );
        }
        self.none.set_visible(none);
        *self.shown.borrow_mut() = shown;
        self.list.unselect_all();
        // Captions and the rule head the first row on show of each group.
        self.list.invalidate_headers();
        self.scroller.vadjustment().set_value(0.0);
        if let Some(best) = f.best {
            self.select(best);
        }
    }

    /// Move the selection by `by` rows, wrapping.
    fn step(&self, by: i32) {
        let n = self.shown.borrow().len() as i32;
        if n == 0 {
            return;
        }
        let at = self.selected().map_or(0, |a| a as i32);
        self.select((at + by).rem_euclid(n) as usize);
    }
}

impl Inner {
    /// Wire the menu to this editor: row clicks, the announcement of the
    /// selection, and following the text. Called once, after the editor is
    /// in its `Rc`, after the link popup and the picker are installed.
    pub(super) fn install_insert_menu(self: &std::rc::Rc<Self>) {
        let w = std::rc::Rc::downgrade(self);
        self.insert_menu.list.connect_row_activated(move |_, row| {
            if let Some(i) = w.upgrade()
                && let Some(at) = i.insert_menu.position(row)
            {
                i.choose_insert(at);
            }
        });
        // The focus stays in the editor, so the selection is announced.
        let w = std::rc::Rc::downgrade(self);
        self.insert_menu.list.connect_row_selected(move |_, row| {
            if let (Some(i), Some(row)) = (w.upgrade(), row) {
                let m = &i.insert_menu;
                if let Some(item) = m.position(row).and_then(|at| m.item(at)) {
                    i.insert_menu.popover.announce(
                        &item_label(item),
                        gtk::AccessibleAnnouncementPriority::Medium,
                    );
                }
            }
        });
        // Accessibility (ED-23): the view says which lists it controls (the
        // link popup's and the picker's set this first, so all three are
        // named here), and that one is open while the menu shows.
        self.view
            .update_relation(&[gtk::accessible::Relation::Controls(&[
                self.complete_list().upcast_ref(),
                self.callout_list().upcast_ref(),
                self.insert_menu.list.upcast_ref(),
            ])]);
        let w = self.view.downgrade();
        self.insert_menu.popover.connect_map(move |_| {
            if let Some(v) = w.upgrade() {
                v.update_state(&[gtk::accessible::State::Expanded(Some(true))]);
            }
        });
        let w = self.view.downgrade();
        self.insert_menu.popover.connect_unmap(move |_| {
            if let Some(v) = w.upgrade() {
                v.update_state(&[gtk::accessible::State::Expanded(Some(false))]);
            }
        });
        // The menu follows the `/query` as it is typed; opened from Ctrl+/
        // or Insert…, an edit or a cursor move closes it.
        let w = std::rc::Rc::downgrade(self);
        self.buffer.connect_changed(move |_| {
            if let Some(i) = w.upgrade() {
                i.insert_menu_moved();
            }
        });
        let w = std::rc::Rc::downgrade(self);
        self.buffer
            .connect_notify_local(Some("cursor-position"), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.insert_menu_moved();
                }
            });
    }

    fn insert_menu_moved(&self) {
        let m = &self.insert_menu;
        let slash = match m.session.borrow().as_ref() {
            None => return,
            Some(s) => s.slash.is_some(),
        };
        if slash {
            self.schedule_insert_menu();
        } else {
            m.close();
        }
    }

    /// Focus left the view, or the note is going: the menu closes,
    /// changing nothing.
    pub(super) fn close_insert_menu(&self) {
        self.insert_menu.close();
    }

    /// Update the menu once the edit that asked for it has settled: after
    /// the re-parse and GTK's line validation (§6.1 G9).
    fn schedule_insert_menu(&self) {
        if self.insert_menu.pending.replace(true) {
            return;
        }
        let w = self.me.borrow().clone();
        glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
            if let Some(i) = w.upgrade() {
                i.insert_menu.pending.set(false);
                i.update_insert_menu();
            }
            glib::ControlFlow::Break
        });
    }

    /// The `/query` of the menu opened by a `/`: its line, the `/`'s
    /// column, and the query (the rest of the line). `None` when the `/`
    /// is gone, or the cursor isn't after it on its line.
    fn slash_query(&self, mark: &gtk::TextMark) -> Option<(i32, usize, String)> {
        let b = &self.buffer;
        let at = b.iter_at_mark(mark);
        let cur = b.iter_at_mark(&b.get_insert());
        if at.char() != '/' || b.has_selection() || cur.line() != at.line() || cur <= at {
            return None;
        }
        let line = self.line_text(at.line());
        let col = at.line_index() as usize;
        if !line.get(..col)?.trim().is_empty() {
            return None;
        }
        Some((at.line(), col, line.get(col + 1..)?.to_string()))
    }

    /// Re-read the `/query` and show, filter, move or close the menu.
    fn update_insert_menu(&self) {
        let m = &self.insert_menu;
        let (mark, waiting, made) = match m.session.borrow().as_ref() {
            None => return,
            Some(s) => (s.slash.clone(), s.waiting, s.query.clone()),
        };
        let query = match &mark {
            None => String::new(),
            Some(mark) => match self.slash_query(mark) {
                Some((_, _, q)) => q,
                None => {
                    // Still waiting for its `/`, the cursor where it was.
                    let b = &self.buffer;
                    if waiting && b.iter_at_mark(mark) == b.iter_at_mark(&b.get_insert()) {
                        return;
                    }
                    m.close();
                    return;
                }
            },
        };
        if made.as_deref() != Some(query.as_str()) {
            m.fill(&query);
        }
        if let Some(s) = m.session.borrow_mut().as_mut() {
            s.waiting = false;
            s.query = Some(query);
        }
        self.place_insert_menu();
    }

    /// Point the menu at its `/`, or at the cursor (§6.1 G1: the cursor's
    /// own locations), and show it. It hides while that is out of view and
    /// shows again when it comes back (a scroll brings the next pass).
    pub(super) fn place_insert_menu(&self) {
        let m = &self.insert_menu;
        let b = &self.buffer;
        let (at, slash) = match m.session.borrow().as_ref() {
            Some(s) if s.query.is_some() => match &s.slash {
                Some(mark) => (to_pos(&b.iter_at_mark(mark)), true),
                None => (to_pos(&b.iter_at_mark(&b.get_insert())), false),
            },
            _ => return,
        };
        // §6.1 G9: until GTK has measured the line it counts 0 px; the
        // adjustment's `changed` signal brings the next pass.
        if self
            .view
            .line_yrange(&self.view.iter_at(Pos::new(at.line, 0)))
            .1
            <= 0
        {
            return;
        }
        let r = self.view.pos_rect(&self.iter(at));
        // The `/` itself, so the arrow points at its middle (B5).
        let w = if slash {
            let e = self
                .view
                .pos_rect(&self.iter(Pos::new(at.line, at.col + 1)));
            if e.y() == r.y() { e.x() - r.x() } else { 1 }
        } else {
            1
        };
        let (x, y) = self
            .view
            .buffer_to_window_coords(gtk::TextWindowType::Widget, r.x(), r.y());
        let p = &m.popover;
        if y + r.height() < 0 || y > self.view.height() {
            p.popdown();
            return;
        }
        p.set_pointing_to(Some(&gdk::Rectangle::new(x, y, w.max(1), r.height())));
        if p.is_visible() {
            p.present();
        } else {
            p.popup();
        }
    }

    /// Start a menu: the other popovers close, one at a time.
    fn start_insert_menu(&self, slash: Option<gtk::TextMark>) {
        let m = &self.insert_menu;
        m.close();
        self.complete.close();
        self.close_callout_picker();
        self.end_table_hint();
        m.filter_hint.set_visible(slash.is_some());
        *m.session.borrow_mut() = Some(Session {
            waiting: slash.is_some(),
            slash,
            query: None,
        });
    }

    /// Can a block go at `line`? Not in a code block, a table or the front
    /// matter (shown or hidden).
    fn takes_blocks(&self, line: i32) -> bool {
        let k = self.line_kind(line);
        let front = self.state.borrow().front_range.is_some_and(|r| {
            r.start.line <= line && (line < r.end.line || r.end.col > 0 && line == r.end.line)
        });
        !(k.plain || k.table || front)
    }

    /// A `/` is being typed (no modifier but Shift). On a blank line where a
    /// block can go, the menu opens under it once it is in the text; the
    /// key always goes on, so the `/` is typed as usual.
    fn slash_typed(&self) {
        let b = &self.buffer;
        if !self.view.is_editable() || self.complete.composing() || b.has_selection() {
            return;
        }
        let cur = b.iter_at_mark(&b.get_insert());
        if !self.line_text(cur.line()).trim().is_empty() || !self.takes_blocks(cur.line()) {
            return;
        }
        self.start_insert_menu(Some(b.create_mark(None, &cur, true)));
        self.schedule_insert_menu();
    }

    /// Ctrl+/ and Insert…: open the menu at the cursor. A blank line takes
    /// the block in its place; a line with text, on a new line after it.
    /// False, with an error bell, where no block can go or the note can't
    /// be edited.
    pub(super) fn open_insert_menu(&self) -> bool {
        let line = self.buffer.iter_at_mark(&self.buffer.get_insert()).line();
        if !self.view.is_editable() || !self.takes_blocks(line) {
            self.view.error_bell();
            return false;
        }
        self.start_insert_menu(None);
        if let Some(s) = self.insert_menu.session.borrow_mut().as_mut() {
            s.query = Some(String::new());
        }
        self.insert_menu.fill("");
        // Shown by the position pass, once the line is laid out.
        self.schedule_position();
        true
    }

    /// The editor's keys for the menu, first among its capture-phase keys
    /// (after the link popup's). True: taken.
    ///
    /// Closed, only `/` and Ctrl+/ cost anything: every other key is one
    /// look at the session and goes on.
    pub(super) fn insert_menu_key(
        &self,
        key: gdk::Key,
        code: u32,
        mods: gdk::ModifierType,
    ) -> bool {
        use gdk::ModifierType as M;
        let ctrl = mods == M::CONTROL_MASK || mods == M::CONTROL_MASK | M::SHIFT_MASK;
        let ctrl_slash = ctrl
            && matches!(
                self.latin_key(key, code),
                gdk::Key::slash | gdk::Key::KP_Divide
            );
        let m = &self.insert_menu;
        let slash = m.session.borrow().as_ref().map(|s| s.slash.is_some());
        let Some(slash) = slash else {
            if ctrl_slash {
                // §14: always taken, so GtkTextView's `select-all` never
                // runs; Ctrl+A still selects all.
                self.open_insert_menu();
                return true;
            }
            if key.to_unicode() == Some('/') && (mods - M::SHIFT_MASK).is_empty() {
                self.slash_typed();
            }
            return false;
        };
        if self.complete.composing() {
            return false;
        }
        if ctrl_slash {
            // Ctrl+/ closes a menu on screen; one not shown (still waiting
            // for its `/`, or scrolled away) gives way to a new one.
            if m.popover.is_visible() {
                m.close();
            } else {
                self.open_insert_menu();
            }
            return true;
        }
        use gdk::Key as K;
        if m.popover.is_visible() && mods.is_empty() {
            match key {
                K::Up | K::KP_Up => m.step(-1),
                K::Down | K::KP_Down => m.step(1),
                K::Return | K::KP_Enter | K::ISO_Enter => match m.selected() {
                    Some(at) => self.choose_insert(at),
                    // "No matches": Enter makes its line break.
                    None => {
                        m.close();
                        return false;
                    }
                },
                K::Escape => m.close(),
                _ => {
                    if !slash && !is_modifier(key) {
                        m.close();
                    }
                    return false;
                }
            }
            return true;
        }
        // Typing edits the `/query`, and the menu follows it. Opened from
        // Ctrl+/ or Insert… (or not on screen), any other key closes it and
        // goes on.
        if !slash && !is_modifier(key) {
            m.close();
        }
        false
    }

    /// Insert row `at`'s item in place of the `/query`, or at the cursor's
    /// line, as one undo step (ED-13).
    fn choose_insert(&self, at: usize) {
        let m = &self.insert_menu;
        let Some(item) = m.item(at) else {
            return;
        };
        let slash = m.session.borrow().as_ref().map(|s| s.slash.clone());
        let Some(slash) = slash else {
            return;
        };
        // Where the `/query` is: (line, the `/`'s column).
        let typed = match &slash {
            Some(mark) => match self.slash_query(mark) {
                Some((line, col, _)) => Some((line, col)),
                None => {
                    m.close();
                    return;
                }
            },
            None => None,
        };
        m.close();
        if !self.view.is_editable() {
            return;
        }
        let b = &self.buffer;
        if item == Item::Image {
            let line = b.iter_at_mark(&b.get_insert()).line();
            let (from, to) = match typed {
                Some((line, col)) => (Pos::new(line, col as i32), self.line_end(line)),
                None => (self.line_end(line), self.line_end(line)),
            };
            // ED-13: the menu's Image… is a block like the others (§20).
            let spot = Spot {
                start: b.create_mark(None, &self.iter(from), true),
                end: b.create_mark(None, &self.iter(to), false),
                block: true,
            };
            self.pick_images(spot);
            return;
        }
        // One undo step: the helpers' own steps nest in it.
        b.begin_user_action();
        if let Some((line, col)) = typed {
            let mut s = self.iter(Pos::new(line, col as i32));
            let mut e = self.iter(self.line_end(line));
            b.delete(&mut s, &mut e);
            b.place_cursor(&self.iter(Pos::new(line, col as i32)));
        }
        match item {
            Item::Table => self.editor().insert_table(),
            Item::Callout(kind) => self.editor().insert_callout(kind),
            _ => {
                if let Some(block) = item.block() {
                    self.insert_block(block);
                }
            }
        }
        b.end_user_action();
    }

    /// This editor, for the helpers its `LiveEditor` has.
    fn editor(&self) -> LiveEditor {
        LiveEditor {
            inner: self.me.borrow().upgrade().expect("the editor is alive"),
        }
    }

    /// The end of line `line`.
    fn line_end(&self, line: i32) -> Pos {
        Pos::new(line, self.line_text(line).len() as i32)
    }

    /// Put a simple block at the cursor's line (`insert::place`), the
    /// cursor where the block says, as one undo step.
    fn insert_block(&self, block: insert::Block) {
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        let prev = (line > 0).then(|| self.line_text(line - 1));
        let next = (line + 1 < b.line_count()).then(|| self.line_text(line + 1));
        let ins = insert::place(
            block,
            prev.as_deref(),
            &self.line_text(line),
            next.as_deref(),
        );
        b.begin_user_action();
        let mut s = self.iter(Pos::new(line, ins.splice.range.start as i32));
        let mut e = self.iter(Pos::new(line, ins.splice.range.end as i32));
        if s != e {
            b.delete(&mut s, &mut e);
        }
        // Its line breaks become the note's as it goes in (FILE-01); the
        // cursor goes by line and column, which that doesn't change.
        b.insert(&mut s, &ins.splice.text);
        b.place_cursor(&self.iter(Pos::new(line + ins.cursor.0 as i32, ins.cursor.1 as i32)));
        b.end_user_action();
        self.reparse_if_stale();
        self.view.scroll_mark_onscreen(&b.get_insert());
    }

    /// Image…: choose files and attach them at `spot` (ED-18), replacing
    /// the `/query` there, as a block (`Spot::block`, ED-13). The chooser
    /// offers images first and all files as a second filter: other files
    /// are attached as links (§20). Cancelled, nothing changes.
    fn pick_images(&self, spot: Spot) {
        let canned = self.insert_menu.picks.borrow_mut().take();
        if let Some(files) = canned {
            self.attach_files_at(&files, spot);
            return;
        }
        let images = gtk::FileFilter::new();
        images.set_name(Some(&gettext("Images")));
        images.add_mime_type("image/*");
        for ext in burrow_core::vault::IMAGE_EXTENSIONS {
            images.add_suffix(ext);
        }
        let all = gtk::FileFilter::new();
        all.set_name(Some(&gettext("All Files")));
        all.add_pattern("*");
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&images);
        filters.append(&all);
        let dialog = gtk::FileDialog::builder()
            .title(gettext("Insert Image"))
            .accept_label(gettext("Insert"))
            .modal(true)
            .filters(&filters)
            .default_filter(&images)
            .build();
        let parent = self.view.root().and_downcast::<gtk::Window>();
        let w = self.weak();
        glib::spawn_future_local(async move {
            let chosen = dialog.open_multiple_future(parent.as_ref()).await;
            let Some(i) = w.upgrade() else {
                return;
            };
            let files: Vec<gio::File> = match chosen {
                Ok(list) => (0..list.n_items())
                    .filter_map(|n| list.item(n).and_downcast::<gio::File>())
                    .collect(),
                Err(_) => Vec::new(),
            };
            if files.is_empty() {
                i.drop_spot(&spot);
                i.view.grab_focus();
            } else {
                i.attach_files_at(&files, spot);
            }
        });
    }
}

impl LiveEditor {
    /// ED-13: Insert… in the main menu, and Ctrl+/: open the insert menu at
    /// the cursor, giving the editor the focus. False where no block can go
    /// (a code block, a table, the front matter) or the note can't be
    /// edited.
    pub fn open_insert_menu(&self) -> bool {
        self.inner.view.grab_focus();
        self.inner.open_insert_menu()
    }

    /// For tests: the menu's rows (labels; "No matches" alone when nothing
    /// matches) and the selected one; `None` when it isn't open. Rows show
    /// once the menu has had its update (`flush_insert_menu`).
    pub fn insert_menu_rows(&self) -> Option<(Vec<String>, Option<usize>)> {
        let m = &self.inner.insert_menu;
        if !m.is_open() {
            return None;
        }
        let shown = m.shown.borrow();
        let rows = if shown.is_empty() && m.none.is_visible() {
            vec![gettext("No matches")]
        } else {
            shown.iter().map(|r| item_label(m.rows[*r].item)).collect()
        };
        Some((rows, m.selected()))
    }

    /// For tests: the menu is on screen.
    pub fn insert_menu_shown(&self) -> bool {
        self.inner.insert_menu.popover.is_visible()
    }

    /// For tests: run the menu's queued update now.
    pub fn flush_insert_menu(&self) {
        let m = &self.inner.insert_menu;
        if m.pending.replace(false) {
            self.inner.update_insert_menu();
        }
    }

    /// For tests: click the row `at` on show.
    pub fn click_insert_row(&self, at: usize) {
        let m = &self.inner.insert_menu;
        let r = m.shown.borrow().get(at).copied();
        if let Some(r) = r {
            m.rows[r].row.emit_activate();
        }
    }

    /// For tests: the next Image… attaches `files` instead of opening a
    /// file chooser.
    pub fn set_insert_picks(&self, files: Vec<gio::File>) {
        *self.inner.insert_menu.picks.borrow_mut() = Some(files);
    }
}
```

- [ ] **Step 4: Editor: wire it in**

In `crates/burrow/src/editor/mod.rs`: the module, the field, its
creation, install and dispose; first in `editor_key`; closed by focus
leaving, `load` and `replace_keeping_position`; placed by the position
idle; the bench's `image_slot_icons` hook:

```diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index fc03b37..7fde1a6 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -9,6 +9,7 @@ pub mod complete;
 pub mod find;
 pub mod highlight;
 pub mod images;
+mod insert_menu;
 pub mod links;
 mod overlays;
 pub mod palette;
@@ -197,17 +198,23 @@ struct Inner {
     tables: tables::Tables,
     /// ED-15: the Callout Type picker.
     callouts: callout::Callouts,
+    /// ED-13: the insert menu.
+    insert_menu: insert_menu::InsertMenu,
 }
 
 impl Inner {
     /// The editor's capture-phase keys, after the link popup's (ED-16):
-    /// the Callout Type picker while it is open (ED-15), Ctrl+Enter (a task,
+    /// the insert menu's (ED-13: `/`, Ctrl+/, and its keys while it is
+    /// open), the Callout Type picker while it is open (ED-15), Ctrl+Enter (a task,
     /// or a callout's picker, ED-23), Alt+Enter (ED-10), then the writing
     /// helpers (ED-17). `code` is the hardware keycode, 0 if unknown. True:
     /// the key was taken.
     fn editor_key(&self, key: gtk::gdk::Key, code: u32, mods: gtk::gdk::ModifierType) -> bool {
         use gtk::gdk::ModifierType as M;
         let mods = mods & gtk::accelerator_get_default_mod_mask();
+        if self.insert_menu_key(key, code, mods) {
+            return true;
+        }
         if self.callout_key(key, mods) {
             return true;
         }
@@ -244,6 +251,7 @@ impl Drop for Inner {
         self.complete.dispose();
         self.tables.dispose();
         self.callouts.dispose();
+        self.insert_menu.dispose();
         let sm = adw::StyleManager::default();
         for h in self.style_handlers.take() {
             sm.disconnect(h);
@@ -288,6 +296,7 @@ impl LiveEditor {
         let complete = complete::Completion::new(view.upcast_ref());
         let tables = tables::Tables::new(view.upcast_ref());
         let callouts = callout::Callouts::new(view.upcast_ref());
+        let insert_menu = insert_menu::InsertMenu::new(view.upcast_ref());
         let front_warning = overlays::front_matter_warning();
         view.add_overlay(&front_warning, 0, 0);
         let inner = Rc::new(Inner {
@@ -328,11 +337,13 @@ impl LiveEditor {
             spell: RefCell::default(),
             tables,
             callouts,
+            insert_menu,
         });
         *inner.me.borrow_mut() = Rc::downgrade(&inner);
         inner.install_completion();
         inner.install_attach();
         inner.install_callouts();
+        inner.install_insert_menu();
         inner.apply_palette();
 
         // §6.1 G5: overlays never get clicks, so hit-test them here, before
@@ -555,6 +566,8 @@ impl LiveEditor {
                 i.end_table_hint();
                 // ED-15: the picker closes, changing nothing.
                 i.close_callout_picker();
+                // ED-13: so does the insert menu.
+                i.close_insert_menu();
             }
         });
         inner.view.add_controller(focus);
@@ -712,6 +725,8 @@ impl LiveEditor {
         let t = Instant::now();
         let b = &self.inner.buffer;
         self.inner.forget_table_visit();
+        // ED-13: a load closes the insert menu, changing nothing.
+        self.inner.close_insert_menu();
         // Loading is verbatim (ED-01): no conversion, whatever `set_newline`
         // said for the text before. The caller sets it again afterwards.
         self.inner.ending.set(None);
@@ -821,6 +836,8 @@ impl LiveEditor {
         let b = &self.inner.buffer;
         // ED-14: new text from disk isn't the user's change to a table.
         self.inner.forget_table_visit();
+        // ED-13: nor is it a `/query`; the insert menu closes.
+        self.inner.close_insert_menu();
         let cursor = self.cursor_pos();
         // `visible_lines` takes no x position, so it is safe on hidden text
         // (§6.1 G2).
@@ -1141,6 +1158,11 @@ impl LiveEditor {
         self.inner.image_states()
     }
 
+    /// For the bench: the image slots' placeholder icons.
+    pub fn image_slot_icons(&self) -> Vec<gtk::Image> {
+        self.inner.image_slot_icons()
+    }
+
     /// For tests: each image frame's allocated size.
     pub fn image_allocations(&self) -> Vec<(i32, i32)> {
         self.inner.image_allocations()
@@ -1445,6 +1467,7 @@ impl Inner {
                 i.position_overlays();
                 i.place_table_hint();
                 i.place_callout_picker();
+                i.place_insert_menu();
             }
         });
     }
```

- [ ] **Step 5: PERF-01: no icon look-up per keystroke**

Every edit re-binds the overlays on screen (`unbind_overlays(false)` in
`restyle.rs`), and `fill` set each image placeholder's icon name again;
`gtk_image_set_from_icon_name` clears the image even for the same name, so
GTK looked the icon up and re-checked the theme's folders on every
keystroke. `fill` now sets only what changed, and an image goes back to
the slot already showing it. The callout icon cache stops reading the
theme's name per draw, holds no borrow across `lookup_icon`, and its
`changed` handler uses `try_borrow_mut`:

```diff
diff --git a/crates/burrow/src/editor/overlays.rs b/crates/burrow/src/editor/overlays.rs
index a8d4c1f..cc44137 100644
--- a/crates/burrow/src/editor/overlays.rs
+++ b/crates/burrow/src/editor/overlays.rs
@@ -63,6 +63,10 @@ pub(super) struct ImageSlot {
     /// Positioned for its current binding (see `TaskSlot::placed`).
     placed: bool,
     wi: Option<usize>,
+    /// The image it was last filled with: an edit re-binds the slots
+    /// (`unbind_overlays`), and each image goes back to the slot that
+    /// already shows it, so nothing in it changes (PERF-01).
+    source: Option<ImageSource>,
 }
 
 pub(super) struct TableSlot {
@@ -387,8 +391,14 @@ impl Inner {
                 });
                 Slot::Task(pools.tasks.len() - 1)
             }
-            Widget::Image { .. } => {
-                if let Some(k) = pools.images.iter().position(|s| s.wi.is_none()) {
+            Widget::Image { source, .. } => {
+                // The slot already showing this image first, then any free
+                // one.
+                let same = pools
+                    .images
+                    .iter()
+                    .position(|s| s.wi.is_none() && s.source.as_ref() == Some(source));
+                if let Some(k) = same.or_else(|| pools.images.iter().position(|s| s.wi.is_none())) {
                     return Slot::Image(k);
                 }
                 pools.images.push(self.new_image_slot());
@@ -468,6 +478,7 @@ impl Inner {
             at: None,
             placed: false,
             wi: None,
+            source: None,
         }
     }
 
@@ -507,6 +518,14 @@ impl Inner {
                     Some(Texture::Failed) => ("image-missing-symbolic", ""),
                     None => ("web-browser-symbolic", remote_note.as_str()),
                 };
+                {
+                    let mut pools = self.overlays.borrow_mut();
+                    let s = &mut pools.images[k];
+                    if s.source.as_ref() != Some(source) {
+                        s.source = Some(source.clone());
+                    }
+                }
+                // A shared borrow while GTK runs: its handlers may look too.
                 let pools = self.overlays.borrow();
                 let s = &pools.images[k];
                 match &tex {
@@ -516,9 +535,23 @@ impl Inner {
                 let loaded = matches!(tex, Some(Texture::Ready(_)));
                 s.picture.set_visible(loaded);
                 s.placeholder.set_visible(!loaded);
-                s.icon.set_icon_name(Some(icon).filter(|i| !i.is_empty()));
-                s.title.set_label(if icon.is_empty() { "" } else { &name });
-                s.note.set_label(note);
+                // Every edit re-binds the slots on screen (`unbind_overlays`),
+                // so this runs on each keystroke. Only a changed name is
+                // set: `gtk_image_set_from_icon_name` clears the image even
+                // for the same name, and GTK then looks the icon up again,
+                // re-checking the icon theme's folders (PERF-01; measured:
+                // about 22 sets a keystroke on long-5000 before this).
+                let want = Some(icon).filter(|i| !i.is_empty());
+                if s.icon.icon_name().as_deref() != want {
+                    s.icon.set_icon_name(want);
+                }
+                let title = if icon.is_empty() { "" } else { name.as_str() };
+                if s.title.label() != title {
+                    s.title.set_label(title);
+                }
+                if s.note.label() != note {
+                    s.note.set_label(note);
+                }
                 s.note.set_visible(!note.is_empty());
             }
             _ => {}
@@ -1073,6 +1106,17 @@ impl Inner {
             .collect()
     }
 
+    /// For tests: the image slots' placeholder icons (the bench counts
+    /// their `icon-name` changes during keystrokes).
+    pub(super) fn image_slot_icons(&self) -> Vec<gtk::Image> {
+        self.overlays
+            .borrow()
+            .images
+            .iter()
+            .map(|s| s.icon.clone())
+            .collect()
+    }
+
     /// For tests and the bench: every image widget's display size and
     /// whether a picture (not a placeholder) shows, in model order, bound
     /// or not.
diff --git a/crates/burrow/src/editor/view.rs b/crates/burrow/src/editor/view.rs
index daff7e2..1eda30e 100644
--- a/crates/burrow/src/editor/view.rs
+++ b/crates/burrow/src/editor/view.rs
@@ -108,8 +108,10 @@ mod imp {
         pub on_width: RefCell<Option<MarginCallback>>,
         /// Callout icons by kind and scale: looked up once, not per draw.
         pub icon_cache: RefCell<Vec<(CalloutKind, i32, i32, gtk::IconPaintable)>>,
-        /// The icon theme the cache was filled from; a different one empties it.
-        pub icon_theme: RefCell<String>,
+        /// The handler on the display's icon theme (it outlives the view)
+        /// that empties the cache when the theme changes: connected on the
+        /// first look-up, disconnected in `dispose` (spike findings §6).
+        pub theme_handler: RefCell<Option<(glib::WeakRef<gtk::IconTheme>, glib::SignalHandlerId)>>,
     }
 
     /// What the drawn misspellings depend on: the change counter, the
@@ -124,7 +126,15 @@ mod imp {
         type ParentType = sourceview5::View;
     }
 
-    impl ObjectImpl for LiveView {}
+    impl ObjectImpl for LiveView {
+        fn dispose(&self) {
+            if let Some((theme, id)) = self.theme_handler.take()
+                && let Some(theme) = theme.upgrade()
+            {
+                theme.disconnect(id);
+            }
+        }
+    }
 
     impl WidgetImpl for LiveView {
         /// (§6.1 G12) GtkTextView reports `left_margin + right_margin` plus the widest
@@ -616,19 +626,36 @@ impl LiveView {
     fn callout_paintable(&self, kind: CalloutKind, size: i32) -> gtk::IconPaintable {
         let scale = self.scale_factor();
         let theme = gtk::IconTheme::for_display(&self.display());
-        let mut cache = self.imp().icon_cache.borrow_mut();
-        // The cache follows the icon theme, the scale and the size.
-        let name = theme.theme_name().to_string();
-        if *self.imp().icon_theme.borrow() != name {
-            cache.clear();
-            *self.imp().icon_theme.borrow_mut() = name;
-        }
-        if let Some((.., p)) = cache
+        // The cache follows the icon theme (its `changed` signal empties
+        // it), the scale and the size. Nothing is read from the theme per
+        // draw.
+        if self.imp().theme_handler.borrow().is_none() {
+            let w = self.downgrade();
+            let id = theme.connect_changed(move |_| {
+                if let Some(v) = w.upgrade() {
+                    // Re-entrancy-safe: should GTK ever emit `changed` from
+                    // inside a look-up, the cache isn't borrowed there
+                    // (the look-up below runs without it), and a busy
+                    // cache is left to the redraw this queues.
+                    if let Ok(mut c) = v.imp().icon_cache.try_borrow_mut() {
+                        c.clear();
+                    }
+                    v.queue_draw();
+                }
+            });
+            *self.imp().theme_handler.borrow_mut() = Some((theme.downgrade(), id));
+        }
+        let cached = self
+            .imp()
+            .icon_cache
+            .borrow()
             .iter()
             .find(|(k, sc, sz, _)| *k == kind && *sc == scale && *sz == size)
-        {
-            return p.clone();
+            .map(|(.., p)| p.clone());
+        if let Some(p) = cached {
+            return p;
         }
+        // No borrow held while GTK looks the icon up (its signals may run).
         let p = theme.lookup_icon(
             callout_icon(kind),
             &[],
@@ -637,7 +664,10 @@ impl LiveView {
             gtk::TextDirection::None,
             gtk::IconLookupFlags::empty(),
         );
-        cache.push((kind, scale, size, p.clone()));
+        self.imp()
+            .icon_cache
+            .borrow_mut()
+            .push((kind, scale, size, p.clone()));
         p
     }
 
```

The bench counts `icon-name` changes on the image slots during the timed
keystrokes (every slot made first by scrolling to each pick, which also
warms the layout; slots made during a timed keystroke count when they hold
an icon), and fails on any:

```diff
diff --git a/crates/burrow/src/dev/bench.rs b/crates/burrow/src/dev/bench.rs
index c34135d..d78f324 100644
--- a/crates/burrow/src/dev/bench.rs
+++ b/crates/burrow/src/dev/bench.rs
@@ -18,6 +18,31 @@ use std::time::Instant;
 /// on them (§6.2 defines the other targets on the 5,000-line note).
 const LARGE_NOTE: usize = 512 * 1024;
 
+thread_local! {
+    /// A keystroke is being timed.
+    static TIMING: Cell<bool> = const { Cell::new(false) };
+    /// Image placeholder icons set while a keystroke was timed.
+    static ICON_SETS: Cell<usize> = const { Cell::new(0) };
+    /// How many image slots have a watcher (slots are only ever added).
+    static WATCHED: Cell<usize> = const { Cell::new(0) };
+}
+
+/// Count the image placeholders' `icon-name` changes while a keystroke is
+/// timed. Setting an icon name makes GTK look the icon up again (with a
+/// rescan of the theme's folders), so a keystroke must set none.
+/// Slots made since the last call get a watcher too.
+fn watch_image_icons(ed: &LiveEditor) {
+    let icons = ed.image_slot_icons();
+    let from = WATCHED.with(|w| w.replace(icons.len()));
+    for icon in icons.into_iter().skip(from) {
+        icon.connect_notify_local(Some("icon-name"), |_, _| {
+            if TIMING.with(Cell::get) {
+                ICON_SETS.with(|n| n.set(n.get() + 1));
+            }
+        });
+    }
+}
+
 /// Restyling runs in idle chunks (Task 18), so a structural edit that
 /// produces no chunks means the chunking isn't happening: a FAIL.
 const REQUIRE_IDLE_CHUNKS: bool = true;
@@ -125,6 +150,9 @@ fn keystroke(ed: &LiveEditor, line: i32) -> (u128, bool) {
     settle(ed);
     let b = ed.buffer();
     let done = Rc::new(Cell::new(false));
+    watch_image_icons(ed);
+    let slots = ed.image_slot_icons().len();
+    TIMING.with(|t| t.set(true));
     let t = Instant::now();
     b.begin_user_action();
     b.insert_at_cursor("a");
@@ -139,6 +167,15 @@ fn keystroke(ed: &LiveEditor, line: i32) -> (u128, bool) {
         ctx.iteration(true);
     }
     let us = t.elapsed().as_micros();
+    TIMING.with(|t| t.set(false));
+    // A slot made during the keystroke was filled before it could be
+    // watched: an icon on it is a set too.
+    let made = ed.image_slot_icons();
+    let new_sets = made[slots.min(made.len())..]
+        .iter()
+        .filter(|i| i.icon_name().is_some())
+        .count();
+    ICON_SETS.with(|n| n.set(n.get() + new_sets));
     (
         us,
         !ed.restyle_pending() && ed.visible_style_mismatches() == 0,
@@ -290,6 +327,19 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
         picks.extend(top.get(i).copied());
         picks.extend(mid.get(i).copied());
     }
+    // Every slot the keystrokes will use exists once each pick has been
+    // scrolled to. This also lets GTK measure those lines first, so the
+    // timed keystrokes (from Task 1's review fixes on) run over a warmed
+    // layout: their figures aren't strictly comparable with earlier runs'.
+    for l in &picks {
+        ed.place_cursor(Pos::new(*l, 0));
+        let mut it = ed.buffer().iter_at_mark(&ed.buffer().get_insert());
+        ed.view().scroll_to_iter(&mut it, 0.0, true, 0.0, 0.5);
+        settle(ed);
+    }
+    watch_image_icons(ed);
+    ICON_SETS.with(|n| n.set(0));
+    println!("info PERF-01 keystrokes follow a pre-scroll over their lines (layout warmed)");
     let mut stale = 0;
     let (mut parse_us, mut style_us) = (Vec::new(), Vec::new());
     // ED-22: the misspellings drawn on screen at each keystroke.
@@ -307,6 +357,13 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
         })
         .collect();
     ok &= verdict("PERF-01 keystroke", warm(samples), 16.0);
+    let sets = ICON_SETS.with(Cell::get);
+    println!(
+        "{} PERF-01 keystrokes set no image placeholder icon ({sets} set over {} keystrokes)",
+        if sets == 0 { "PASS" } else { "FAIL" },
+        picks.len()
+    );
+    ok &= sets == 0;
     // ED-20: a keystroke on a code line, which doesn't highlight the block
     // (that waits for a pause), then the block's highlighting after the
     // pause, which runs in one idle callback.
```

- [ ] **Step 6: Icons: the source path, everywhere; CSS and icon files**

One helper adds `data/icons` when it exists, for the app and every dev
mode, so the bench measures what the app does:

```diff
diff --git a/crates/burrow/src/app/app.rs b/crates/burrow/src/app/app.rs
index efbf812..35e5ad4 100644
--- a/crates/burrow/src/app/app.rs
+++ b/crates/burrow/src/app/app.rs
@@ -255,10 +255,10 @@ pub fn run() -> gtk::glib::ExitCode {
     app.set_application_id(Some(crate::APP_ID));
     app.connect_startup(|app| {
         relm4::set_global_css(include_str!("../style.css"));
-        // Dev builds: the icon sits in the source tree until it is installed.
+        // Run from the checkout: the icons sit in the source tree until
+        // they are installed.
         if let Some(display) = gtk::gdk::Display::default() {
-            gtk::IconTheme::for_display(&display)
-                .add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/icons"));
+            crate::add_source_icons(&display);
         }
         APP.with(|a| *a.borrow_mut() = Some(App::new(crate::settings::settings())));
         let quit = gio::SimpleAction::new("quit", None);
diff --git a/crates/burrow/src/dev/window.rs b/crates/burrow/src/dev/window.rs
index 4a698a6..0c261f5 100644
--- a/crates/burrow/src/dev/window.rs
+++ b/crates/burrow/src/dev/window.rs
@@ -37,6 +37,9 @@ impl SimpleComponent for DevWindow {
         _sender: ComponentSender<Self>,
     ) -> ComponentParts<Self> {
         let widgets = view_output!();
+        // Burrow's own icons, as `app::run` adds them, in every mode: the
+        // bench and the checks measure what the app does.
+        crate::add_source_icons(&WidgetExt::display(&root));
         if let Some(dark) = args.dark {
             adw::StyleManager::default().set_color_scheme(if dark {
                 adw::ColorScheme::ForceDark
diff --git a/crates/burrow/src/main.rs b/crates/burrow/src/main.rs
index 25c8edf..680ca0f 100644
--- a/crates/burrow/src/main.rs
+++ b/crates/burrow/src/main.rs
@@ -16,6 +16,17 @@ use relm4::prelude::*;
 
 pub const APP_ID: &str = "tech.benpaulsen.Burrow";
 
+/// Burrow's own icons (`data/icons`), while they sit in the source tree:
+/// a build run from the checkout (the app and the developer modes alike).
+/// An installed build finds them in the hicolor theme, and the source path
+/// isn't there (milestone 9's Flatpak installs them).
+pub fn add_source_icons(display: &relm4::gtk::gdk::Display) {
+    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/icons");
+    if std::path::Path::new(dir).is_dir() {
+        relm4::gtk::IconTheme::for_display(display).add_search_path(dir);
+    }
+}
+
 fn main() -> relm4::gtk::glib::ExitCode {
     i18n::init();
     if std::env::args().len() == 1 {
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index a4b253e..144f025 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -390,12 +390,48 @@ popover.callout-picker list.navigation-sidebar > row {
 popover.callout-picker label.alias {
   font-size: 13px;
 }
-popover.callout-picker image.callout-note {
+popover.callout-picker image.callout-note,
+popover.insert-menu image.callout-note {
   color: oklab(from var(--accent-blue) var(--standalone-color-oklab));
 }
-popover.callout-picker image.callout-tip { color: var(--success-color); }
-popover.callout-picker image.callout-warning { color: var(--warning-color); }
-popover.callout-picker image.callout-danger { color: var(--error-color); }
+popover.callout-picker image.callout-tip,
+popover.insert-menu image.callout-tip { color: var(--success-color); }
+popover.callout-picker image.callout-warning,
+popover.insert-menu image.callout-warning { color: var(--warning-color); }
+popover.callout-picker image.callout-danger,
+popover.insert-menu image.callout-danger { color: var(--error-color); }
+/* B5's insert menu (ED-13): rows as the link popup's, 34 px apart; each
+   group's caption small and bold above its rows, a rule between the
+   groups; an item's Markdown shortcut dim, a size down, on the right; the
+   key hints as B3's. A callout type the filter offers has its icon in its
+   colour, as in the picker. */
+popover.insert-menu > contents {
+  padding: 6px;
+}
+popover.insert-menu list.navigation-sidebar {
+  padding: 0;
+}
+popover.insert-menu list.navigation-sidebar > row {
+  margin: 0;
+  min-height: 0;
+  padding: 8px 10px;
+  border-radius: 8px;
+}
+popover.insert-menu box.insert-group > separator {
+  margin: 4px 4px 0 4px;
+}
+popover.insert-menu box.insert-group > label {
+  margin: 8px 10px 4px 10px;
+}
+popover.insert-menu label.shortcut {
+  font-size: 13px;
+}
+popover.insert-menu box.complete-hints {
+  margin: 8px 10px 2px 10px;
+}
+popover.insert-menu box.complete-hints label.dim-label {
+  font-size: 13px;
+}
 /* B4's header (`.ph`) shares the rows' left edge. */
 popover.backlinks > contents > box > label {
   padding: 6px 10px 4px 10px;
```

Create the five icons in `data/icons/hicolor/scalable/actions/`:

`burrow-insert-heading-symbolic.svg`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" d="M3 2h1.75v12H3zM11.25 2H13v12h-1.75zM4.75 7.13h6.5v1.75h-6.5z"/></svg>
```

`burrow-insert-quote-symbolic.svg`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" d="M2 2.5h1.75v11H2zM6 3.25h8v1.5H6zM6 7.25h8v1.5H6zM6 11.25h6v1.5H6z"/></svg>
```

`burrow-insert-table-symbolic.svg`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" fill-rule="evenodd" d="M3 1.5h10A1.5 1.5 0 0 1 14.5 3v10a1.5 1.5 0 0 1-1.5 1.5H3A1.5 1.5 0 0 1 1.5 13V3A1.5 1.5 0 0 1 3 1.5zM3 3v10h10V3z"/><path fill="#2e3436" d="M3 5.75h10v1.5H3zM3 9.75h10v1.5H3zM6.25 7h1.5v6h-1.5z"/></svg>
```

`burrow-insert-code-symbolic.svg`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" d="M5.47 3.47l1.06 1.06L3.06 8l3.47 3.47-1.06 1.06L.94 8zM10.53 3.47L15.06 8l-4.53 4.53-1.06-1.06L12.94 8 9.47 4.53z"/></svg>
```

`burrow-insert-divider-symbolic.svg`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><path fill="#2e3436" d="M1.5 7.25h13v1.5h-13z"/></svg>
```


- [ ] **Step 7: App: Insert… in the main menu**

`win.insert` opens the menu in the note shown, enabled while that note
can be edited (and following a reload that changes it); Insert… goes first
in the note section with Ctrl+/ shown. `Pane::attach_files` (unused) gives
way to the insert helpers:

```diff
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index b6f65f6..e4f68dd 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -256,6 +256,8 @@ pub enum WinMsg {
     /// ED-21: Ctrl+G (`win.find-next`, true) and Ctrl+Shift+G
     /// (`win.find-previous`): the next or previous match.
     FindStep(bool),
+    /// ED-13: Insert… (`win.insert`): the insert menu at the cursor.
+    Insert,
 }
 
 /// What the sidebar shows under its header (NAV-01, NAV-05, NAV-06). The
@@ -319,6 +321,9 @@ pub struct NoteWindow {
     autosave: Rc<Cell<Option<glib::SourceId>>>,
     sidebar: Sidebar,
     rename: gio::SimpleAction,
+    /// ED-13: `win.insert`, Insert…: on while the note shown is one Burrow
+    /// edits (the live editor, not read-only).
+    insert: gio::SimpleAction,
     /// ED-21: `win.find`, `win.find-next` and `win.find-previous`: on while
     /// a note that can be searched shows (§20).
     find: [gio::SimpleAction; 3],
@@ -514,6 +519,12 @@ fn main_menu() -> gio::Menu {
     );
     menu.append_section(None, &windows);
     let note = gio::Menu::new();
+    // ED-13: Ctrl+/ is the editor's own key (it overrides GtkTextView's
+    // `select-all` there, §14), so it is shown, not an accelerator: in an
+    // entry it still selects all.
+    let insert = gio::MenuItem::new(Some(&gettext("Insert…")), Some("win.insert"));
+    insert.set_attribute_value("accel", Some(&"<Control>slash".to_variant()));
+    note.append_item(&insert);
     let rename = gio::MenuItem::new(Some(&gettext("Rename Note…")), Some("win.rename-note"));
     rename.set_attribute_value("accel", Some(&"F2".to_variant()));
     note.append_item(&rename);
@@ -792,6 +803,9 @@ impl Component for NoteWindow {
         // On while a note shows.
         let rename = action("rename-note", || WinMsg::RenameNote);
         rename.set_enabled(false);
+        // ED-13: on while a note Burrow edits shows (`show_note`).
+        let insert = action("insert", || WinMsg::Insert);
+        insert.set_enabled(false);
         // Ctrl+F (ED-21, §14): an application accelerator; no widget in the
         // window binds it (docs/editor-notes.md, binding audit). Ctrl+G and
         // Ctrl+Shift+G are also every GtkSearchEntry's own next and previous
@@ -940,6 +954,7 @@ impl Component for NoteWindow {
             autosave: Rc::default(),
             sidebar,
             rename,
+            insert,
             find,
             sidebar_shown: init.state.sidebar_shown,
             raw,
@@ -1064,6 +1079,13 @@ impl Component for NoteWindow {
                     p.find_step(forward);
                 }
             }
+            // ED-13: not behind a dialog, as find.
+            WinMsg::Insert if self.quick.is_some() || root.visible_dialog().is_some() => {}
+            WinMsg::Insert => {
+                if let Some(p) = self.shown.borrow().as_ref() {
+                    p.open_insert_menu();
+                }
+            }
             WinMsg::Sidebar(SidebarEvent::RenameFolder(rel)) => {
                 sender.input_sender().send(WinMsg::RenameFolder(rel)).ok();
             }
@@ -3037,6 +3059,14 @@ impl NoteWindow {
         self.show_names(Some(&rel));
         self.sidebar.select(Some(&rel));
         self.rename.set_enabled(true);
+        // ED-13: Insert… follows whether the note can be edited.
+        self.insert.set_enabled(pane.can_insert());
+        let insert = self.insert.downgrade();
+        pane.connect_can_insert(move |on| {
+            if let Some(a) = insert.upgrade() {
+                a.set_enabled(on);
+            }
+        });
         let can_find = pane.can_find();
         for a in &self.find {
             a.set_enabled(can_find);
@@ -3072,6 +3102,7 @@ impl NoteWindow {
         self.show_names(None);
         self.sidebar.select(None);
         self.rename.set_enabled(false);
+        self.insert.set_enabled(false);
         for a in &self.find {
             a.set_enabled(false);
         }
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index 4be481c..d4d1e5a 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -33,7 +33,7 @@ use burrow_core::markdown::{Pos, Range};
 use burrow_core::search::{self, Query};
 use burrow_core::title::is_empty_note;
 use relm4::adw;
-use relm4::gtk::{self, gdk, gio, glib, prelude::*};
+use relm4::gtk::{self, gdk, glib, prelude::*};
 use std::cell::{Cell, RefCell};
 use std::io;
 use std::path::{Path, PathBuf};
@@ -1028,12 +1028,28 @@ impl Pane {
         }
     }
 
-    /// ED-18: attach `files` to the note at the cursor (the insert menu's
-    /// Image…). A plain, too-large note takes none.
-    #[allow(dead_code, reason = "the insert menu's Image… (Task 1) calls it")]
-    pub fn attach_files(&self, files: &[gio::File]) {
+    /// ED-13: whether Insert… works here: the live editor, on a note it
+    /// can edit.
+    pub fn can_insert(&self) -> bool {
+        matches!(&self.body, Body::Live(e) if e.view().is_editable())
+    }
+
+    /// ED-13: `f` hears whether Insert… works here whenever the note
+    /// becomes, or stops being, one Burrow edits (a reload, VLT-08).
+    pub fn connect_can_insert(&self, f: impl Fn(bool) + 'static) {
         if let Body::Live(e) = &self.body {
-            e.attach_files(files);
+            e.view()
+                .connect_editable_notify(move |v| f(v.is_editable()));
+        }
+    }
+
+    /// ED-13: Insert… in the main menu: the insert menu at the cursor, the
+    /// editor focused. Once the note has loaded.
+    pub fn open_insert_menu(&self) {
+        if let Body::Live(e) = &self.body
+            && self.loaded.get()
+        {
+            e.open_insert_menu();
         }
     }
 
```

- [ ] **Step 8: Fidelity checks**

Create `crates/burrow/src/dev/insert_menu.rs`:

````rust
//! The insert menu's fidelity checks (spec ED-13, board B5, FILE-01,
//! FILE-03), run by `--fidelity` after the callout checks. Keys go through
//! `LiveEditor::key_press`, what the editor's capture-phase key controller
//! does; a key it doesn't take is typed as GTK would, as one undo step.
//!
//! - `/` on a blank line opens the menu with B5's ten items, Heading
//!   selected; `/` after text on its line, in a code block or a read-only
//!   view doesn't.
//! - Typing after the `/` filters it (`/warn` offers Warning Callout);
//!   nothing matching shows "No matches", and Enter then makes a line
//!   break. Backspace over the `/`, a cursor move and a load close it.
//! - Enter (or a click on a row) replaces the `/query` with each item's
//!   block, with blank lines around it, as one undo step that gives the
//!   `/query` back; in the note's line ending; a divider at the top of a
//!   note and under a paragraph. Image… attaches the chosen file there,
//!   as a block like the others.
//! - Esc closes it and leaves the text, changing nothing.
//! - Ctrl+/ opens it at the cursor (over GtkTextView's `select-all`): on a
//!   line with text the block goes on a new line after it; Ctrl+A isn't
//!   the editor's; in a code block or a table it opens nothing.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use crate::editor::attach::AttachTarget;
use burrow_core::attach;
use burrow_core::markdown::Pos;
use relm4::gtk::gdk::{Key, ModifierType as Mods};
use relm4::gtk::{self, gio, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

/// B5's items, in order.
const ITEMS: [&str; 10] = [
    "Heading",
    "Bulleted List",
    "Numbered List",
    "Task List",
    "Quote",
    "Table",
    "Callout",
    "Code Block",
    "Divider",
    "Image…",
];

/// Load `note` with the cursor at `at`, laid out.
fn fresh(ed: &LiveEditor, note: &str, at: Pos) {
    ed.load(note);
    ed.place_cursor(at);
    ed.reparse_now();
    pump(60);
}

/// What GTK's idles would do between two keys.
fn settle(ed: &LiveEditor) {
    ed.reparse_now();
    pump(30);
    ed.flush_insert_menu();
    pump(30);
}

/// Type `text` as the view would: each key to the editor's key controller
/// first, then, if it isn't taken, the character as one undo step.
fn typ(ed: &LiveEditor, text: &str) {
    for ch in text.chars() {
        let key = {
            use gtk::glib::translate::FromGlib;
            // SAFETY: any keyval is a valid `Key`.
            unsafe { Key::from_glib(gtk::gdk::unicode_to_keyval(ch as u32)) }
        };
        if !ed.key_press(key, Mods::empty()) {
            let b = ed.buffer();
            b.begin_user_action();
            b.insert_at_cursor(&ch.to_string());
            b.end_user_action();
        }
        settle(ed);
    }
}

/// Backspace, as the view would if the editor doesn't take it.
fn backspace(ed: &LiveEditor) {
    if !ed.key_press(Key::BackSpace, Mods::empty()) {
        let b = ed.buffer();
        let mut end = b.iter_at_mark(&b.get_insert());
        let mut start = end;
        start.backward_char();
        b.begin_user_action();
        b.delete(&mut start, &mut end);
        b.end_user_action();
    }
    settle(ed);
}

/// A key with no modifiers; true if the editor took it.
fn key(ed: &LiveEditor, k: Key) -> bool {
    let taken = ed.key_press(k, Mods::empty());
    settle(ed);
    taken
}

/// Ctrl+/; true if the editor took it.
fn ctrl_slash(ed: &LiveEditor) -> bool {
    let taken = ed.key_press(Key::slash, Mods::CONTROL_MASK);
    pump(60);
    taken
}

/// The menu's rows and the selected one, `None` when closed.
fn rows(ed: &LiveEditor) -> Option<(Vec<String>, Option<usize>)> {
    ed.insert_menu_rows()
}

fn cursor(ed: &LiveEditor) -> (i32, i32) {
    let p = ed.cursor_pos();
    (p.line, p.col)
}

/// One undo, then the text.
fn undo(ed: &LiveEditor) -> String {
    ed.buffer().undo();
    ed.reparse_now();
    pump(30);
    ed.text()
}

/// Count the buffer's `changed` signals while `f` runs.
fn changes(ed: &LiveEditor, f: impl FnOnce()) -> u32 {
    let n = Rc::new(Cell::new(0));
    let c = n.clone();
    let id = ed.buffer().connect_changed(move |_| c.set(c.get() + 1));
    f();
    ed.buffer().disconnect(id);
    n.get()
}

fn wait_for(ms: u64, done: impl Fn() -> bool) -> bool {
    for _ in 0..ms / 20 {
        if done() {
            return true;
        }
        pump(20);
    }
    done()
}

pub fn run(ed: &LiveEditor, r: &mut Report) {
    opening(ed, r);
    filtering(ed, r);
    each_item(ed, r);
    closing(ed, r);
    keyed(ed, r);
    image(ed, r);
}

fn opening(ed: &LiveEditor, r: &mut Report) {
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/");
    let shown = rows(ed);
    let on_screen = ed.insert_menu_shown();
    let want: Vec<String> = ITEMS.iter().map(|s| s.to_string()).collect();
    r.check(
        "`/` at the start of an empty line opens B5's menu under it: its ten items in order, Heading selected (ED-13)",
        shown == Some((want.clone(), Some(0))) && on_screen && ed.text() == "a\n/\nb\n",
        || format!("{shown:?} on screen {on_screen}, {:?}", ed.text()),
    );
    let taken = key(ed, Key::Return);
    let text = ed.text();
    let at = cursor(ed);
    let closed = rows(ed).is_none() && !ed.insert_menu_shown();
    let undone = undo(ed);
    r.check(
        "Enter replaces the `/` with `## `, a blank line before and after it, the cursor after the marker; one undo gives the `/` back (ED-13)",
        taken && text == "a\n\n## \n\nb\n" && at == (2, 3) && closed && undone == "a\n/\nb\n",
        || format!("taken {taken}: {text:?} at {at:?}, closed {closed}; undone {undone:?}"),
    );

    // `/` mid-sentence, after text, in a code block, read-only: no menu.
    fresh(ed, "a b\n", Pos::new(0, 1));
    typ(ed, "/");
    let mid = rows(ed).is_some();
    fresh(ed, "see\n", Pos::new(0, 3));
    typ(ed, "/");
    let after = rows(ed).is_some();
    fresh(ed, "```\n\n```\n", Pos::new(1, 0));
    typ(ed, "/");
    let code = rows(ed).is_some();
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.view().set_editable(false);
    let ro_slash = ed.key_press(Key::slash, Mods::empty());
    settle(ed);
    let ro = rows(ed).is_some();
    let ro_ctrl = ctrl_slash(ed);
    let ro_ctrl_open = rows(ed).is_some();
    ed.view().set_editable(true);
    r.check(
        "`/` in a sentence, after text, on a blank line in a code block, and in a read-only note opens nothing; Ctrl+/ there opens nothing either (ED-13)",
        !mid && !after && !code && !ro_slash && !ro && ro_ctrl && !ro_ctrl_open,
        || format!("mid {mid}, after {after}, code {code}, read-only {ro_slash}/{ro}, ctrl {ro_ctrl}/{ro_ctrl_open}"),
    );
}

fn filtering(ed: &LiveEditor, r: &mut Report) {
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/warn");
    let shown = rows(ed);
    let taken = key(ed, Key::Return);
    let text = ed.text();
    let picker = ed.callout_picker();
    let undone = undo(ed);
    r.check(
        "typing after `/` filters the menu: `/warn` offers Warning Callout, selected; Enter inserts a Warning callout with no picker, one undo back to `/warn` (ED-13, ED-15)",
        shown == Some((vec!["Warning Callout".into()], Some(0)))
            && taken
            && text == "a\n\n> [!warning] Warning\n> \n\nb\n"
            && picker.is_none()
            && undone == "a\n/warn\nb\n",
        || format!("{shown:?}; taken {taken}: {text:?} picker {picker:?}; undone {undone:?}"),
    );

    // Several match: the best is selected; Backspace widens the filter.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/list");
    let lists = rows(ed);
    typ(ed, "x");
    let none = rows(ed);
    let enter = key(ed, Key::Return);
    let closed = rows(ed).is_none();
    r.check(
        "`/list` shows the three lists, Bulleted selected; with nothing matching the menu shows \"No matches\" and nothing selected, and Enter closes it and goes on (ED-13)",
        lists
            == Some((
                vec![
                    "Bulleted List".into(),
                    "Numbered List".into(),
                    "Task List".into(),
                ],
                Some(0),
            ))
            && none == Some((vec!["No matches".into()], None))
            && !enter
            && closed,
        || format!("{lists:?}; {none:?}; enter taken {enter}, closed {closed}"),
    );
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/listx");
    backspace(ed);
    let back = rows(ed).map(|(r, _)| r.len());
    backspace(ed);
    backspace(ed);
    backspace(ed);
    backspace(ed);
    let all = rows(ed).map(|(r, _)| r.len());
    backspace(ed);
    let gone = rows(ed).is_none() && !ed.insert_menu_shown();
    r.check(
        "Backspace edits the `/query` and the menu follows it; Backspace over the `/` closes it (ED-13)",
        back == Some(3) && all == Some(10) && gone && ed.text() == "a\n\nb\n",
        || format!("{back:?} {all:?} closed {gone}, {:?}", ed.text()),
    );
}

/// Enter on each item in turn (Down to it), from a `/` on a blank line
/// between two paragraphs.
fn each_item(ed: &LiveEditor, r: &mut Report) {
    let want: [(&str, (i32, i32)); 5] = [
        ("a\n\n## \n\nb\n", (2, 3)),
        ("a\n\n- \n\nb\n", (2, 2)),
        ("a\n\n1. \n\nb\n", (2, 3)),
        ("a\n\n- [ ] \n\nb\n", (2, 6)),
        ("a\n\n> \n\nb\n", (2, 2)),
    ];
    let mut bad = Vec::new();
    for (n, (text, at)) in want.iter().enumerate() {
        fresh(ed, "a\n\nb\n", Pos::new(1, 0));
        typ(ed, "/");
        for _ in 0..n {
            key(ed, Key::Down);
        }
        key(ed, Key::Return);
        let got = (ed.text(), cursor(ed));
        let undone = undo(ed);
        if got != (text.to_string(), *at) || undone != "a\n/\nb\n" {
            bad.push(format!("{}: {got:?}, undone {undone:?}", ITEMS[n]));
        }
    }
    r.check(
        "Enter inserts each Text item (Heading, lists, Task List, Quote) in place of the `/`, blank lines around it, the cursor after its marker, one undo step (ED-13)",
        bad.is_empty(),
        || bad.join("; "),
    );

    // Table (Down 5): B6's table, "Column 1" selected.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/");
    for _ in 0..5 {
        key(ed, Key::Down);
    }
    key(ed, Key::Return);
    let table = ed.text();
    let sel = ed
        .buffer()
        .selection_bounds()
        .map(|(s, e)| ed.buffer().text(&s, &e, true).to_string());
    let table_undone = undo(ed);
    // Callout (Down 6, wrapping up from the top: Up 4).
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/");
    for _ in 0..4 {
        key(ed, Key::Up);
    }
    key(ed, Key::Return);
    pump(60);
    let callout = ed.text();
    let picker = ed.callout_picker();
    let callout_undone = undo(ed);
    r.check(
        "Enter on Table inserts B6's table with \"Column 1\" selected; on Callout (Up wraps to it) a Note callout with the type picker open; each one undo step back to the `/` (ED-13, ED-14, ED-15)",
        table.starts_with("a\n\n| Column 1 | Column 2 | Column 3 |\n")
            && table.ends_with("|\n\nb\n")
            && sel.as_deref() == Some("Column 1")
            && table_undone == "a\n/\nb\n"
            && callout == "a\n\n> [!note] Note\n> \n\nb\n"
            && picker.is_some()
            && callout_undone == "a\n/\nb\n",
        || format!("{table:?} {sel:?} {table_undone:?}; {callout:?} {picker:?} {callout_undone:?}"),
    );

    // Code Block (filtered) and Divider (a click on its row).
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/code");
    key(ed, Key::Return);
    let code = (ed.text(), cursor(ed));
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/");
    ed.click_insert_row(8);
    ed.reparse_now();
    let divider = (ed.text(), cursor(ed));
    let divider_undone = undo(ed);
    r.check(
        "Code Block puts an empty fenced block with the cursor on its info string; a click on Divider puts `---` with the cursor on the line after it; one undo step (ED-13)",
        code == ("a\n\n```\n```\n\nb\n".into(), (2, 3))
            && divider == ("a\n\n---\n\n\nb\n".into(), (3, 0))
            && divider_undone == "a\n/\nb\n",
        || format!("{code:?}; {divider:?} {divider_undone:?}"),
    );

    // Blank lines: a divider under a paragraph, at the top of a note; in
    // a CRLF note.
    fresh(ed, "a\n", Pos::new(1, 0));
    typ(ed, "/div");
    key(ed, Key::Return);
    let under = (ed.text(), cursor(ed));
    fresh(ed, "", Pos::new(0, 0));
    typ(ed, "/div");
    key(ed, Key::Return);
    let top = (ed.text(), cursor(ed));
    let front = ed.with_model(|m| m.front_matter.is_none());
    fresh(ed, "a\r\n\r\nb\r\n", Pos::new(1, 0));
    ed.set_newline("\r\n");
    typ(ed, "/div");
    key(ed, Key::Return);
    let crlf = ed.text();
    ed.set_newline("\n");
    r.check(
        "a divider under a paragraph gets a blank line first (no heading underline), at the top of a note too (no front matter); in a CRLF note the block's lines end in CRLF (ED-13, FILE-01)",
        under == ("a\n\n---\n".into(), (3, 0))
            && top == ("\n---\n".into(), (2, 0))
            && front
            && crlf == "a\r\n\r\n---\r\n\r\n\r\nb\r\n",
        || format!("{under:?}; {top:?} front matter none {front}; {crlf:?}"),
    );
}

fn closing(ed: &LiveEditor, r: &mut Report) {
    // Esc leaves the typed text and changes nothing.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/ta");
    let mut taken = false;
    let n = changes(ed, || taken = key(ed, Key::Escape));
    let closed = rows(ed).is_none() && !ed.insert_menu_shown();
    // Typing on after Esc doesn't bring it back.
    typ(ed, "b");
    let stays = rows(ed).is_none();
    r.check(
        "Esc closes the menu and leaves `/ta` as typed, with no change; typing on doesn't reopen it (ED-13, FILE-03)",
        taken && n == 0 && closed && stays && ed.text() == "a\n/tab\nb\n",
        || format!("taken {taken}, {n} changes, closed {closed}, stays {stays}, {:?}", ed.text()),
    );

    // A cursor move off the `/query`, and a load, close it.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/he");
    ed.place_cursor(Pos::new(0, 0));
    settle(ed);
    let moved = rows(ed).is_none();
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/he");
    ed.load("a\n/he\nb\n");
    ed.place_cursor(Pos::new(1, 3));
    settle(ed);
    let loaded = rows(ed).is_none();
    // A key that isn't the menu's goes on to the text: Left keeps it open
    // while the cursor is still after the `/`.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    typ(ed, "/he");
    let left = key(ed, Key::Left);
    ed.place_cursor(Pos::new(1, 2));
    settle(ed);
    let open = rows(ed).is_some();
    r.check(
        "moving the cursor off the `/query` or loading closes the menu; a key it doesn't use goes on, and it stays open while the cursor is after the `/` (ED-13)",
        moved && loaded && !left && open,
        || format!("moved {moved}, loaded {loaded}, left taken {left}, open {open}"),
    );
}

fn keyed(ed: &LiveEditor, r: &mut Report) {
    // Ctrl+/ on a line with text: the block after it.
    fresh(ed, "a\nb\n", Pos::new(0, 1));
    let taken = ctrl_slash(ed);
    let shown = rows(ed);
    let on_screen = ed.insert_menu_shown();
    let unchanged = ed.text() == "a\nb\n";
    let enter = key(ed, Key::Return);
    let text = ed.text();
    let at = cursor(ed);
    let undone = undo(ed);
    let want: Vec<String> = ITEMS.iter().map(|s| s.to_string()).collect();
    r.check(
        "Ctrl+/ on a line with text opens the menu there, changing nothing; Enter puts the heading on a new line after it, blank lines around it; one undo (ED-13, §14)",
        taken
            && shown == Some((want, Some(0)))
            && on_screen
            && unchanged
            && enter
            && text == "a\n\n## \n\nb\n"
            && at == (2, 3)
            && undone == "a\nb\n",
        || format!("taken {taken} {shown:?} on screen {on_screen} unchanged {unchanged}; enter {enter}: {text:?} {at:?}; undone {undone:?}"),
    );

    // Esc, and any other key, close it with no change; Ctrl+/ isn't
    // select-all, Ctrl+A isn't the editor's.
    fresh(ed, "a\nb\n", Pos::new(0, 1));
    let mut esc = false;
    let n = changes(ed, || {
        ctrl_slash(ed);
        esc = key(ed, Key::Escape);
    });
    let esc_closed = rows(ed).is_none();
    ctrl_slash(ed);
    let letter = ed.key_press(Key::x, Mods::empty());
    let letter_closed = rows(ed).is_none();
    let ctrl_a = ed.key_press(Key::a, Mods::CONTROL_MASK);
    let divide = ed.key_press(Key::KP_Divide, Mods::CONTROL_MASK);
    pump(60);
    let divide_open = rows(ed).is_some();
    key(ed, Key::Escape);
    r.check(
        "after Ctrl+/, Esc closes the menu with no change at all, and any other key closes it and goes on; the editor takes Ctrl+/ and Ctrl+KP_Divide (which opens it too) and leaves Ctrl+A to GTK's select-all (ED-13, FILE-03, §14; that real keys select all is the container run's)",
        esc && n == 0 && esc_closed && !letter && letter_closed && !ctrl_a && divide && divide_open,
        || format!("esc {esc}, {n} changes, closed {esc_closed}; letter {letter} closed {letter_closed}; ctrl+a taken {ctrl_a}; divide {divide} open {divide_open}"),
    );

    // A `/` that never reaches the text (an input method that doesn't
    // commit it) leaves a session waiting, not shown: Ctrl+/ then opens
    // the menu at once.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.key_press(Key::slash, Mods::empty());
    settle(ed);
    let waiting = rows(ed).is_some() && !ed.insert_menu_shown();
    let once = ctrl_slash(ed) && ed.insert_menu_shown() && rows(ed).is_some();
    key(ed, Key::Escape);
    r.check(
        "with a `/` session still waiting for its `/`, one Ctrl+/ opens the menu (ED-13)",
        waiting && once,
        || format!("waiting {waiting}, opened at once {once}"),
    );

    // Where no block can go: a code block, a table.
    fresh(ed, "```\ncode\n```\n", Pos::new(1, 2));
    let code = ctrl_slash(ed);
    let code_open = rows(ed).is_some();
    fresh(ed, "| a | b |\n|---|---|\n| 1 | 2 |\n", Pos::new(2, 2));
    let table = ctrl_slash(ed);
    let table_open = rows(ed).is_some();
    ed.key_press(Key::Escape, Mods::empty());
    r.check(
        "Ctrl+/ in a code block or a table is taken but opens nothing (ED-13)",
        code && !code_open && table && !table_open,
        || format!("code {code}/{code_open}, table {table}/{table_open}"),
    );

    // LiveEditor::open_insert_menu, Insert…'s way in.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    let opened = ed.open_insert_menu();
    pump(60);
    let shown = ed.insert_menu_shown();
    let focused = ed.view().is_focus();
    key(ed, Key::Escape);
    let closed = rows(ed).is_none();
    r.check(
        "Insert… (`open_insert_menu`) opens the menu at the cursor, the editor focused, and Esc closes it (ED-13)",
        opened && shown && focused && closed,
        || format!("opened {opened}, shown {shown}, focused {focused}, closed {closed}"),
    );
}

/// Image…: the chosen file is attached in place of the `/query` (ED-18),
/// as one undo step.
fn image(ed: &LiveEditor, r: &mut Report) {
    let tmp = std::env::temp_dir().join(format!("burrow-insert-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let vault = tmp.join("vault");
    let outside = tmp.join("outside");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let pic = outside.join("pic.png");
    std::fs::write(&pic, b"not really a png").unwrap();
    let note = vault.join("n.md");
    let t = AttachTarget {
        vault: vault.clone(),
        note: note.clone(),
        folder: attach::folder_for(&vault, &note, "attachments", None),
    };
    ed.set_attach_target(Box::new(move || Some(t.clone())));
    let doc = outside.join("doc.pdf");
    std::fs::write(&doc, b"%PDF-1.4").unwrap();
    // From `/` on the blank line between two paragraphs: the link is a
    // block, with blank lines around it, as every menu item (§20).
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.set_insert_picks(vec![gio::File::for_path(&pic)]);
    typ(ed, "/ima");
    let taken = key(ed, Key::Return);
    let changed = wait_for(3000, || !ed.text().contains("/ima"));
    let text = ed.text();
    let at = cursor(ed);
    let copied = vault.join("attachments/pic.png").exists();
    let undone = undo(ed);
    // From Ctrl+/ on a line with text (Up wraps to Image…): after it.
    // (The copy is cleared first, or it would be named "pic 1.png".)
    let _ = std::fs::remove_dir_all(vault.join("attachments"));
    fresh(ed, "a\nb\n", Pos::new(0, 1));
    ed.set_insert_picks(vec![gio::File::for_path(&pic)]);
    ctrl_slash(ed);
    key(ed, Key::Up);
    key(ed, Key::Return);
    wait_for(3000, || ed.text() != "a\nb\n");
    let keyed = ed.text();
    // A file that isn't an image (All Files) is placed the same way.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.set_insert_picks(vec![gio::File::for_path(&doc)]);
    typ(ed, "/ima");
    key(ed, Key::Return);
    wait_for(3000, || !ed.text().contains("/ima"));
    let other = ed.text();
    ed.set_attach_target(Box::new(|| None));
    let _ = std::fs::remove_dir_all(&tmp);
    r.check(
        "Image… attaches the chosen file (copied into the attachments folder) in place of the `/query` as a block with blank lines around it, the cursor after it, one undo step back to the `/query`; from Ctrl+/ on a line with text it goes after the line; a file that isn't an image is placed the same way (ED-13, ED-18, §20)",
        taken
            && changed
            && text == "a\n\n![](<attachments/pic.png>)\n\nb\n"
            && at == (2, 26)
            && copied
            && undone == "a\n/ima\nb\n"
            && keyed == "a\n\n![](<attachments/pic.png>)\n\nb\n"
            && other == "a\n\n[doc.pdf](<attachments/doc.pdf>)\n\nb\n",
        || format!("taken {taken}, changed {changed}: {text:?} at {at:?} copied {copied}; undone {undone:?}; keyed {keyed:?}; other {other:?}"),
    );
}
````

Register it and run it after the callout checks:

```diff
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index 2fff02d..14b3f05 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -159,6 +159,8 @@ pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -
     ed.load(original);
     super::callout::run(ed, &mut r);
     ed.load(original);
+    super::insert_menu::run(ed, &mut r);
+    ed.load(original);
     r
 }
 
diff --git a/crates/burrow/src/dev/mod.rs b/crates/burrow/src/dev/mod.rs
index 8960a2d..5e4da20 100644
--- a/crates/burrow/src/dev/mod.rs
+++ b/crates/burrow/src/dev/mod.rs
@@ -7,6 +7,7 @@ pub mod bench;
 pub mod bindings;
 pub mod callout;
 pub mod fidelity;
+pub mod insert_menu;
 pub mod nav;
 pub mod spell;
 pub mod tables;
```

- [ ] **Step 9: Spec §20, audit rows, POTFILES and the pot**

```diff
diff --git a/docs/editor-notes.md b/docs/editor-notes.md
index cdfba11..1a7d22c 100644
--- a/docs/editor-notes.md
+++ b/docs/editor-notes.md
@@ -14,7 +14,9 @@ GtkSourceView 5.22.0, is at the end of this file. Against Burrow's shortcuts:
 
 | Burrow shortcut (§14) | Built-in binding on the view | Resolution | Milestone |
 |---|---|---|---|
-| Ctrl+/ (insert menu) | `select-all` (also Ctrl+KP_Divide) | Override in the capture phase, as ED-13 says; Ctrl+A still selects all | 7 |
+| Ctrl+/ (insert menu) | `select-all` (also Ctrl+KP_Divide) | Overridden in the capture phase, first among the editor's keys (`editor/insert_menu.rs`): Ctrl+/ and Ctrl+KP_Divide (with or without Shift, for layouts where `/` is shifted) are always taken, opening the menu or, where no block can go, ringing the bell, so `select-all` never runs; Ctrl+A still selects all. Insert… in the main menu shows Ctrl+/ but isn't an accelerator, so Ctrl+/ in an entry still selects all. Fidelity check "after Ctrl+/, Esc closes the menu …" | 7 |
+| `/` on a blank line (insert menu, ED-13) | none (the view types it) | Capture phase, only when the typed character is `/`: never taken, so the `/` is typed as usual; on a blank line outside code, a table and the front matter the menu opens under it | 7 |
+| Up, Down, Enter, Esc while the insert menu shows (ED-13) | arrows move the cursor; Enter commits a line break | Capture phase, first among the editor's keys (after the link popup's), only while the menu shows. After a `/`, other keys go on and edit the `/query`; opened from Ctrl+/ or Insert…, any other key closes it and goes on; modifier keys leave it open. With "No matches" Enter closes it and goes on | 7 |
 | Ctrl+Shift+X (strikethrough) | GtkSourceView `change-number` (−1) | Overridden in the capture phase (`editor/writing.rs`); always taken, even when it changes nothing, so `change-number` never runs. Fidelity check "Ctrl+Shift+X never reaches GtkSourceView's change-number" | 7 |
 | Alt+Left / Alt+Right (back / forward, NAV-07) | GtkSourceView `move-words` (−1 / +1) | The view handles the key before a window shortcut sees it. Claim Alt+Left/Right in a capture-phase controller on the window | 3 |
 | Ctrl+Enter (toggle task) | none | Handled by the editor in the capture phase (Task 14) | 2 |
@@ -55,6 +57,7 @@ Built-in bindings to keep, but know about:
 | Completion (Ctrl+Space) | Inert (no providers); process survived | Binding list; `drive.sh`; Burrow uses its own popovers |
 | Clicks in text, drag selection | Safe (the spike), and with ED-04's deferral | Spike, `drive.sh` |
 | Hover providers, gutters, space drawing | Not used | Never enabled |
+| Insert menu (ED-13) | **Burrow's own** `GtkPopover`, pointed at the `/` or the cursor with `cursor_locations` (`LiveView::pos_rect`, G1); its rows take their own clicks, and nothing maps a point to a text position | Fidelity checks "`/` at the start of an empty line opens B5's menu …" and "a click on Divider …" (milestone 7) |
 | Callout icon clicks (ED-15) | **Burrow's own:** `LiveView::callout_icon_at` compares the pointer with the drawn icons' rectangles (from `cursor_locations` of each title's start), so a click on the hidden `> [!type]` before the title never reaches a GTK position look-up; the press is claimed before the text view sees it | Fidelity checks "a click on a callout's icon reopens the picker …" and "a press beside a callout's icon … isn't the icon's" (milestone 7) |
 | `GtkSourceSearchContext` | **Not used** since 2026-11-27 (find matches with Burrow's matcher, §20). **Safe** (2026-11-26): it walks buffer iterators only; the view's search hooks use `gtk_text_view_get_line_at_y` | Source read and Xvfb run, below (milestone 6, ED-21) |
 | libspelling menu and word-at-pointer | **Safe** (2026-11-28): libspelling 0.4.11 calls no `gtk_text_view_*` function; it corrects the word at the cursor. Its sample moves the cursor to a right-click with `get_iter_at_location`; Burrow uses its own hit-test (`LiveView::iter_at_point`) | Source read and Xvfb runs, below (milestone 7, ED-22) |
@@ -336,6 +339,21 @@ lines count as 0 px tall) and G10 (`scroll_to_iter` lands short).
   counts. Spacing that belongs below a line is `pixels-above-lines` on the
   next one. The fidelity pointer sweep checks it.
 
+## GTK behaviours found in milestone 7
+
+- **`gtk_image_set_from_icon_name` with the same name isn't free.** It
+  clears the image and queues a resize, and GTK then looks the icon up
+  again, re-checking the icon theme's search folders. Every edit re-binds
+  the overlays on screen (`unbind_overlays`), and the image placeholders
+  set their icon each time: about 22 icon-name changes a keystroke on
+  long-5000 (the bench counts them now, and must see 0). Fixed in
+  `overlays::fill` by setting only a changed name or label, and by giving
+  each image back the slot that already shows it. Measured: with Burrow's
+  icon folder in the search path, three release bench runs had keystroke
+  p95 18.8–20.0 ms before; six after the fix, 10.7–11.8 ms.
+- **`IconTheme::theme_name` per draw** allocates and reads GtkSettings: the
+  callout icon cache is emptied from the theme's `changed` signal instead.
+
 ## Rule: re-parse before reading the model in a handler
 
 The model (elements, widgets, front matter) is re-parsed at `HIGH_IDLE`
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index aa63d2c..3094348 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -2333,6 +2333,46 @@ with rabbit ears, in `design/icon/`).
     `dialog-error-symbolic`, in the picker as in the text (ED-07), not B7's
     outlined "!".
   - **Read-only views** insert no callout and open no picker.
+- **The insert menu** (controller, Task 1 review, ED-13, §14):
+  - **Where `/` opens it:** on a blank line (empty, or only spaces and
+    tabs), except in a code block, a table or the front matter, shown or
+    hidden. The `/` is always typed as usual; the menu opens once it is in
+    the text.
+  - **The query** is the rest of the `/`'s line. The menu closes when the
+    `/` goes, the cursor leaves the `/query` (moving within it keeps it
+    open), focus leaves, or the note loads or reloads.
+  - **Nothing matching** shows a "No matches" row that can't be chosen;
+    Enter then closes the menu and makes its line break, and typing on can
+    bring matches back.
+  - **Filtering** keeps B5's order and group captions, and selects the
+    best match. A callout type is offered (after Callout) only when its own
+    name matches, so `/call` lists Callout alone.
+  - **Ctrl+/ and Insert…** open it at the cursor with nothing to filter:
+    "Type to filter" is hidden, and any key but Up, Down, Enter and Esc
+    closes it and goes on, as the Callout Type picker does. Where no block
+    can go (a code block, a table, the front matter, a read-only note) they
+    open nothing and ring the error bell; Ctrl+/ is still taken, so it never
+    selects all.
+  - **Ctrl+/ isn't an application accelerator** (§14 scopes it to the
+    editor): Insert… shows it, as Rename Note… shows F2, and in an entry
+    Ctrl+/ still selects all. Ctrl+KP_Divide and a shifted `/` count.
+  - **Code Block** inserts an opening and a closing fence with the cursor
+    on the info string. **Divider** inserts `---` and a line after it with
+    the cursor; between two paragraphs that leaves the cursor's line and a
+    blank line before the next one, so the typing there stays apart from
+    it (an empty cursor line stays if nothing is typed).
+  - **Icons:** Adwaita's for the lists, Task List, Callout (B5's triangle)
+    and Image…; Burrow's own for Heading, Quote, Table, Code Block and
+    Divider. A callout type the filter offers has the editor's icon for it,
+    in its colour.
+  - **Image…** chooses one file or several, in a chooser titled "Insert
+    Image" with an Insert button, offering **images first and all files as
+    a second filter** (Ben: other files are attached too). Cancelled, the
+    `/query` stays. The files are attached as ED-18 says (copied in from
+    outside the vault, linked in place inside it), but **the links are a
+    block like the menu's others**: they replace the `/query` with ED-13's
+    blank lines around them, or go on a new line after a line with text,
+    whatever the files' type. Drops and pastes keep ED-18's placement.
 
 ## 21. Revision history
 
diff --git a/po/POTFILES b/po/POTFILES
index e6db9e4..ec96433 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -32,3 +32,4 @@ crates/burrow/src/properties/suggest.rs
 crates/burrow/src/app/window/find_bar.rs
 crates/burrow/src/editor/attach.rs
 crates/burrow/src/editor/callout.rs
+crates/burrow/src/editor/insert_menu.rs
```

Run: `sh tools/i18n/update-pot.sh`
Expected: `po/burrow.pot: 235 entries (including the header)`; new msgids
"Insert…", "Heading", "Bulleted List", "Numbered List", "Task List",
"Quote", "Table", "Callout", "{type} Callout", "Code Block", "Divider",
"Image…", "Type to filter", "Blocks", "Images", "All Files", "Insert
Image".

- [ ] **Step 10: Verify**

Run:
```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
export BURROW_XVFB_CONTAINER=burrow-m7-draft
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md
tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md
```
Expected: 1134 tests pass; clippy and fmt clean; fidelity **351 PASS / 0
FAIL**, the 18 new lines starting "`/` at the start of an empty line opens
B5's menu" through "Image… attaches the chosen file in place of the
`/query`"; the log's only warnings are the container's (portal, enchant
plugins, MESA, `gdk_frame_timings_submitted`). Run the bench six
times: each prints 18 PASS / 0 FAIL, keystroke p95 about 11 ms, and `PASS
PERF-01 keystrokes set no image placeholder icon (0 set over 20
keystrokes)`.

Container screenshots (look at each next to `design/mockups/B5-Insert-menu.png`
or `D4-Main-menu.png`). A throwaway vault:
```sh
rm -rf target/t1-vault && mkdir -p target/t1-vault/Homelab
cat > "target/t1-vault/Homelab/Home server setup.md" <<'EOF'
Running on the old ThinkPad in the hall cupboard. Backups go to the [[NAS]] every night, and the VLAN layout is in [[Network notes|the network notes]]. #homelab



> [!warning] Static IP
> The router forgets DHCP reservations after a firmware update. Check the reservation after every update.
EOF
printf 'The NAS.\n' > target/t1-vault/Homelab/NAS.md
printf 'VLANs.\n' > "target/t1-vault/Homelab/Network notes.md"
tools/xvfb/app.sh t1-app "wait 3; click 400,222; type /; wait 1; shot t1-b5-light; key Escape; key BackSpace; click 932,28; wait 1; shot t1-d4-menu" target/t1-vault
BURROW_APP_ENV="ADW_DEBUG_COLOR_SCHEME=prefer-dark" tools/xvfb/app.sh t1-dark "wait 3; click 400,222; type /; wait 1; shot t1-b5-dark; type warn; wait 0.5; shot t1-warn-dark" target/t1-vault
```
- `t1-b5-light`, `t1-b5-dark`: B5's menu under the `/`: "Text" over
  Heading (selected, `#`), Bulleted List (`-`), Numbered List (`1.`), Task
  List (`[ ]`), Quote (`>`); a rule; "Blocks" over Table, Callout, Code
  Block (```` ``` ````), Divider (`---`), Image…; the footer `↑↓` Choose,
  `Enter` Insert, Type to filter. Rows 34 px apart, the popover about
  300 px wide. Xvfb has no compositor: no arrow, shadow or rounded corners.
- Filtering, real app: `tools/xvfb/app.sh t1-fix "wait 3; click 400,222; type /lizz; wait 0.5; shot t1-fix-none; key BackSpace; key BackSpace; wait 0.5; shot t1-fix-li" target/t1-vault`:
  "No matches" alone, no caption; then the three lists under "Text",
  "Li" highlighted, Bulleted List selected.
- `t1-warn-dark`: only "Warning Callout" under "Blocks", "Warn"
  highlighted in the accent colour, its icon in the warning colour.
- `t1-d4-menu`: Insert… with Ctrl+/ above Rename Note… F2, as D4.

Insert… from the main menu, Ctrl+/, and a note built with the keyboard
only (real keys through xdotool):
```sh
tools/xvfb/app.sh t1-app2 "wait 3; click 400,222; click 932,28; wait 1; click 855,157; wait 1; shot t1-insert-open; key Escape" target/t1-vault
tools/xvfb/app.sh t1-app3 "wait 3; click 400,222; key ctrl+slash; wait 0.5; key Return; type Services; key Return; type /task; key Return; type Install Fedora; key Return; type Set up Tailscale; key Return; key Return; type /tab; key Return; wait 0.5; key Escape; wait 0.5; type /div; wait 0.5; key Return; type /code; key Return; type bash; key Return; type podman ps; wait 3; shot t1-built; sh cat 'Homelab/Home server setup.md'; key ctrl+a; wait 0.5; shot t1-ctrl-a" target/t1-vault
```
- `t1-insert-open`: the menu at the cursor, without "Type to filter".
- `t1-built`, and the file printed:
  ````
  Running on … #homelab

  ## Services

  - [ ] Install Fedora
  - [ ] Set up Tailscale

  | Column 1 | Column 2 | Column 3 |
  |----------|----------|----------|
  |          |          |          |

  ---

  ```bash
  podman ps
  ```

  > [!warning] Static IP
  > …
  ````
- `t1-ctrl-a`: Ctrl+A selects the whole note.

Image… (the dialog is xdg-desktop-portal-gtk's in the container, so it is
found by its title):
```sh
mkdir -p target/t1 && cp shots/t1-b5-light.png target/t1/pic.png   # any image, under /src
tools/xvfb/app.sh t1-image3 "wait 3; click 400,222; type /ima; key Return; wait 2; sh DISPLAY=:99 xdotool search --onlyvisible --name Insert | head -1 > /tmp/dlg; sh DISPLAY=:99 xdotool windowsize \$(cat /tmp/dlg) 1000 700; wait 1; click 945,630; wait 1; shot t1-image-filters; key Escape; wait 0.5; sh DISPLAY=:99 xdotool windowfocus \$(cat /tmp/dlg); sh DISPLAY=:99 xdotool key ctrl+l; wait 0.5; sh DISPLAY=:99 xdotool type /src/target/t1/pic.png; sh DISPLAY=:99 xdotool key Return; wait 3; shot t1-image-block; sh cat 'Homelab/Home server setup.md'" target/t1-vault
```
- `t1-image-filters`: "Insert Image", the filter list Images (default)
  then All Files, an Insert button.
- `t1-image-attached` (here `t1-image-block`), and the file:
  `![](<../attachments/pic.png>)` in place of `/ima`, a blank line before
  and after it, the image showing; `attachments/pic.png` in the vault.
- Cancelling the dialog (`key Escape` instead) leaves `/ima` in the file.

Finally `tools/xvfb/down.sh`.


- [ ] **Step 11: Commit**

The review's fixes were a second commit; reproducing both at once, one
commit with the first message is fine. As built:

```sh
git add -A
git commit -F - <<'EOF'
feat: the insert menu (ED-13)

- burrow_core::insert: the ten items in B5's groups with their Markdown
  shortcuts, the fuzzy filter (a callout type's name offers that type:
  /warn gives Warning Callout), and each simple block's text and cursor,
  placed with edit::place_block's blank-line rules; with tests.
- editor/insert_menu.rs: B5's popover (view!), opened by `/` on a blank
  line outside code, tables and front matter (checked only when the typed
  character is `/`), by Ctrl+/ over GtkTextView's select-all, and by
  LiveEditor::open_insert_menu. Up/Down/Enter/Esc go to it from the
  capture-phase keys; typing filters the /query; "No matches" when
  nothing does. A choice replaces the /query with the block as one undo
  step, through insert_table, insert_callout and Image… (a file dialog,
  images then all files, attached as ED-18 does).
- Main menu: Insert… (win.insert, Ctrl+/ shown), on while the note shown
  can be edited. Pane::attach_files gives way to can_insert,
  connect_can_insert and open_insert_menu.
- Icons for Heading, Quote, Table, Code Block and Divider; CSS; the dev
  window adds Burrow's icons for --dev-open only.
- 17 fidelity checks; POTFILES and the pot; binding and G2 audit rows.

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>
EOF
```
then, for the review fixes:
```sh
git commit -F - <<'EOF'
fix: Task 1 review fixes; no icon look-ups per keystroke, Image… as a block (ED-13, PERF-01, §20)

- PERF-01: every edit re-binds the overlays on screen, and the image
  placeholders set their icon name each time (about 22 sets a keystroke on
  long-5000), so GTK looked the icons up again and re-checked the theme's
  folders. fill now sets only a changed icon name or label, and each image
  goes back to the slot that already shows it. The bench counts the sets
  during timed keystrokes and must see 0.
- The dev window adds Burrow's icon folder in every mode again, as the app
  does (both through add_source_icons, only when the folder exists).
- The callout icon cache empties on the icon theme's changed signal
  instead of reading the theme's name on every draw.
- Image… from the insert menu places its links as a block with ED-13's
  blank lines (Spot::block); drops and pastes keep ED-18's placement.
- The menu's rows are made once and shown, hidden and re-highlighted per
  query; "No matches" has no caption.
- Ctrl+/ opens the menu at once when a `/` session is still waiting.
- Fidelity: Image… placement, the waiting session; the Ctrl+/ check no
  longer claims what key_press can't show.
- Spec §20: the insert menu's decisions, the chooser's filter order and
  the Image… placement rule.

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>
EOF
```
and the re-review's minors:
```sh
git commit -F - <<'EOF'
fix: Task 1 re-review minors; bench counter, icon cache borrows (PERF-01)

- overlays: image_states keeps its doc comment; image_slot_icons has one.
- bench: the icon-set counter also covers slots made during a timed
  keystroke, and the output says the pre-scroll warms the layout.
- view: the callout icon cache isn't borrowed across lookup_icon, and the
  theme's changed handler uses try_borrow_mut.

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>
EOF
```
(Use your own harness's `Co-Authored-By` line.)

### Task 2: Tables: insertion and keyboard helpers

**Requirements:** ED-14 (a header row plus one empty row, three columns,
"Column 1" selected; Tab, Shift+Tab, Enter, Ctrl+Shift+Enter and Esc inside
tables, in the capture phase; columns re-aligned when the cursor leaves the
table, only if its text changed during that visit, as one undo step; the hint
bar popover while a just-inserted table is edited, board **B6**), ED-12 (the
grid and the monospace reveal, unchanged), ED-13 (blank lines around an
inserted block), FILE-01 (new rows take the note's line ending), FILE-03
(moving through a table never writes: a fidelity check), §14 (binding
audit), §15 (copy through gettext), and §20's entries recorded with this
task: cells split at every unescaped pipe, code included (GFM, as the grid
shows them), the table helpers' rules, and blocks at the top of a note.

**Files:**
- Create: `crates/burrow-core/src/table.rs` (+ 18 unit tests): a row's cells
  (split at every pipe not escaped with `\|`, as GFM does; the first line
  from the model's start column, so a list marker or `>` stays), the cell at
  a column, display width, next/previous/lower cell, a new row, a new
  column, re-alignment, the inserted table.
- Modify: `crates/burrow-core/src/markdown/model.rs` and `markdown/parse.rs`
  (`Widget::Table::start_col`), `crates/burrow-core/tests/markdown.rs` (one
  test, one pattern).
- Create: `crates/burrow/src/editor/tables.rs`: the table keys, the visit and
  its re-alignment, the hint bar (declared with `view!`),
  `LiveEditor::insert_table`.
- Create: `crates/burrow/src/dev/tables.rs`: 18 fidelity checks.
- Modify: `crates/burrow-core/src/edit.rs` (`place_block`, `Placed`, one
  test), `crates/burrow-core/src/lib.rs`, `crates/burrow/src/editor/mod.rs`
  (the `tables` field, its dispose, the visit calls in `update_active`,
  `load`, `replace_keeping_position`, `apply_edits`, the focus-leave handler
  and the position idle), `crates/burrow/src/editor/restyle.rs` (one call at
  the end of `reparse_now`), `crates/burrow/src/editor/writing.rs`
  (`table_key` hands the key to `tables.rs`; `line_text` and `splice_lines`
  become `pub(super)`), `crates/burrow/src/dev/writing.rs` (Task 4's two
  table checks now expect ED-14's keys), `crates/burrow/src/dev/args.rs` and
  `dev/window.rs` (`--insert-table`), `dev/mod.rs`, `dev/fidelity.rs` (one
  call), `crates/burrow/src/style.css` (`popover.table-hints`),
  `docs/editor-notes.md` (§14 audit rows),
  `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§20 entries),
  `po/POTFILES`, `po/burrow.pot`.

**Interfaces:**
```rust
// burrow_core::table
pub struct Cell { pub slot: Range<usize>, pub text: Range<usize> }
impl Cell { pub fn target(&self) -> Range<usize>; }
pub enum Align { None, Left, Center, Right }
pub fn row_start(line: &str) -> usize;
pub fn cells(line: &str) -> Vec<Cell>;            // a row after the first
pub fn cells_from(line: &str, start: usize) -> Vec<Cell>;
pub fn cell_at(cells: &[Cell], col: usize) -> usize;
pub fn width(s: &str) -> usize;
pub fn align(lines: &[&str], first_col: usize) -> Vec<LineSplice>;
pub enum Key { Next, Previous, Down, AddColumn }
pub struct Step { pub splices: Vec<LineSplice>, pub line: usize, pub select: Range<usize> }
pub fn step(lines: &[&str], first_col: usize, line: usize, col: usize, key: Key) -> Option<Step>;
pub struct NewTable { pub text: String, pub select: Range<usize> }
pub fn new_table(headers: &[&str]) -> NewTable;
// burrow_core::markdown::Widget::Table gains `start_col: i32`
// burrow_core::edit (for Tasks 1 and 3 too)
pub struct Placed { pub splice: Splice, pub block_at: usize }
pub fn place_block(prev: Option<&str>, line: &str, next: Option<&str>, block: &str) -> Placed;
// editor
impl LiveEditor {
    pub fn insert_table(&self);        // contract with Task 1, as briefed
    pub fn table_hint_shown(&self) -> bool; // tests
    pub fn in_table_visit(&self) -> bool;   // tests
}
// Inner (editor/tables.rs): table_at_cursor, table_command, track_table,
// forget_table_visit, end_table_hint, place_table_hint (pub(super))
```

**Verification:** container-verified. `cargo test --workspace` 1121 pass;
clippy and fmt clean; fidelity r1 **319 PASS / 0 FAIL** (301 before, 18
new); release bench on long-5000 17 PASS / 0 FAIL twice (keystroke p95 14.69
and 9.70 ms); screenshots `shots/t2-b6-light.png`, `shots/t2-b6-dark.png`
(B6), `shots/t2-keys-in.png`, `shots/t2-keys-out.png` (real keys);
real-app runs `t2-app` (FILE-03: mtime unchanged after moving through a
table) and `t2-app2` (Esc re-aligns, saved; Ctrl+Z restores).

Work in `/home/ben/source/burrow-m7-draft` on `m7-draft`, after Task 4
(`7282eab`). The steps reproduce `cef3e21` and its review fixes `f067494` and
`27996bf` together. `export BURROW_XVFB_CONTAINER=burrow-m7-draft` for every
container run.

- [ ] **Step 1: Write the core table module, tests first**

Create `crates/burrow-core/src/table.rs`, whole:

```rust
//! Tables (spec ED-14, board B6): the cells of a GFM table's rows, moving
//! between them, adding a row or a column, re-aligning the columns, and the
//! table the insert menu puts in. Pure text in, edits out; the editor
//! applies each result as one undo step.
//!
//! A table is given as its lines, header first, the delimiter row second
//! (`|---|:--:|`), without line breaks, and `first_col`, the byte column
//! its first line starts at (the model's: after a list item's marker,
//! `- | a | b |`, or a quote's `>`). The other rows start after their quote
//! markers and indentation (`> | a | b |`, `  | 1 | 2 |`). Every edit keeps
//! what comes before a row.
//!
//! **Pipes** divide cells as GFM (and comrak, which draws the grid, ED-12)
//! divides them: at every `|` that isn't escaped with `\`, inline code
//! included. A pipe inside code in a cell is written `\|`, as in GFM
//! (§20).
//!
//! **Widths** are counted in columns of a monospace font, the font a revealed
//! table shows in (ED-12): one per grapheme cluster (a letter with its
//! combining accents is one), and two for a cluster whose first character is
//! East Asian wide or fullwidth (CJK, Hangul, fullwidth forms) or an emoji
//! shown as emoji by default (🚀, ✅, ⚡). A symbol made emoji by U+FE0F
//! (❤️) counts one, so a column holding one can show a column out.

use crate::edit::{LineSplice, prefix};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// The narrowest a column is made: room for `:-:`.
const MIN_WIDTH: usize = 3;

/// The space a new column's cells take (`|     |`, `|-----|`); re-aligning
/// fits it to its text when the cursor leaves the table.
const NEW_COLUMN_SLOT: usize = 5;

/// One cell of a row, as byte ranges of the row's line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Between the pipes on either side of it (or the row's start or end,
    /// where there is no pipe).
    pub slot: Range<usize>,
    /// The cell's text: the slot without the spaces and tabs around it. An
    /// empty cell's is empty, at the slot's start.
    pub text: Range<usize>,
}

impl Cell {
    /// What moving into the cell selects: its text, or for an empty cell a
    /// cursor one space in (`| | ` → `| |` with the cursor after the space),
    /// so typing lands between the pipes with a space before it.
    pub fn target(&self) -> Range<usize> {
        if self.text.is_empty() {
            let at = (self.slot.start + 1).min(self.slot.end);
            at..at
        } else {
            self.text.clone()
        }
    }
}

/// A column's alignment, from its cell in the delimiter row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// `---`
    None,
    /// `:--`
    Left,
    /// `:-:`
    Center,
    /// `--:`
    Right,
}

/// Where a row's cells start: after the line's quote markers and the
/// spaces and tabs after them.
pub fn row_start(line: &str) -> usize {
    let q = prefix(line).quote;
    q + line[q..]
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count()
}

/// The pipes of `line` from byte `from` that divide cells: those not
/// escaped with `\` (GFM: inline code doesn't protect a pipe).
fn pipes(line: &str, from: usize) -> Vec<usize> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = from;
    while i < b.len() {
        match b[i] {
            // Whatever follows is escaped. Skipping one byte of a longer
            // character is harmless: its other bytes are never ASCII.
            b'\\' => i += 2,
            b'|' => {
                out.push(i);
                i += 1;
            }
            _ => i += 1,
        }
    }
    out
}

/// The cells of a table row other than a table's first (always at least
/// one).
pub fn cells(line: &str) -> Vec<Cell> {
    cells_from(line, row_start(line))
}

/// The cells of a row whose cells start at byte `start`.
pub fn cells_from(line: &str, start: usize) -> Vec<Cell> {
    let ps = pipes(line, start);
    let lead = ps.first() == Some(&start);
    let inner = if lead { &ps[1..] } else { &ps[..] };
    // A last pipe with only spaces after it closes the row.
    let (inner, end) = match inner.split_last() {
        Some((&p, rest)) if line[p + 1..].trim().is_empty() => (rest, p),
        _ => (inner, line.len()),
    };
    let mut from = if lead { start + 1 } else { start };
    let mut out = Vec::with_capacity(inner.len() + 1);
    for &to in inner.iter().chain([&end]) {
        out.push(cell(line, from..to));
        from = to + 1;
    }
    out
}

fn cell(line: &str, slot: Range<usize>) -> Cell {
    let s = &line[slot.clone()];
    let blank = |c: char| c == ' ' || c == '\t';
    let lead = s.len() - s.trim_start_matches(blank).len();
    let t = s.trim_matches(blank);
    let start = slot.start + if t.is_empty() { 0 } else { lead };
    Cell {
        text: start..start + t.len(),
        slot,
    }
}

/// Where each row of `lines` starts: the first at `first_col` (or after its
/// quote markers, if later), then past spaces and tabs; the others at
/// [`row_start`].
fn starts(lines: &[&str], first_col: usize) -> Vec<usize> {
    lines
        .iter()
        .enumerate()
        .map(|(r, l)| {
            if r > 0 {
                return row_start(l);
            }
            let lead = row_start(l);
            let mut at = first_col.min(l.len()).max(lead);
            while !l.is_char_boundary(at) {
                at -= 1;
            }
            // Never past the row's first pipe (a column counted with a tab
            // expanded would be).
            if let Some(p) = l[lead..at].find('|') {
                at = lead + p;
            }
            at + l[at..]
                .bytes()
                .take_while(|b| *b == b' ' || *b == b'\t')
                .count()
        })
        .collect()
}

fn rows_of(lines: &[&str], starts: &[usize]) -> Vec<Vec<Cell>> {
    lines
        .iter()
        .zip(starts)
        .map(|(l, s)| cells_from(l, *s))
        .collect()
}

/// The cell holding byte `col`: the first whose slot ends at or after it,
/// so a cursor just before a pipe is in the cell the pipe ends.
pub fn cell_at(cells: &[Cell], col: usize) -> usize {
    cells
        .iter()
        .position(|c| col <= c.slot.end)
        .unwrap_or(cells.len().saturating_sub(1))
}

/// How many monospace columns `s` takes (the module's notes say how wide
/// characters count).
pub fn width(s: &str) -> usize {
    s.graphemes(true)
        .map(|g| {
            if g.chars().next().is_some_and(wide) {
                2
            } else {
                1
            }
        })
        .sum()
}

/// East Asian wide and fullwidth characters, and emoji shown as emoji by
/// default (Unicode's Emoji_Presentation, as terminals count them).
fn wide(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x115F
            | 0x231A..=0x231B
            | 0x23E9..=0x23EC
            | 0x23F0
            | 0x23F3
            | 0x25FD..=0x25FE
            | 0x2614..=0x2615
            | 0x2648..=0x2653
            | 0x267F
            | 0x2693
            | 0x26A1
            | 0x26AA..=0x26AB
            | 0x26BD..=0x26BE
            | 0x26C4..=0x26C5
            | 0x26CE
            | 0x26D4
            | 0x26EA
            | 0x26F2..=0x26F3
            | 0x26F5
            | 0x26FA
            | 0x26FD
            | 0x2705
            | 0x270A..=0x270B
            | 0x2728
            | 0x274C
            | 0x274E
            | 0x2753..=0x2755
            | 0x2757
            | 0x2795..=0x2797
            | 0x27B0
            | 0x27BF
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F004
            | 0x1F0CF
            | 0x1F18E
            | 0x1F191..=0x1F19A
            | 0x1F200..=0x1F2FF
            | 0x1F300..=0x1F64F
            | 0x1F680..=0x1F6FF
            | 0x1F900..=0x1F9FF
            | 0x1FA70..=0x1FAFF
            | 0x20000..=0x3FFFD
    )
}

/// A delimiter cell's alignment.
fn align_of(text: &str) -> Align {
    match (text.starts_with(':'), text.len() > 1 && text.ends_with(':')) {
        (true, true) => Align::Center,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        (false, false) => Align::None,
    }
}

/// `text` padded with spaces to `w` columns, as `a` places it.
fn pad(text: &str, w: usize, a: Align) -> String {
    let room = w.saturating_sub(width(text));
    let (before, after) = match a {
        Align::Right => (room, 0),
        Align::Center => (room / 2, room - room / 2),
        Align::None | Align::Left => (0, room),
    };
    format!("{}{text}{}", " ".repeat(before), " ".repeat(after))
}

/// A delimiter cell for a column `w` wide, the colons kept.
fn delim(w: usize, a: Align) -> String {
    let n = w + 2;
    match a {
        Align::None => "-".repeat(n),
        Align::Left => format!(":{}", "-".repeat(n - 1)),
        Align::Right => format!("{}:", "-".repeat(n - 1)),
        Align::Center => format!(":{}:", "-".repeat(n - 2)),
    }
}

/// Re-align a table (ED-14): every row becomes `| a   | b |` with each
/// column as wide as its widest cell (at least 3), padded as the delimiter
/// row's colons say (left, centred or right), and the delimiter row becomes
/// dashes across each column with its colons kept (`|:----|`). A row with
/// fewer cells than the header gets empty ones; one with more keeps them,
/// each as wide as its text. Each row's quote markers and indentation stay.
/// Only lines that change get a splice, so an aligned table gives none.
/// What comes before each row (a list marker, quote markers, indentation)
/// is never touched.
pub fn align(lines: &[&str], first_col: usize) -> Vec<LineSplice> {
    if lines.len() < 2 {
        return Vec::new();
    }
    let st = starts(lines, first_col);
    let rows = rows_of(lines, &st);
    let n = rows[0].len();
    let aligns: Vec<Align> = (0..n)
        .map(|c| {
            rows[1]
                .get(c)
                .map_or(Align::None, |cell| align_of(&lines[1][cell.text.clone()]))
        })
        .collect();
    let mut w = vec![MIN_WIDTH; n];
    for (r, row) in rows.iter().enumerate().filter(|(r, _)| *r != 1) {
        for (c, cell) in row.iter().enumerate().take(n) {
            w[c] = w[c].max(width(&lines[r][cell.text.clone()]));
        }
    }
    let mut out = Vec::new();
    for (r, line) in lines.iter().enumerate() {
        let mut s = String::from("|");
        if r == 1 {
            for c in 0..n {
                s.push_str(&delim(w[c], aligns[c]));
                s.push('|');
            }
        } else {
            for c in 0..n.max(rows[r].len()) {
                let t = rows[r].get(c).map_or("", |cell| &line[cell.text.clone()]);
                let (cw, a) = if c < n {
                    (w[c], aligns[c])
                } else {
                    (width(t), Align::None)
                };
                s.push(' ');
                s.push_str(&pad(t, cw, a));
                s.push_str(" |");
            }
        }
        let start = st[r];
        if line[start..] != s {
            out.push(LineSplice {
                line: r,
                range: start..line.len(),
                text: s,
            });
        }
    }
    out
}

/// A table key (ED-14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Tab: the next cell, or a new row after the last cell.
    Next,
    /// Shift+Tab: the previous cell.
    Previous,
    /// Enter: the same cell in the next row, or a new row after the last.
    Down,
    /// Ctrl+Shift+Enter: a new column after the cursor's.
    AddColumn,
}

/// What a table key does: `splices` (lines counted from the table's first;
/// a new row is inserted with a `"\n"`, which the editor converts to the
/// note's line ending), then the selection `select` on line `line`, in the
/// text after the splices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub splices: Vec<LineSplice>,
    pub line: usize,
    pub select: Range<usize>,
}

/// What `key` does with the cursor at byte `col` of line `line` of the
/// table `lines` (its first line starting at `first_col`). Moving selects the cell's text (an empty cell gets a
/// cursor one space in) and changes nothing (FILE-03). The delimiter row
/// counts as the header for moving. `None`: nothing to do (Shift+Tab in
/// the first cell); the key is still the table's.
pub fn step(lines: &[&str], first_col: usize, line: usize, col: usize, key: Key) -> Option<Step> {
    if lines.len() < 2 || line >= lines.len() {
        return None;
    }
    let st = starts(lines, first_col);
    let rows = rows_of(lines, &st);
    let c = cell_at(&rows[line], col);
    let row = if line == 1 { 0 } else { line };
    let last = lines.len() - 1;
    let next_row = match row {
        0 if last >= 2 => Some(2),
        0 => None,
        r if r < last => Some(r + 1),
        _ => None,
    };
    let at = |r: usize, c: usize| Step {
        splices: Vec::new(),
        line: r,
        select: rows[r][c.min(rows[r].len() - 1)].target(),
    };
    match key {
        Key::Next if c + 1 < rows[row].len() => Some(at(row, c + 1)),
        Key::Next => Some(next_row.map_or_else(|| add_row(lines, &rows, 0), |r| at(r, 0))),
        Key::Previous if c > 0 => Some(at(row, c.min(rows[row].len()) - 1)),
        Key::Previous => match row {
            0 => None,
            2 => Some(at(0, usize::MAX)),
            r => Some(at(r - 1, usize::MAX)),
        },
        Key::Down => Some(next_row.map_or_else(|| add_row(lines, &rows, c), |r| at(r, c))),
        Key::AddColumn => Some(add_column(&rows, line, c)),
    }
}

/// A new empty row after the last, with as many cells as the header, each
/// as wide as its column's delimiter cell, and what comes before the last
/// row; the cursor goes in cell `c`.
fn add_row(lines: &[&str], rows: &[Vec<Cell>], c: usize) -> Step {
    let last = lines.len() - 1;
    let tail = lines[last];
    let lead = row_start(tail);
    let mut row = tail[..lead].to_string();
    row.push('|');
    for col in 0..rows[0].len() {
        let w = rows[1]
            .get(col)
            .map_or(MIN_WIDTH, |cell| width(&lines[1][cell.slot.clone()]))
            .max(MIN_WIDTH);
        row.push_str(&" ".repeat(w));
        row.push('|');
    }
    let new = cells_from(&row, lead);
    let select = new[c.min(new.len() - 1)].target();
    Step {
        splices: vec![LineSplice {
            line: last,
            range: tail.len()..tail.len(),
            text: format!("\n{row}"),
        }],
        line: last + 1,
        select,
    }
}

/// A new empty column after column `c`: an empty cell after cell `c` of
/// every row that has one (a shorter row's missing cells are empty
/// already), dashes in the delimiter row. The cursor goes in the new cell on
/// its line (the header's, from the delimiter row).
fn add_column(rows: &[Vec<Cell>], line: usize, c: usize) -> Step {
    let mut splices = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let Some(cell) = row.get(c) else { continue };
        let fill = if r == 1 { "-" } else { " " };
        splices.push(LineSplice {
            line: r,
            range: cell.slot.end..cell.slot.end,
            text: format!("|{}", fill.repeat(NEW_COLUMN_SLOT)),
        });
    }
    let line = if line == 1 { 0 } else { line };
    let at = rows[line][c].slot.end + 1;
    let new = Cell {
        slot: at..at + NEW_COLUMN_SLOT,
        text: at..at,
    };
    Step {
        splices,
        line,
        select: new.target(),
    }
}

/// The table the insert menu puts in (ED-14, B6): a header row with
/// `headers`, the delimiter row and one empty row, aligned, joined with
/// `"\n"` and with no line break after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTable {
    pub text: String,
    /// The first header's text, which is selected: bytes of the first line.
    pub select: Range<usize>,
}

/// A new table with these header texts (Burrow's are "Column 1" to
/// "Column 3", translated).
pub fn new_table(headers: &[&str]) -> NewTable {
    let w: Vec<usize> = headers.iter().map(|h| width(h).max(MIN_WIDTH)).collect();
    let mut head = String::from("|");
    let mut rule = String::from("|");
    let mut body = String::from("|");
    for (h, &w) in headers.iter().zip(&w) {
        head.push_str(&format!(" {} |", pad(h, w, Align::None)));
        rule.push_str(&delim(w, Align::None));
        rule.push('|');
        body.push_str(&" ".repeat(w + 2));
        body.push('|');
    }
    let first = headers.first().map_or(0, |h| h.len());
    NewTable {
        text: format!("{head}\n{rule}\n{body}"),
        select: 2..2 + first,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines after applying `splices` (a `"\n"` in one splits a line).
    fn apply(lines: &[&str], splices: &[LineSplice]) -> Vec<String> {
        let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        for sp in splices.iter().rev() {
            out[sp.line].replace_range(sp.range.clone(), &sp.text);
        }
        out.join("\n").split('\n').map(str::to_string).collect()
    }

    fn texts(line: &str) -> Vec<&str> {
        cells(line).iter().map(|c| &line[c.text.clone()]).collect()
    }

    #[test]
    fn cells_split_on_pipes_with_or_without_the_outer_ones() {
        assert_eq!(texts("| a | b |"), ["a", "b"]);
        assert_eq!(texts("a | b"), ["a", "b"]);
        assert_eq!(texts("| a | b"), ["a", "b"]);
        assert_eq!(texts("a | b |  "), ["a", "b"]);
        assert_eq!(texts("|  | b |"), ["", "b"]);
        let c = cells("| a | b |");
        assert_eq!((c[0].slot.clone(), c[0].text.clone()), (1..4, 2..3));
        assert_eq!((c[1].slot.clone(), c[1].text.clone()), (5..8, 6..7));
    }

    #[test]
    fn escaped_pipes_stay_in_their_cell_and_pipes_in_code_divide() {
        assert_eq!(texts(r"| a \| b | c |"), [r"a \| b", "c"]);
        // GFM: inline code doesn't protect a pipe; `\|` does.
        assert_eq!(texts("| `a|b` | c |"), ["`a", "b`", "c"]);
        assert_eq!(texts("| ``a`|`b`` | c |"), ["``a`", "`b``", "c"]);
        assert_eq!(texts(r"| `a\|b` | c |"), [r"`a\|b`", "c"]);
        assert_eq!(texts(r"| a\\| b |"), [r"a\\", "b"]);
    }

    #[test]
    fn a_row_in_a_quote_starts_after_its_markers() {
        assert_eq!(row_start("> | a |"), 2);
        assert_eq!(row_start(">   | a |"), 4);
        assert_eq!(row_start("  | a |"), 2);
        assert_eq!(texts("> > | a | b |"), ["a", "b"]);
    }

    #[test]
    fn cell_at_counts_a_cursor_before_a_pipe_in_the_cell_it_ends() {
        let c = cells("| ab | cd |");
        assert_eq!(cell_at(&c, 0), 0);
        assert_eq!(cell_at(&c, 4), 0);
        assert_eq!(cell_at(&c, 5), 0);
        assert_eq!(cell_at(&c, 6), 1);
        assert_eq!(cell_at(&c, 11), 1);
    }

    #[test]
    fn width_counts_clusters_and_wide_characters_twice() {
        assert_eq!(width("abc"), 3);
        assert_eq!(width("e\u{301}"), 1);
        assert_eq!(width("日本"), 4);
        assert_eq!(width("한"), 2);
        assert_eq!(width("🙂"), 2);
        assert_eq!(width("ｶ"), 1);
        assert_eq!(width("🚀✅"), 4);
        assert_eq!(width("⚡☕❌"), 6);
        assert_eq!(width("✓☐"), 2);
    }

    #[test]
    fn new_table_is_aligned_with_the_first_header_selected() {
        let t = new_table(&["Column 1", "Column 2", "Column 3"]);
        assert_eq!(
            t.text,
            "| Column 1 | Column 2 | Column 3 |\n\
             |----------|----------|----------|\n\
             |          |          |          |"
        );
        assert_eq!(&t.text[t.select.clone()], "Column 1");
        let lines: Vec<&str> = t.text.lines().collect();
        assert!(align(&lines, 0).is_empty(), "already aligned");
    }

    #[test]
    fn align_pads_columns_and_keeps_colons() {
        let lines = [
            "| a | Long header | c |",
            "|:-|:-:|--:|",
            "| wide cell | x | 1 |",
        ];
        assert_eq!(
            apply(&lines, &align(&lines, 0)),
            [
                "| a         | Long header |   c |",
                "|:----------|:-----------:|----:|",
                "| wide cell |      x      |   1 |",
            ]
        );
    }

    #[test]
    fn align_keeps_quote_markers_code_and_escapes() {
        let lines = ["> | a | `x\\|y` |", "> |---|---|", "> | b \\| c | d |"];
        assert_eq!(
            apply(&lines, &align(&lines, 2)),
            [
                "> | a      | `x\\|y` |",
                "> |--------|--------|",
                "> | b \\| c | d      |",
            ]
        );
    }

    #[test]
    fn align_fills_short_rows_and_keeps_extra_cells() {
        let lines = ["a | b", "--|--", "1", "1 | 2 | 3"];
        assert_eq!(
            apply(&lines, &align(&lines, 0)),
            [
                "| a   | b   |",
                "|-----|-----|",
                "| 1   |     |",
                "| 1   | 2   | 3 |",
            ]
        );
    }

    #[test]
    fn align_counts_wide_characters() {
        let lines = ["| 日本 | b |", "|---|---|", "| abcde | c |"];
        assert_eq!(
            apply(&lines, &align(&lines, 0)),
            ["| 日本  | b   |", "|-------|-----|", "| abcde | c   |"]
        );
    }

    #[test]
    fn align_leaves_an_aligned_table_alone() {
        let lines = ["| a   |  b  |", "|-----|:---:|", "| 1   |  2  |"];
        assert!(align(&lines, 0).is_empty());
    }

    const T: [&str; 4] = [
        "| Name | Port |",
        "|------|------|",
        "| web  | 80   |",
        "| db   |      |",
    ];

    fn sel(s: &Step) -> (usize, Range<usize>) {
        (s.line, s.select.clone())
    }

    #[test]
    fn tab_selects_the_next_cell_and_moves_nothing() {
        let s = step(&T, 0, 0, 3, Key::Next).unwrap();
        assert!(s.splices.is_empty());
        assert_eq!(sel(&s), (0, 9..13));
        // From the last cell of a row to the next row's first.
        assert_eq!(sel(&step(&T, 0, 0, 12, Key::Next).unwrap()), (2, 2..5));
        // The delimiter row counts as the header.
        assert_eq!(sel(&step(&T, 0, 1, 2, Key::Next).unwrap()), (0, 9..13));
        // An empty cell gets a cursor one space in.
        assert_eq!(sel(&step(&T, 0, 3, 2, Key::Next).unwrap()), (3, 9..9));
    }

    #[test]
    fn tab_on_the_last_cell_adds_a_row() {
        let s = step(&T, 0, 3, 10, Key::Next).unwrap();
        assert_eq!(apply(&T, &s.splices)[4..], ["|      |      |".to_string()]);
        assert_eq!(sel(&s), (4, 2..2));
    }

    #[test]
    fn shift_tab_goes_back_and_stops_at_the_first_cell() {
        assert_eq!(sel(&step(&T, 0, 2, 10, Key::Previous).unwrap()), (2, 2..5));
        assert_eq!(sel(&step(&T, 0, 2, 2, Key::Previous).unwrap()), (0, 9..13));
        assert_eq!(sel(&step(&T, 0, 3, 2, Key::Previous).unwrap()), (2, 9..11));
        assert_eq!(step(&T, 0, 0, 3, Key::Previous), None);
        assert_eq!(step(&T, 0, 1, 2, Key::Previous), None);
    }

    #[test]
    fn enter_moves_down_a_column_and_adds_a_row_at_the_end() {
        assert_eq!(sel(&step(&T, 0, 0, 10, Key::Down).unwrap()), (2, 9..11));
        assert_eq!(sel(&step(&T, 0, 2, 3, Key::Down).unwrap()), (3, 2..4));
        let s = step(&T, 0, 3, 10, Key::Down).unwrap();
        assert_eq!(apply(&T, &s.splices).len(), 5);
        assert_eq!(sel(&s), (4, 9..9));
    }

    #[test]
    fn a_new_row_keeps_the_quote_and_the_delimiter_widths() {
        let t = ["> | a | b |", "> | --- | :-: |", "> | 1 | 2 |"];
        let s = step(&t, 0, 2, 8, Key::Next).unwrap();
        assert_eq!(apply(&t, &s.splices)[3], "> |     |     |");
        assert_eq!(sel(&s), (3, 4..4));
    }

    #[test]
    fn ctrl_shift_enter_adds_a_column_after_the_cursors() {
        let s = step(&T, 0, 2, 3, Key::AddColumn).unwrap();
        assert_eq!(
            apply(&T, &s.splices),
            [
                "| Name |     | Port |",
                "|------|-----|------|",
                "| web  |     | 80   |",
                "| db   |     |      |",
            ]
        );
        assert_eq!(sel(&s), (2, 9..9));
        // After the last column, from the delimiter row: the header's cell.
        let s = step(&T, 0, 1, 12, Key::AddColumn).unwrap();
        assert_eq!(apply(&T, &s.splices)[0], "| Name | Port |     |");
        assert_eq!(sel(&s), (0, 16..16));
    }

    /// A table in a list item: `- | a | b |`, its other rows indented.
    const L: [&str; 3] = ["- | a | b |", "  |---|---|", "  | 1 | 2 |"];

    #[test]
    fn a_table_in_a_list_item_keeps_the_marker() {
        // The cells start at the model's column, after `- `.
        assert_eq!(sel(&step(&L, 2, 0, 4, Key::Next).unwrap()), (0, 8..9));
        assert_eq!(sel(&step(&L, 2, 0, 4, Key::Down).unwrap()), (2, 4..5));
        assert_eq!(step(&L, 2, 0, 4, Key::Previous), None);
        let s = step(&L, 2, 2, 8, Key::Next).unwrap();
        assert_eq!(apply(&L, &s.splices)[3], "  |   |   |");
        let lines = ["- | name | b |", "  |---|---|", "  | 1 | 2 |"];
        assert_eq!(
            apply(&lines, &align(&lines, 2)),
            ["- | name | b   |", "  |------|-----|", "  | 1    | 2   |"]
        );
        // Without the model's column the marker would be read as a cell.
        assert_eq!(cells_from(L[0], 0).len(), 3);
        // In a quote, and in a list in a quote.
        let q = ["> - | a | b |", ">   |---|---|"];
        assert_eq!(sel(&step(&q, 4, 0, 6, Key::Next).unwrap()), (0, 10..11));
        assert!(align(&["> | a   | b   |", "> |-----|-----|"], 2).is_empty());
        // A tab after the marker: a column past the pipe comes back to it.
        let t = ["-\t| a | b |", "\t|---|---|"];
        assert_eq!(sel(&step(&t, 5, 0, 4, Key::Next).unwrap()), (0, 8..9));
        assert!(align(&["-\t| a   | b   |", "\t|-----|-----|"], 5).is_empty());
    }
}
```

Register it in `crates/burrow-core/src/lib.rs`, after `pub mod search;`:

```diff
diff --git a/crates/burrow-core/src/lib.rs b/crates/burrow-core/src/lib.rs
index 4dafee4..ba8227a 100644
--- a/crates/burrow-core/src/lib.rs
+++ b/crates/burrow-core/src/lib.rs
@@ -11,8 +11,9 @@ pub mod history;
 pub mod index;
 pub mod links;
 pub mod markdown;
 pub mod search;
+pub mod table;
 pub mod tags;
 pub mod title;
 pub mod trash;
 pub mod vault;
```

The model gives a table's start column on its first line (after `- ` or
`> `), which the editor passes as `first_col`:

```diff
diff --git a/crates/burrow-core/src/markdown/model.rs b/crates/burrow-core/src/markdown/model.rs
index e9ce4c8..cd87662 100644
--- a/crates/burrow-core/src/markdown/model.rs
+++ b/crates/burrow-core/src/markdown/model.rs
@@ -134,8 +134,11 @@ pub enum Widget {
     Table {
         element: usize,
         first_line: i32,
         last_line: i32,
+        /// Where the table starts on its first line (bytes): after a list
+        /// item's marker or a quote's `>` (ED-14 keeps that prefix).
+        start_col: i32,
         rows: Vec<Vec<String>>,
     },
 }
 
diff --git a/crates/burrow-core/src/markdown/parse.rs b/crates/burrow-core/src/markdown/parse.rs
index d190ede..9a7ca7e 100644
--- a/crates/burrow-core/src/markdown/parse.rs
+++ b/crates/burrow-core/src/markdown/parse.rs
@@ -685,8 +685,9 @@ fn visit<'a>(
             m.widgets.push(Widget::Table {
                 element: el,
                 first_line: first,
                 last_line: last,
+                start_col: tail(src, first, r.start.col).0 as i32,
                 rows,
             });
             // No whole-table tag exclusion: code spans and links in cells
             // push their own exclusion ranges.
diff --git a/crates/burrow-core/tests/markdown.rs b/crates/burrow-core/tests/markdown.rs
index 74dceb2..2818c0e 100644
--- a/crates/burrow-core/tests/markdown.rs
+++ b/crates/burrow-core/tests/markdown.rs
@@ -296,8 +296,9 @@ fn table_rows_and_markers_keep_last_newline() {
             rows,
             first_line,
             last_line,
             element,
+            ..
         } => {
             assert_eq!(
                 rows,
                 &vec![
@@ -1128,4 +1129,25 @@ fn an_empty_nested_item_in_a_tab_indented_list_is_a_list_item() {
         assert!(!has_heading(&m), "{s:?}");
         assert_eq!(list_markers(&m), [Pos::new(0, 0), Pos::new(1, 1)], "{s:?}");
     }
 }
+
+#[test]
+fn a_table_knows_its_start_column_after_a_list_marker_or_quote() {
+    let col = |text: &str| {
+        parse(text)
+            .widgets
+            .iter()
+            .find_map(|w| match w {
+                Widget::Table { start_col, .. } => Some(*start_col),
+                _ => None,
+            })
+            .unwrap()
+    };
+    assert_eq!(col("| a | b |\n|---|---|\n"), 0);
+    assert_eq!(col("- | a | b |\n  |---|---|\n  | 1 | 2 |\n"), 2);
+    assert_eq!(col("1. | a | b |\n   |---|---|\n"), 3);
+    assert_eq!(col("> | a | b |\n> |---|---|\n"), 2);
+    assert_eq!(col("> - | a | b |\n>   |---|---|\n"), 4);
+    // A tab after the marker: the column is a byte column, at the pipe.
+    assert_eq!(col("-\t| a | b |\n\t|---|---|\n"), 2);
+}
```

Run: `cargo test -q -p burrow-core --lib -- table::` and
`cargo test -q -p burrow-core --test markdown -- start_column`
Expected: 18 passed; 1 passed.

- [ ] **Step 2: Add `place_block` to `burrow_core::edit`**

The block placement ED-13 needs, shared with Tasks 1 and 3. Add `Placed` and
`place_block` just before the test module, and the test at the top of the
test module:

```diff
diff --git a/crates/burrow-core/src/edit.rs b/crates/burrow-core/src/edit.rs
index 9423cdf..bcc9075 100644
--- a/crates/burrow-core/src/edit.rs
+++ b/crates/burrow-core/src/edit.rs
@@ -865,12 +865,102 @@ pub fn paste_link(selected: &str, pasted: &str) -> Option<String> {
     let trail = &selected[selected.trim_end().len()..];
     Some(format!("{lead}[{text}]({dest}){trail}"))
 }
 
+/// Where an inserted block goes (ED-13): `splice` on the cursor's line, with
+/// the block starting `block_at` bytes into `splice.text`, at the start of a
+/// line.
+#[derive(Clone, Debug, PartialEq, Eq)]
+pub struct Placed {
+    pub splice: Splice,
+    pub block_at: usize,
+}
+
+/// Put `block` (lines joined with `"\n"`) at the cursor's line `line`, with
+/// `prev` and `next` the lines around it (`None` at the note's start or
+/// end). On a blank line the block replaces it; on a line with text it goes
+/// on a new line after it. Either way a blank line separates it from text
+/// before and after it (ED-13: `---` under a paragraph would be a heading
+/// underline, and a table straight after a paragraph line would be read
+/// into it). At the very top of the note, a block whose first line is a
+/// dash rule (`---`, a divider) gets a blank line before it too, or it
+/// would open front matter; other blocks (a table, a callout) can start the
+/// note. Line breaks are `"\n"`; the editor converts them (FILE-01).
+pub fn place_block(prev: Option<&str>, line: &str, next: Option<&str>, block: &str) -> Placed {
+    let text = |s: Option<&str>| s.is_some_and(|s| !s.trim().is_empty());
+    let after = if text(next) { "\n" } else { "" };
+    if line.trim().is_empty() {
+        let first = block.lines().next().unwrap_or("").trim();
+        let rule = first.len() >= 3 && first.bytes().all(|b| b == b'-');
+        let before = if text(prev) || (prev.is_none() && rule) {
+            "\n"
+        } else {
+            ""
+        };
+        Placed {
+            splice: Splice::new(0..line.len(), format!("{before}{block}{after}")),
+            block_at: before.len(),
+        }
+    } else {
+        Placed {
+            splice: Splice::new(line.len()..line.len(), format!("\n\n{block}{after}")),
+            block_at: 2,
+        }
+    }
+}
+
 #[cfg(test)]
 mod tests {
     use super::*;
 
+    /// The note after placing `block` at `line` of `note`.
+    fn placed(note: &str, line: usize, block: &str) -> (String, usize) {
+        let lines: Vec<&str> = note.split('\n').collect();
+        let p = place_block(
+            line.checked_sub(1).map(|l| lines[l]),
+            lines[line],
+            lines.get(line + 1).copied(),
+            block,
+        );
+        let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
+        out[line].replace_range(p.splice.range.clone(), &p.splice.text);
+        let joined = out.join("\n");
+        let before: usize = lines[..line].iter().map(|l| l.len() + 1).sum();
+        (joined, before + p.splice.range.start + p.block_at)
+    }
+
+    #[test]
+    fn place_block_keeps_a_blank_line_around_the_block() {
+        let b = "B1\nB2";
+        // On a blank line between paragraphs: blank lines added both sides.
+        let (t, at) = placed("a\n\nc", 1, b);
+        assert_eq!(t, "a\n\nB1\nB2\n\nc");
+        assert_eq!(&t[at..at + 2], "B1");
+        // A blank line already there on each side: none added.
+        assert_eq!(placed("a\n\n\n\nc", 2, b).0, "a\n\nB1\nB2\n\nc");
+        // At the note's start and end.
+        assert_eq!(placed("", 0, b).0, "B1\nB2");
+        assert_eq!(placed("a\n", 1, b).0, "a\n\nB1\nB2");
+        // On a line with text: on a new line after it.
+        let (t, at) = placed("a\nc", 0, b);
+        assert_eq!(t, "a\n\nB1\nB2\n\nc");
+        assert_eq!(&t[at..at + 2], "B1");
+        assert_eq!(placed("a", 0, b).0, "a\n\nB1\nB2");
+        assert_eq!(placed("a\n", 0, b).0, "a\n\nB1\nB2\n");
+        // A line of spaces is blank, and goes.
+        assert_eq!(placed("a\n  \n", 1, b).0, "a\n\nB1\nB2\n");
+        // At the note's top, a divider would open front matter: a blank
+        // line goes first. A table or callout can start the note.
+        let (t, at) = placed("", 0, "---");
+        assert_eq!(t, "\n---");
+        assert_eq!(&t[at..], "---");
+        assert_eq!(placed("\nb", 0, "---").0, "\n---\n\nb");
+        assert_eq!(placed("", 0, "| a |\n|---|").0, "| a |\n|---|");
+        assert_eq!(placed("", 0, "> [!note] Note\n> ").0, "> [!note] Note\n> ");
+        // Not at the top, the line before does it.
+        assert_eq!(placed("\n\n", 1, "---").0, "\n---\n");
+    }
+
     /// The line after applying `e`, and where the cursor ends up.
     fn enter(line: &str, col: usize) -> Option<(String, usize)> {
         on_enter(line, col).map(|e| {
             let mut s = line.to_string();
```

Run: `cargo test -q -p burrow-core --lib -- place_block table::`
Expected: 19 passed.

- [ ] **Step 3: The editor side: keys, visit, re-alignment, hint bar, insert**

Create `crates/burrow/src/editor/tables.rs`, whole:

```rust
//! Tables in the editor (spec ED-14, board B6): inserting one, the keys
//! inside one, re-aligning when the cursor leaves, and the hint bar. The
//! rules are `burrow_core::table`.
//!
//! - **Keys** come through `Inner::table_key` (`writing.rs`), first among
//!   the writing keys in the editor's capture-phase key controller, after
//!   the link popup (ED-16) has had its keys: Tab, Shift+Tab, Enter,
//!   Ctrl+Shift+Enter and Esc on a table's line. Moving selects a cell and
//!   changes nothing (FILE-03); adding a row or a column is one undo step.
//! - **A visit** starts when the cursor comes into a table and ends when it
//!   goes out, by a key, a click or a cursor move. The table's text is kept
//!   from the start; at the end the columns are re-aligned, as one undo step,
//!   only if that text changed. The check runs after every re-parse and
//!   cursor update, and costs a look-up of the cursor's line in the model.
//!   A load, a reload or Burrow's own edits (`apply_edits`) start a fresh
//!   visit, so only the user's typing counts.
//! - **The hint bar** (B6) is a popover under a table that was just
//!   inserted, while the visit lasts and the view has focus. It never takes
//!   focus or keys.

use super::{Inner, LiveEditor};
use crate::i18n::{gettext, gettext_f};
use burrow_core::edit;
use burrow_core::markdown::{ElementKind, Pos, Widget};
use burrow_core::table::{self, Key};
use relm4::gtk::{self, gdk, glib, prelude::*};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::view;
use std::cell::{Cell, RefCell};

/// The hint bar's arrow points this far into the table's first column
/// (B6: under "Column 1").
const HINT_ARROW_SPAN: i32 = 56;

/// The room the hint bar needs under the table (its 45 px and the arrow
/// and offset): it is shown there only, since a popover with no room below
/// would flip over the table's rows.
const HINT_ROOM: i32 = 64;

/// A table's first and last lines and the byte column its first line
/// starts at (after a list marker or a quote's `>`, from the model).
type Span = (i32, i32, usize);

/// The cursor is in a table (ED-14).
struct Visit {
    /// At the start of the table's first line. Left gravity, so it stays
    /// there while rows are added below.
    mark: gtk::TextMark,
    /// At the end of the table's last line. Right gravity, so it follows
    /// rows added at the end; when the table is deleted the two meet.
    end: gtk::TextMark,
    /// The table's text when the cursor came in.
    text: String,
    /// The table was just inserted: the hint bar shows.
    hint: bool,
    /// The view may scroll once so the hint bar fits under the new table.
    fit: bool,
}

impl Visit {
    fn drop_marks(&self, b: &gtk::TextBuffer) {
        for m in [&self.mark, &self.end] {
            if !m.is_deleted() {
                b.delete_mark(m);
            }
        }
    }

    /// The visited table is still there: its text wasn't deleted (another
    /// table moving up onto its line isn't it).
    fn alive(&self, b: &gtk::TextBuffer) -> bool {
        !self.mark.is_deleted()
            && !self.end.is_deleted()
            && b.iter_at_mark(&self.mark).offset() < b.iter_at_mark(&self.end).offset()
    }
}

pub(super) struct Tables {
    visit: RefCell<Option<Visit>>,
    hint: gtk::Popover,
    /// Counts loads, reloads and Burrow's own edits: a re-alignment queued
    /// before one is dropped (the text it was for is gone).
    generation: Cell<u32>,
}

impl Tables {
    /// The hint bar is parented to `view`, as the link popup is.
    pub(super) fn new(view: &gtk::TextView) -> Self {
        let hint = hint_bar();
        hint.set_parent(view);
        Self {
            visit: RefCell::new(None),
            hint,
            generation: Cell::new(0),
        }
    }

    /// Before the view goes: a popover left parented to it would warn.
    pub(super) fn dispose(&self) {
        self.hint.popdown();
        self.hint.unparent();
    }
}

/// B6's hint bar: each key in a keycap, then what it does.
fn hint_bar() -> gtk::Popover {
    view! {
        popover = gtk::Popover {
            // The editor keeps the focus and the keys; the bar only shows.
            set_autohide: false,
            set_focusable: false,
            set_position: gtk::PositionType::Bottom,
            set_halign: gtk::Align::Start,
            set_offset: (-6, 2),
            add_css_class: "table-hints",

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 14,

                gtk::Box {
                    set_spacing: 4,
                    gtk::Label {
                        set_label: &gettext("Tab"),
                        add_css_class: "keycap",
                    },
                    gtk::Label {
                        set_label: &gettext("Next cell"),
                    },
                },
                gtk::Box {
                    set_spacing: 4,
                    gtk::Label {
                        set_label: &gettext("Shift+Tab"),
                        add_css_class: "keycap",
                    },
                    gtk::Label {
                        set_label: &gettext("Previous"),
                    },
                },
                gtk::Box {
                    set_spacing: 4,
                    gtk::Label {
                        set_label: &gettext("Enter"),
                        add_css_class: "keycap",
                    },
                    gtk::Label {
                        set_label: &gettext("New row"),
                    },
                },
                gtk::Box {
                    set_spacing: 4,
                    gtk::Label {
                        set_label: &gettext("Ctrl+Shift+Enter"),
                        add_css_class: "keycap",
                    },
                    gtk::Label {
                        set_label: &gettext("New column"),
                    },
                },
                gtk::Box {
                    set_spacing: 4,
                    gtk::Label {
                        set_label: &gettext("Esc"),
                        add_css_class: "keycap",
                    },
                    gtk::Label {
                        set_label: &gettext("Done"),
                    },
                },
            }
        }
    }
    popover
}

impl Inner {
    /// The table holding `line`, from the model as it is (the caller makes
    /// sure it isn't stale).
    fn table_lines(&self, line: i32) -> Option<Span> {
        let st = self.state.borrow();
        let m = &st.model;
        st.index.elements(m, line, line).find_map(|ei| {
            let r = m.elements[ei].range;
            if m.elements[ei].kind != ElementKind::Table || r.start.line > line || line > r.end.line
            {
                return None;
            }
            let col = match st.index.widget_of(ei).map(|wi| &m.widgets[wi]) {
                Some(Widget::Table { start_col, .. }) => *start_col as usize,
                _ => 0,
            };
            Some((r.start.line, r.end.line, col))
        })
    }

    /// Lines `first..=last`, each without its line break.
    fn table_text(&self, first: i32, last: i32) -> Vec<String> {
        (first..=last).map(|l| self.line_text(l)).collect()
    }

    /// The table on the cursor's line, re-parsing first if an edit is
    /// waiting (docs/editor-notes.md), for the key handler.
    pub(super) fn table_at_cursor(&self) -> Option<Span> {
        self.reparse_if_stale();
        let b = &self.buffer;
        self.table_lines(b.iter_at_mark(&b.get_insert()).line())
    }

    /// A table key (ED-14, §14) on a line of the table `span`. True:
    /// taken. Keys with other modifiers (Shift+Enter, Ctrl+Tab) go on to
    /// GTK.
    pub(super) fn table_command(&self, key: gdk::Key, mods: gdk::ModifierType, span: Span) -> bool {
        let (first, last, col) = span;
        use gdk::Key as K;
        use gdk::ModifierType as M;
        let tab = matches!(key, K::Tab | K::KP_Tab | K::ISO_Left_Tab);
        let enter = matches!(key, K::Return | K::KP_Enter | K::ISO_Enter);
        let cmd = if tab && mods.is_empty() && key != K::ISO_Left_Tab {
            Key::Next
        } else if tab && (mods == M::SHIFT_MASK || (mods.is_empty() && key == K::ISO_Left_Tab)) {
            Key::Previous
        } else if enter && mods.is_empty() {
            Key::Down
        } else if enter && mods == M::CONTROL_MASK | M::SHIFT_MASK {
            Key::AddColumn
        } else if key == K::Escape && mods.is_empty() {
            self.leave_table(last);
            return true;
        } else {
            return false;
        };
        let b = &self.buffer;
        let cur = b.iter_at_mark(&b.get_insert());
        let owned = self.table_text(first, last);
        let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
        let at = (cur.line() - first) as usize;
        // Shift+Tab in the first cell: nothing to do, and still taken (no
        // unindent inside a table).
        let Some(step) = table::step(&lines, col, at, cur.line_index() as usize, cmd) else {
            return true;
        };
        if !step.splices.is_empty() {
            b.begin_user_action();
            self.splice_lines(first, &step.splices);
        }
        let line = first + step.line as i32;
        b.select_range(
            &self.iter(Pos::new(line, step.select.end as i32)),
            &self.iter(Pos::new(line, step.select.start as i32)),
        );
        if !step.splices.is_empty() {
            b.end_user_action();
        }
        self.view.scroll_mark_onscreen(&b.get_insert());
        true
    }

    /// Esc (ED-14): the cursor goes to the start of the line after the
    /// table, which is added when the table ends the note. The visit ends,
    /// so the table renders (and re-aligns if it changed).
    fn leave_table(&self, last: i32) {
        let b = &self.buffer;
        if last + 1 < b.line_count() {
            b.place_cursor(&self.iter(Pos::new(last + 1, 0)));
        } else {
            b.begin_user_action();
            let mut end = b.end_iter();
            // Converted to the note's line ending as it goes in (FILE-01).
            b.insert(&mut end, "\n");
            b.place_cursor(&b.end_iter());
            b.end_user_action();
        }
        self.view.scroll_mark_onscreen(&b.get_insert());
    }

    /// Start, keep or end the visit after a re-parse or a cursor update
    /// (ED-14). Not while a button is down (the release updates again) or
    /// a re-parse is due (it calls this).
    pub(super) fn track_table(&self) {
        {
            let st = self.state.borrow();
            if st.scheduled || st.pointer_down {
                return;
            }
        }
        let b = &self.buffer;
        let here = self.table_lines(b.iter_at_mark(&b.get_insert()).line());
        let ended = {
            let mut visit = self.tables.visit.borrow_mut();
            match visit.as_ref() {
                Some(v) => {
                    let at = b.iter_at_mark(&v.mark).line();
                    if here.is_some() && v.alive(b.upcast_ref()) && self.table_lines(at) == here {
                        if v.hint {
                            self.schedule_position();
                        }
                        return;
                    }
                    visit.take()
                }
                None => None,
            }
        };
        if let Some(v) = ended {
            self.tables.hint.popdown();
            self.schedule_realign(v);
        }
        if let Some((first, last, _)) = here {
            let mark = b.create_mark(None, &self.iter(Pos::new(first, 0)), true);
            let end = b.create_mark(None, &self.iter(Pos::new(last, i32::MAX)), false);
            *self.tables.visit.borrow_mut() = Some(Visit {
                mark,
                end,
                text: self.table_text(first, last).join("\n"),
                hint: false,
                fit: false,
            });
        }
    }

    /// The visit ended: re-align once the key or click that ended it is
    /// over (never from inside a buffer signal).
    fn schedule_realign(&self, v: Visit) {
        let w = self.weak();
        let generation = self.tables.generation.get();
        let mut v = Some(v);
        glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
            if let (Some(i), Some(v)) = (w.upgrade(), v.take()) {
                if i.tables.generation.get() == generation {
                    i.realign(v);
                } else {
                    v.drop_marks(i.buffer.upcast_ref());
                }
            }
            glib::ControlFlow::Break
        });
    }

    /// ED-14: re-align the visited table, as one undo step, if its text
    /// changed during the visit; else change nothing (FILE-03).
    fn realign(&self, v: Visit) {
        let b = &self.buffer;
        // The table was deleted: what is on its line now is another's.
        if !v.alive(b.upcast_ref()) {
            v.drop_marks(b.upcast_ref());
            return;
        }
        self.reparse_if_stale();
        let at = b.iter_at_mark(&v.mark).line();
        let table = self.table_lines(at);
        let cur = b.iter_at_mark(&b.get_insert()).line();
        if let Some((first, last, _)) = table
            && (first..=last).contains(&cur)
        {
            // The cursor is back in it: the visit goes on, from the text
            // it started with.
            let mut visit = self.tables.visit.borrow_mut();
            match visit.as_mut() {
                Some(now) => {
                    now.text = v.text.clone();
                    v.drop_marks(b.upcast_ref());
                }
                None => *visit = Some(v),
            }
            return;
        }
        v.drop_marks(b.upcast_ref());
        let Some((first, last, col)) = table else {
            return;
        };
        let owned = self.table_text(first, last);
        if owned.join("\n") == v.text {
            return;
        }
        let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
        self.splice_lines(first, &table::align(&lines, col));
    }

    /// A load, a reload or Burrow's own edit: the visit so far is over
    /// without re-aligning (the user didn't make those changes), and the
    /// next update starts a fresh one.
    pub(super) fn forget_table_visit(&self) {
        let g = &self.tables.generation;
        g.set(g.get().wrapping_add(1));
        if let Some(v) = self.tables.visit.borrow_mut().take() {
            v.drop_marks(self.buffer.upcast_ref());
        }
        self.tables.hint.popdown();
    }

    /// Focus left the view: the hint bar goes for good.
    pub(super) fn end_table_hint(&self) {
        if let Some(v) = self.tables.visit.borrow_mut().as_mut() {
            v.hint = false;
        }
        self.tables.hint.popdown();
    }

    /// Point the hint bar under the visited table's last line, its arrow
    /// under the first column (B6), with the cursor's own locations (§6.1
    /// G1). Shown only with room under that line: right after an insert the
    /// view scrolls once to make the room; otherwise the bar hides while the
    /// line is out of view or too near the bottom.
    pub(super) fn place_table_hint(&self) {
        let b = &self.buffer;
        let (at, fit) = match self.tables.visit.borrow().as_ref() {
            Some(v) if v.hint => (b.iter_at_mark(&v.mark).line(), v.fit),
            _ => return,
        };
        // The scroll is made once, the first time the bar is placed with
        // the table's rows measured.
        let fitted = || {
            if let Some(v) = self.tables.visit.borrow_mut().as_mut() {
                v.fit = false;
            }
        };
        let p = &self.tables.hint;
        let Some((first, last, col)) = self.table_lines(at) else {
            p.popdown();
            return;
        };
        // §6.1 G9: until GTK has measured the new rows they count 0 px, and
        // the table's place is wrong; the adjustment's `changed` signal
        // brings the next pass, once they are.
        let unmeasured = (first..=last)
            .any(|l| self.view.line_yrange(&self.view.iter_at(Pos::new(l, 0))).1 <= 0);
        if unmeasured {
            p.popdown();
            return;
        }
        let text = self.line_text(last);
        let lead = if last == first {
            col
        } else {
            table::row_start(&text)
        };
        let start = self.view.pos_rect(&self.iter(Pos::new(last, lead as i32)));
        // The line's last display line, if it wraps.
        let end = self
            .view
            .pos_rect(&self.iter(Pos::new(last, text.len() as i32)));
        let (x, y) =
            self.view
                .buffer_to_window_coords(gtk::TextWindowType::Widget, start.x(), end.y());
        let short = y + end.height() + HINT_ROOM - self.view.height();
        if fit
            && short > 0
            && let Some(adj) = self.view.vadjustment()
        {
            // Scrolling re-runs the position pass, which places the bar.
            fitted();
            adj.set_value(adj.value() + f64::from(short));
            return;
        }
        if y + end.height() < 0 || short > 0 {
            p.popdown();
            return;
        }
        p.set_pointing_to(Some(&gdk::Rectangle::new(
            x,
            y,
            HINT_ARROW_SPAN,
            end.height(),
        )));
        fitted();
        if p.is_visible() {
            p.present();
        } else {
            p.popup();
        }
    }
}

impl LiveEditor {
    /// ED-14, board B6: insert a table with a header row ("Column 1" to
    /// "Column 3") and one empty row at the cursor's line: in place of a
    /// blank line, or on a new line after a line with text, with a blank
    /// line around it where needed (ED-13). "Column 1" is selected and the
    /// hint bar shows. One undo step. The insert menu calls this.
    pub fn insert_table(&self) {
        let i = &self.inner;
        if !i.view.is_editable() {
            return;
        }
        let heads: Vec<String> = (1..=3)
            .map(|n| {
                // Translators: the header of a new table's nth column.
                gettext_f("Column {n}", &[("n", &n.to_string())])
            })
            .collect();
        let heads: Vec<&str> = heads.iter().map(String::as_str).collect();
        let t = table::new_table(&heads);
        let b = &i.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        let prev = (line > 0).then(|| i.line_text(line - 1));
        let next = (line + 1 < b.line_count()).then(|| i.line_text(line + 1));
        let placed = edit::place_block(
            prev.as_deref(),
            &i.line_text(line),
            next.as_deref(),
            &t.text,
        );
        let first = line + placed.splice.text[..placed.block_at].matches('\n').count() as i32;
        b.begin_user_action();
        let mut s = i.iter(Pos::new(line, placed.splice.range.start as i32));
        let mut e = i.iter(Pos::new(line, placed.splice.range.end as i32));
        if s != e {
            b.delete(&mut s, &mut e);
        }
        b.insert(&mut s, &placed.splice.text);
        b.select_range(
            &i.iter(Pos::new(first, t.select.end as i32)),
            &i.iter(Pos::new(first, t.select.start as i32)),
        );
        b.end_user_action();
        // The re-parse starts the visit (`track_table`).
        i.reparse_if_stale();
        if let Some(v) = i.tables.visit.borrow_mut().as_mut() {
            v.hint = true;
            v.fit = true;
        }
        i.schedule_position();
        i.view.scroll_mark_onscreen(&b.get_insert());
    }

    /// For tests: the hint bar (B6) is showing.
    pub fn table_hint_shown(&self) -> bool {
        self.inner.tables.hint.is_visible()
    }

    /// For tests: a visit is under way (the cursor is in a table, ED-14).
    pub fn in_table_visit(&self) -> bool {
        self.inner.tables.visit.borrow().is_some()
    }
}
```

In `crates/burrow/src/editor/writing.rs`, `table_key` hands a table line's
key to `table_command`, and `line_text` and `splice_lines` become
`pub(super)` for `tables.rs`:

```diff
diff --git a/crates/burrow/src/editor/writing.rs b/crates/burrow/src/editor/writing.rs
index 065abef..61d2b08 100644
--- a/crates/burrow/src/editor/writing.rs
+++ b/crates/burrow/src/editor/writing.rs
@@ -8,10 +8,10 @@
 //!   list items, and Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K, Ctrl+Shift+X (over
 //!   GtkSourceView's `change-number`) and Ctrl+Shift+H format. A key a
 //!   helper doesn't use goes on to GTK unchanged: Shift+Enter is a plain
 //!   line break, Ctrl+Shift+Tab still moves to the note header (§20), Tab
-//!   off a list inserts a tab. Tables' keys go to `table_key` first, the
-//!   seam for ED-14. An empty nested item's Enter outdents it (§20).
+//!   off a list inserts a tab. Tables' keys go to `table_key` first
+//!   (ED-14, `tables.rs`). An empty nested item's Enter outdents it (§20).
 //! - **Paste:** a URL pasted over text selected on one line makes
 //!   `[text](url)`; other text goes in as it is (its line breaks become the
 //!   note's, FILE-01).
 //! - Every helper's edit is one undo step, and only touches the text it is
@@ -44,9 +44,9 @@ struct LineKind {
 }
 
 impl Inner {
     /// The text of line `line`, without its line break.
-    fn line_text(&self, line: i32) -> String {
+    pub(super) fn line_text(&self, line: i32) -> String {
         let start = self.iter(Pos::new(line, 0));
         if start.line() != line {
             return String::new();
         }
@@ -205,15 +205,14 @@ impl Inner {
         let hi = (last + LIST_WINDOW).min(self.buffer.line_count() - 1);
         (lo, (lo..=hi).map(|l| self.line_text(l)).collect())
     }
 
-    /// The seam for Task 2's table keys (ED-14, §14), called first for
-    /// every key. `Some(taken)`: the key is the table's (Tab, Shift+Tab,
-    /// Enter, Ctrl+Shift+Enter or Esc on a table line), and the list keys
-    /// don't see it; `None`: not a table key. Until ED-14's helpers are
-    /// built, a table's keys go on to GTK (`Some(false)`). A line without a
-    /// `|` isn't a table's, so other lines don't re-parse here.
-    fn table_key(&self, key: gdk::Key, _mods: gdk::ModifierType) -> Option<bool> {
+    /// Table keys (ED-14, §14), called first for every key. `Some(taken)`:
+    /// the key is Tab, Shift+Tab, Enter, Ctrl+Shift+Enter or Esc on a table
+    /// line (`tables.rs` does it; other modifiers go on to GTK), and the
+    /// list keys don't see it; `None`: not a table key. A line without a
+    /// `|` isn't taken as a table's, so other lines don't re-parse here.
+    fn table_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> Option<bool> {
         use gdk::Key;
         if !matches!(
             key,
             Key::Tab
@@ -230,9 +229,10 @@ impl Inner {
         let line = b.iter_at_mark(&b.get_insert()).line();
         if !self.line_text(line).contains('|') {
             return None;
         }
-        self.line_kind(line).table.then_some(false)
+        let span = self.table_at_cursor()?;
+        Some(self.table_command(key, mods, span))
     }
 
     /// The key a formatting shortcut means: on a layout whose letters
     /// aren't Latin (Cyrillic, Greek…), the key in the same place on the
@@ -310,9 +310,9 @@ impl Inner {
     }
 
     /// Apply `splices` (lines counted from `base`) as one undo step. The
     /// cursor and selection move with the text they are in.
-    fn splice_lines(&self, base: i32, splices: &[LineSplice]) {
+    pub(super) fn splice_lines(&self, base: i32, splices: &[LineSplice]) {
         if splices.is_empty() {
             return;
         }
         let b = &self.buffer;
```

In `crates/burrow/src/editor/mod.rs`: the module, the field (made before the
`Rc`, as the link popup is), its dispose, the hint bar's end on focus leave,
its placement in the position idle, a fresh visit on `load`, on
`replace_keeping_position` and on `apply_edits`, and `track_table` in
`update_active` once the active set is computed:

```diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index 3e6f62f..8d83669 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -12,8 +12,9 @@ pub mod links;
 mod overlays;
 pub mod palette;
 mod restyle;
 pub mod spell;
+mod tables;
 pub mod tags;
 pub mod view;
 mod writing;
 
@@ -190,8 +191,10 @@ struct Inner {
     /// ED-18: pasted and dropped attachments.
     attach: attach::Attach,
     /// ED-22: spell check, once the app turns it on for this editor.
     spell: RefCell<Option<spell::Spell>>,
+    /// ED-14: the table visit and the hint bar.
+    tables: tables::Tables,
 }
 
 impl Inner {
     fn disconnect_adjustment(&self) {
@@ -205,8 +208,9 @@ impl Inner {
 
 impl Drop for Inner {
     fn drop(&mut self) {
         self.complete.dispose();
+        self.tables.dispose();
         let sm = adw::StyleManager::default();
         for h in self.style_handlers.take() {
             sm.disconnect(h);
         }
@@ -247,8 +251,9 @@ impl LiveEditor {
         let tags = Tags::new(&buffer.tag_table());
         tags.set_monospace(&tags::monospace_family());
         let view = LiveView::new(&buffer);
         let complete = complete::Completion::new(view.upcast_ref());
+        let tables = tables::Tables::new(view.upcast_ref());
         let front_warning = overlays::front_matter_warning();
         view.add_overlay(&front_warning, 0, 0);
         let inner = Rc::new(Inner {
             view,
@@ -285,8 +290,9 @@ impl LiveEditor {
             front_warning_at: Cell::new(None),
             find_active: Cell::new(false),
             attach: attach::Attach::default(),
             spell: RefCell::default(),
+            tables,
         });
         *inner.me.borrow_mut() = Rc::downgrade(&inner);
         inner.install_completion();
         inner.install_attach();
@@ -529,8 +535,10 @@ impl LiveEditor {
         let w = Rc::downgrade(&inner);
         focus.connect_leave(move |_| {
             if let Some(i) = w.upgrade() {
                 i.set_pointer_down(false);
+                // ED-14: the hint bar is for a table being edited.
+                i.end_table_hint();
             }
         });
         inner.view.add_controller(focus);
         // ED-05: refuse deletions that cross into hidden front matter. The
@@ -685,8 +693,9 @@ impl LiveEditor {
     /// first body position (ED-05).
     pub fn load(&self, text: &str) {
         let t = Instant::now();
         let b = &self.inner.buffer;
+        self.inner.forget_table_visit();
         // Loading is verbatim (ED-01): no conversion, whatever `set_newline`
         // said for the text before. The caller sets it again afterwards.
         self.inner.ending.set(None);
         {
@@ -751,8 +760,10 @@ impl LiveEditor {
             chars += len;
             at = r.end;
         }
         let b = &self.inner.buffer;
+        // ED-14: Burrow's edit isn't the user's change to a table.
+        self.inner.forget_table_visit();
         self.inner.state.borrow_mut().undoing = true;
         b.begin_user_action();
         // Back to front, so earlier offsets stay valid.
         for (s, e, new) in spans.into_iter().rev() {
@@ -790,8 +801,10 @@ impl LiveEditor {
     }
 
     fn replace_keeping_position(&self, text: &str, undoable: bool) {
         let b = &self.inner.buffer;
+        // ED-14: new text from disk isn't the user's change to a table.
+        self.inner.forget_table_visit();
         let cursor = self.cursor_pos();
         // `visible_lines` takes no x position, so it is safe on hidden text
         // (§6.1 G2).
         let top = self.inner.view.visible_lines().0;
@@ -1406,8 +1419,9 @@ impl Inner {
         glib::idle_add_local_once(move || {
             if let Some(i) = w.upgrade() {
                 i.position_pending.set(false);
                 i.position_overlays();
+                i.place_table_hint();
             }
         });
     }
 
@@ -2381,8 +2395,10 @@ impl Inner {
                 return;
             }
             active_elements(&st.model, self.cursor())
         };
+        // ED-14: the cursor may have come into or left a table.
+        self.track_table();
         let changed: Vec<usize> = {
             let st = self.state.borrow();
             new.iter()
                 .zip(&st.active)
```

In `crates/burrow/src/editor/restyle.rs`, at the end of `reparse_now` (an
edit can move the cursor in or out of a table):

```diff
diff --git a/crates/burrow/src/editor/restyle.rs b/crates/burrow/src/editor/restyle.rs
index 727478a..58e38f4 100644
--- a/crates/burrow/src/editor/restyle.rs
+++ b/crates/burrow/src/editor/restyle.rs
@@ -523,8 +523,10 @@ impl Inner {
             parse_us: (t1 - t0).as_micros(),
             style_us: t1.elapsed().as_micros(),
         };
         self.state.borrow_mut().timing = timing;
+        // ED-14: an edit may have taken the cursor into or out of a table.
+        self.track_table();
         if front_changed {
             self.emit_front_matter();
         }
         timing
```

The hint bar's style in `crates/burrow/src/style.css`, before the B3 hint
rules (keycaps keep the existing `label.keycap` rule):

```diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index f93f246..c06d1df 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -349,8 +349,16 @@ popover.backlinks list.navigation-sidebar > row {
   min-height: 0;
   padding: 8px 10px;
   border-radius: 8px;
 }
+/* B6's hint bar under a table just inserted (ED-14): one row of keycaps,
+   each with what it does, a size down from the text. */
+popover.table-hints > contents {
+  padding: 7px 12px;
+}
+popover.table-hints label:not(.keycap) {
+  font-size: 13px;
+}
 popover.wikilink-complete box.complete-hints {
   margin: 8px 10px 2px 10px;
 }
 /* B3's hints are a size down from the rows. */
```

Add `tables.rs` to `po/POTFILES` after `complete.rs`:

```diff
diff --git a/po/POTFILES b/po/POTFILES
index cfdf52a..42da269 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -10,8 +10,9 @@ crates/burrow/src/app/window/pane.rs
 crates/burrow/src/app/sidebar.rs
 crates/burrow/src/app/switcher.rs
 crates/burrow/src/editor/overlays.rs
 crates/burrow/src/editor/complete.rs
+crates/burrow/src/editor/tables.rs
 crates/burrow/src/app/vault/moving.rs
 crates/burrow/src/app/folder_popover.rs
 crates/burrow/src/app/move_dialog.rs
 crates/burrow/src/app/quick_switcher.rs
```

Run: `cargo build -q` (expect no warnings once Step 4's checks use the test
accessors), then `sh tools/i18n/update-pot.sh`.
Expected: `po/burrow.pot: 211 entries (including the header)`, with "Next
cell", "Shift+Tab", "Previous", "New row", "Ctrl+Shift+Enter", "New column",
"Done" and "Column {n}" (with its translator comment) new, and "Tab",
"Enter" and "Esc" gaining a `tables.rs` reference.

- [ ] **Step 4: Fidelity checks and the developer flag**

Create `crates/burrow/src/dev/tables.rs`, whole:

```rust
//! The table helpers' fidelity checks (spec ED-14, board B6, FILE-03), run
//! by `--fidelity` after the writing helpers. Keys go through
//! `LiveEditor::writing_key`, what the editor's capture-phase key controller
//! calls; the insert menu's entry is `LiveEditor::insert_table`.
//!
//! - Inserting puts an aligned three-column table on a blank line, or after
//!   a line with text, with blank lines around it, "Column 1" selected and
//!   the hint bar showing; one undo takes it out. Inserted at the bottom of
//!   the view, the view scrolls to make room for the bar.
//! - Tab, Shift+Tab and Enter move between cells (an escaped pipe stays in
//!   its cell; a pipe in code divides, as GFM says) and change nothing,
//!   in a table in a list item or a quote too; Tab on the last cell and
//!   Enter on the last row add a row, Ctrl+Shift+Enter a column, each one
//!   undo step, in the note's line ending. Esc leaves the table, adding a
//!   line when the table ends the note. Other modifiers go on to GTK.
//! - Leaving re-aligns only a table whose text changed during the visit, as
//!   one undo step; leaving by a key, a cursor move or a click (after the
//!   release) all count. A visit that only moves through the table leaves
//!   the text byte-identical and the buffer unchanged, so nothing is saved
//!   (FILE-03). Re-aligning keeps a list marker or quote before the table.
//!   A deleted table's visit doesn't pass to the table that moves up onto
//!   its line, and a load in the middle of a visit re-aligns nothing.
//! - Esc at the end of a CRLF note adds `\r\n`; a read-only view inserts no
//!   table.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use burrow_core::markdown::Pos;
use relm4::gtk::gdk::{Key, ModifierType as Mods};
use relm4::gtk::{self, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

/// The table B6 inserts.
const NEW: &str = "| Column 1 | Column 2 | Column 3 |\n\
                   |----------|----------|----------|\n\
                   |          |          |          |";

/// A note with an unaligned table on lines 2 to 4.
const NOTE: &str = "Intro\n\n| Name | Port |\n|---|---|\n| web | 80 |\n\nAfter\n";

/// Load `note` with the cursor at `at`.
fn fresh(ed: &LiveEditor, note: &str, at: Pos) {
    ed.load(note);
    ed.place_cursor(at);
    ed.reparse_now();
    pump(30);
}

/// The selection as (line, start column, end column), or the cursor's.
fn selection(ed: &LiveEditor) -> (i32, i32, i32) {
    let b = ed.buffer();
    let (s, e) = b.selection_bounds().unwrap_or_else(|| {
        (
            b.iter_at_mark(&b.get_insert()),
            b.iter_at_mark(&b.get_insert()),
        )
    });
    (s.line(), s.line_index(), e.line_index())
}

/// Type `text` at the cursor, as a key press does.
fn type_text(ed: &LiveEditor, text: &str) {
    let b = ed.buffer();
    b.begin_user_action();
    b.insert_at_cursor(text);
    b.end_user_action();
    ed.reparse_now();
}

/// Count the buffer's `changed` signals until the returned guard goes.
struct Changes {
    n: Rc<Cell<u32>>,
    buffer: sourceview5::Buffer,
    id: Option<gtk::glib::SignalHandlerId>,
}

impl Changes {
    fn watch(ed: &LiveEditor) -> Self {
        let n = Rc::new(Cell::new(0));
        let c = n.clone();
        let id = ed.buffer().connect_changed(move |_| c.set(c.get() + 1));
        Self {
            n,
            buffer: ed.buffer().clone(),
            id: Some(id),
        }
    }

    fn count(&self) -> u32 {
        self.n.get()
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.buffer.disconnect(id);
        }
    }
}

/// One undo, then the text.
fn undo(ed: &LiveEditor) -> String {
    ed.buffer().undo();
    ed.reparse_now();
    pump(30);
    ed.text()
}

pub fn run(ed: &LiveEditor, r: &mut Report) {
    insert(ed, r);
    hint_near_the_bottom(ed, r);
    moves(ed, r);
    adds(ed, r);
    leaving(ed, r);
    realign(ed, r);
}

fn insert(ed: &LiveEditor, r: &mut Report) {
    // On a blank line between paragraphs.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_table();
    pump(100);
    let text = ed.text();
    let sel = selection(ed);
    let hint = ed.table_hint_shown();
    let undone = undo(ed) == "a\n\nb\n";
    r.check(
        "insert_table puts B6's table on a blank line, blank lines around it, \"Column 1\" selected, the hint bar showing, one undo (ED-14, ED-13)",
        text == format!("a\n\n{NEW}\n\nb\n") && sel == (2, 2, 10) && hint && undone,
        || format!("{text:?}, selection {sel:?}, hint {hint}, undone {undone}"),
    );

    // After a line with text, at the note's end, and in a CRLF note.
    fresh(ed, "a\nb\n", Pos::new(0, 1));
    ed.insert_table();
    let mid = ed.text();
    fresh(ed, "a", Pos::new(0, 1));
    ed.insert_table();
    let end = ed.text();
    fresh(ed, "a\r\nb\r\n", Pos::new(0, 1));
    ed.set_newline("\r\n");
    ed.insert_table();
    let crlf = ed.text();
    let want_crlf = format!("a\r\n\r\n{}\r\n\r\nb\r\n", NEW.replace('\n', "\r\n"));
    r.check(
        "insert_table after a line with text goes on a new line after it, and takes the note's line ending (ED-13, FILE-01)",
        mid == format!("a\n\n{NEW}\n\nb\n")
            && end == format!("a\n\n{NEW}")
            && crlf == want_crlf,
        || format!("{mid:?}; {end:?}; {crlf:?}"),
    );

    // The hint bar goes when the cursor leaves, and the untouched table
    // isn't re-aligned.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_table();
    pump(100);
    let shown = ed.table_hint_shown();
    let inserted = ed.text();
    ed.place_cursor(Pos::new(0, 0));
    pump(100);
    r.check(
        "the hint bar shows while the new table is edited and goes when the cursor leaves it (B6)",
        shown && !ed.table_hint_shown() && !ed.in_table_visit() && ed.text() == inserted,
        || format!("shown {shown}, still {}", ed.table_hint_shown()),
    );
}

/// After an insert on the last line in view, the view makes room under the
/// new table and the hint bar shows there (it never flips over the table).
fn hint_near_the_bottom(ed: &LiveEditor, r: &mut Report) {
    let note: String = (0..200).map(|k| format!("Paragraph {k}.\n\n")).collect();
    ed.load(&note);
    pump(200);
    let v = ed.view().clone();
    // The last blank line in view.
    let bottom = v.visible_lines().1;
    let line = bottom - bottom % 2 - 1;
    ed.place_cursor(Pos::new(line.max(1), 0));
    ed.insert_table();
    pump(600);
    let shown = ed.table_hint_shown();
    // The table's last line: the row after "Column 1"'s two.
    let last = selection(ed).0 + 2;
    // Measured as the bar is placed: from the bottom of the line's text.
    let rect = v.pos_rect(&v.iter_at(Pos::new(last, i32::MAX)));
    let (_, wy) = v.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, rect.y());
    let room = v.height() - (wy + rect.height());
    r.check(
        "after an insert at the bottom of the view the view makes room and the hint bar shows under the table (B6)",
        shown && room >= 64,
        || format!("shown {shown}, {room} px under the table (line {last})"),
    );
}

fn moves(ed: &LiveEditor, r: &mut Report) {
    fresh(ed, NOTE, Pos::new(2, 3));
    let changes = Changes::watch(ed);
    let mut path = Vec::new();
    let mut taken = true;
    for (key, mods) in [
        (Key::Tab, Mods::empty()),
        (Key::Tab, Mods::empty()),
        (Key::Tab, Mods::empty()),
        (Key::ISO_Left_Tab, Mods::SHIFT_MASK),
        (Key::ISO_Left_Tab, Mods::SHIFT_MASK),
        (Key::Return, Mods::empty()),
    ] {
        taken &= ed.writing_key(key, mods);
        path.push(selection(ed));
    }
    // Shift+Tab in the first cell: taken, nothing happens.
    ed.place_cursor(Pos::new(2, 3));
    let first = ed.writing_key(Key::ISO_Left_Tab, Mods::SHIFT_MASK);
    let stayed = selection(ed) == (2, 3, 3);
    let want = [
        (2, 9, 13),
        (4, 2, 5),
        (4, 8, 10),
        (4, 2, 5),
        (2, 9, 13),
        (4, 8, 10),
    ];
    r.check(
        "Tab, Shift+Tab and Enter select the next, previous and lower cell; Shift+Tab in the first cell stays (ED-14)",
        taken && path == want && first && stayed && ed.text() == NOTE && changes.count() == 0,
        || format!("{path:?}, first {first} {stayed}, {} changes", changes.count()),
    );
    drop(changes);

    // An escaped pipe stays in its cell; a pipe in code divides (GFM,
    // §20), as the grid shows it.
    let note = "| a \\| b | `c|d` | e |\n|---|---|---|---|\n";
    fresh(ed, note, Pos::new(0, 2));
    let mut got = Vec::new();
    for _ in 0..3 {
        ed.writing_key(Key::Tab, Mods::empty());
        got.push(selection(ed));
    }
    r.check(
        "Tab steps over an escaped pipe, and stops at a pipe in inline code as GFM does (ED-14, §20)",
        got == [(0, 11, 13), (0, 14, 16), (0, 19, 20)],
        || format!("{got:?}"),
    );

    // A table in a list item and in a quote: the cells start after the
    // marker, and every row's prefix stays.
    let list = "- | a | b |\n  |---|---|\n  | 1 | 2 |\n";
    fresh(ed, list, Pos::new(0, 4));
    let mut path = Vec::new();
    for _ in 0..3 {
        ed.writing_key(Key::Tab, Mods::empty());
        path.push(selection(ed));
    }
    ed.writing_key(Key::Tab, Mods::empty());
    ed.place_cursor(Pos::new(4, 0));
    pump(100);
    let list_out = ed.text();
    let quote = "> | a | b |\n> |---|---|\n> | 1 | 2 |\n";
    fresh(ed, quote, Pos::new(2, 5));
    type_text(ed, "0");
    ed.place_cursor(Pos::new(3, 0));
    pump(100);
    let quote_out = ed.text();
    r.check(
        "a table in a list item or a quote moves by its own cells and re-aligns keeping - and > (ED-14)",
        path == [(0, 8, 9), (2, 4, 5), (2, 8, 9)]
            && list_out
                == "- | a   | b   |\n  |-----|-----|\n  | 1   | 2   |\n  |     |     |\n"
            && quote_out == "> | a   | b   |\n> |-----|-----|\n> | 10  | 2   |\n",
        || format!("{path:?}; {list_out:?}; {quote_out:?}"),
    );

    // Other modifiers go on to GTK.
    fresh(ed, NOTE, Pos::new(4, 3));
    let shift_enter = ed.writing_key(Key::Return, Mods::SHIFT_MASK);
    let ctrl_tab = ed.writing_key(Key::Tab, Mods::CONTROL_MASK);
    r.check(
        "Shift+Enter and Ctrl+Tab in a table go on to GTK (§14)",
        !shift_enter && !ctrl_tab,
        || format!("Shift+Enter {shift_enter}, Ctrl+Tab {ctrl_tab}"),
    );
}

fn adds(ed: &LiveEditor, r: &mut Report) {
    let t = "| a | b |\n|---|---|\n| c | d |\n";
    let press = |at: Pos, key: Key, mods: Mods| {
        fresh(ed, t, at);
        let taken = ed.writing_key(key, mods);
        let text = ed.text();
        let sel = selection(ed);
        let undone = undo(ed) == t;
        (taken, text, sel, undone)
    };
    let tab = press(Pos::new(2, 8), Key::Tab, Mods::empty());
    let enter = press(Pos::new(2, 6), Key::Return, Mods::empty());
    let col = press(
        Pos::new(0, 2),
        Key::Return,
        Mods::CONTROL_MASK | Mods::SHIFT_MASK,
    );
    let row = format!("{t}|   |   |\n");
    r.check(
        "Tab on the last cell and Enter on the last row add a row; Ctrl+Shift+Enter adds a column; one undo each (ED-14)",
        tab == (true, row.clone(), (3, 2, 2), true)
            && enter == (true, row, (3, 6, 6), true)
            && col
                == (
                    true,
                    "| a |     | b |\n|---|-----|---|\n| c |     | d |\n".into(),
                    (0, 6, 6),
                    true,
                ),
        || format!("{tab:?}; {enter:?}; {col:?}"),
    );

    // A new row takes the note's line ending.
    let crlf = t.replace('\n', "\r\n");
    fresh(ed, &crlf, Pos::new(2, 8));
    ed.set_newline("\r\n");
    ed.writing_key(Key::Tab, Mods::empty());
    let text = ed.text();
    r.check(
        "a new row takes the note's line ending (FILE-01)",
        text == format!("{crlf}|   |   |\r\n"),
        || format!("{text:?}"),
    );
}

fn leaving(ed: &LiveEditor, r: &mut Report) {
    // Esc: the line after the table; the table renders.
    fresh(ed, NOTE, Pos::new(4, 3));
    let taken = ed.writing_key(Key::Escape, Mods::empty());
    pump(50);
    let mid = (taken, selection(ed), ed.text(), ed.in_table_visit());
    let t = "| a | b |\n|---|---|\n| c | d |";
    fresh(ed, t, Pos::new(2, 3));
    let taken = ed.writing_key(Key::Escape, Mods::empty());
    pump(50);
    let end = (taken, selection(ed), ed.text());
    let undone = undo(ed) == t;
    let crlf = t.replace('\n', "\r\n");
    fresh(ed, &crlf, Pos::new(2, 3));
    ed.set_newline("\r\n");
    ed.writing_key(Key::Escape, Mods::empty());
    let crlf_out = ed.text();
    r.check(
        "Esc at the end of a CRLF note adds \\r\\n (ED-14, FILE-01)",
        crlf_out == format!("{crlf}\r\n"),
        || format!("{crlf_out:?}"),
    );
    r.check(
        "Esc moves to the line after the table, adding one when the table ends the note (ED-14)",
        mid == (true, (5, 0, 0), NOTE.to_string(), false)
            && end == (true, (3, 0, 0), format!("{t}\n"))
            && undone,
        || format!("{mid:?}; {end:?}, undone {undone}"),
    );
}

fn realign(ed: &LiveEditor, r: &mut Report) {
    let aligned = "Intro\n\n\
                   | Name      | Port |\n\
                   |-----------|------|\n\
                   | webserver | 80   |\n\n\
                   After\n";
    let typed = NOTE.replace("| web |", "| webserver |");

    // FILE-03: in, through every cell and out again, by keys and moves.
    fresh(ed, NOTE, Pos::new(0, 0));
    let changes = Changes::watch(ed);
    ed.place_cursor(Pos::new(2, 3));
    pump(30);
    // Port, web, 80: a fourth Tab would add a row.
    for _ in 0..3 {
        ed.writing_key(Key::Tab, Mods::empty());
    }
    ed.writing_key(Key::Escape, Mods::empty());
    pump(100);
    ed.place_cursor(Pos::new(3, 1));
    pump(30);
    ed.place_cursor(Pos::new(6, 0));
    pump(100);
    r.check(
        "moving through a table and leaving changes nothing: byte-identical, no buffer change, nothing to save (FILE-03, ED-14)",
        ed.text() == NOTE && changes.count() == 0,
        || format!("{} changes, {:?}", changes.count(), ed.text()),
    );
    drop(changes);

    // A change, then leaving by a cursor move (Down from the last row).
    fresh(ed, NOTE, Pos::new(4, 5));
    type_text(ed, "server");
    let before = ed.text();
    ed.view().emit_by_name::<()>(
        "move-cursor",
        &[&gtk::MovementStep::DisplayLines, &1i32, &false],
    );
    pump(100);
    let after = ed.text();
    let undone = undo(ed);
    // The undo put the cursor back in the table; leaving without a change
    // leaves it as it is.
    ed.place_cursor(Pos::new(6, 0));
    pump(100);
    let again = ed.text();
    r.check(
        "leaving a changed table re-aligns it as one undo step; leaving it unchanged after that doesn't (ED-14)",
        before == typed && after == aligned && undone == typed && again == typed,
        || format!("{after:?}; undone {undone:?}; again {again:?}"),
    );

    // By a click: not while the button is down, then on the release.
    fresh(ed, NOTE, Pos::new(4, 5));
    type_text(ed, "server");
    ed.set_pointer_down(true);
    ed.place_cursor(Pos::new(0, 2));
    pump(100);
    let held = ed.text();
    ed.set_pointer_down(false);
    pump(100);
    let released = ed.text();
    r.check(
        "a click out of a changed table re-aligns it after the release (ED-14, ED-04)",
        held == typed && released == aligned,
        || format!("held {held:?}; released {released:?}"),
    );

    // Esc out of a changed table.
    fresh(ed, NOTE, Pos::new(4, 5));
    type_text(ed, "server");
    ed.writing_key(Key::Escape, Mods::empty());
    pump(100);
    let esc = ed.text();
    r.check(
        "Esc out of a changed table re-aligns it (ED-14)",
        esc == aligned,
        || format!("{esc:?}"),
    );

    // A deleted table's visit doesn't pass to the next table.
    let two = "| a | b |\n|---|---|\n\n| x | y |\n|---|---|\n| 1 | 2 |\n";
    let b_only = "| x | y |\n|---|---|\n| 1 | 2 |\n";
    fresh(ed, two, Pos::new(0, 2));
    let buf = ed.buffer();
    buf.begin_user_action();
    let (mut s, mut e) = (
        ed.view().iter_at(Pos::new(0, 0)),
        ed.view().iter_at(Pos::new(3, 0)),
    );
    buf.delete(&mut s, &mut e);
    buf.end_user_action();
    ed.reparse_now();
    pump(50);
    ed.place_cursor(Pos::new(3, 0));
    pump(100);
    let left = ed.text();
    r.check(
        "deleting the visited table doesn't hand its visit to the table under it (ED-14)",
        left == b_only,
        || format!("{left:?}"),
    );

    // A load in the middle of a changed visit re-aligns nothing.
    fresh(ed, NOTE, Pos::new(4, 5));
    type_text(ed, "server");
    ed.load(NOTE);
    ed.place_cursor(Pos::new(4, 3));
    pump(30);
    ed.place_cursor(Pos::new(6, 0));
    pump(100);
    let loaded = ed.text();
    // A read-only view inserts no table.
    ed.view().set_editable(false);
    ed.place_cursor(Pos::new(1, 0));
    ed.insert_table();
    let read_only = ed.text();
    ed.view().set_editable(true);
    r.check(
        "a load mid-visit re-aligns nothing; a read-only view inserts no table (ED-14, FILE-03)",
        loaded == NOTE && read_only == NOTE,
        || format!("{loaded:?}; {read_only:?}"),
    );
}
```

Register it and run it after the writing checks:

```diff
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index 0f2ec2d..8fb7d92 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -154,8 +154,10 @@ pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -
     super::spell::run(ed, original, &mut r);
     ed.load(original);
     super::writing::run(ed, &mut r);
     ed.load(original);
+    super::tables::run(ed, &mut r);
+    ed.load(original);
     r
 }
 
 /// §6.1 G2, ED-21: the audit of `GtkSourceSearchContext` on hidden text.
diff --git a/crates/burrow/src/dev/mod.rs b/crates/burrow/src/dev/mod.rs
index b9b2168..a8cd99f 100644
--- a/crates/burrow/src/dev/mod.rs
+++ b/crates/burrow/src/dev/mod.rs
@@ -7,6 +7,7 @@ pub mod bench;
 pub mod bindings;
 pub mod fidelity;
 pub mod nav;
 pub mod spell;
+pub mod tables;
 pub mod window;
 pub mod writing;
```

Task 4's two checks that left table keys to GTK now expect ED-14's (Enter on
the last row adds a row; Ctrl+Tab in a table still goes to GTK):

```diff
diff --git a/crates/burrow/src/dev/writing.rs b/crates/burrow/src/dev/writing.rs
index 1c995c0..3496716 100644
--- a/crates/burrow/src/dev/writing.rs
+++ b/crates/burrow/src/dev/writing.rs
@@ -7,9 +7,9 @@
 //!   quotes and callouts (nesting kept), ends an empty item or `>` line, and
 //!   is plain in code, front matter, on a rule, with Shift held, and while
 //!   an input method composes. Line breaks take the note's ending. An empty
 //!   nested item outdents one level and shows as an item (§20); a table
-//!   line's Enter is the table's.
+//!   line's Enter is the table's (ED-14, `dev/tables.rs`).
 //! - Tab and Shift+Tab indent and outdent list items with their sub-items;
 //!   off a list (and Ctrl+Shift+Tab) they go on to GTK.
 //! - Each formatting key wraps a selection, inserts markers at a cursor
 //!   (its own undo step even straight after typing), works by key position
@@ -224,11 +224,15 @@ fn enter(ed: &LiveEditor, r: &mut Report) {
     // ISO_Enter is Enter too; a table line's Enter is the table's (ED-14).
     let iso = press(ed, "- a\n", end(0), Key::ISO_Enter, Mods::empty());
     let table = ret("| a | b |\n|---|---|\n| c | d |\n", end(2));
     r.check(
-        "ISO_Enter continues a list; Enter on a table line goes on to GTK",
-        iso.taken && iso.text == "- a\n- \n" && !table.taken,
-        || format!("{:?}, table taken {}", iso.text, table.taken),
+        "ISO_Enter continues a list; Enter on a table's last row is the table's (a new row, ED-14)",
+        iso.taken
+            && iso.text == "- a\n- \n"
+            && table.taken
+            && table.text == "| a | b |\n|---|---|\n| c | d |\n|   |   |\n"
+            && table.undone,
+        || format!("{:?}, table {}:{:?}", iso.text, table.taken, table.text),
     );
 
     // Splitting an item moves the rest of the line to the new item.
     let split = ret("- foo bar\n", Pos::new(0, 5));
@@ -379,13 +383,13 @@ fn tabs(ed: &LiveEditor, r: &mut Report) {
     let code = tab("```\n- a\n- b\n```\n", Pos::new(2, 3), Mods::empty());
     let table = tab(
         "| a | b |\n|---|---|\n| c | d |\n",
         Pos::new(2, 2),
-        Mods::empty(),
+        Mods::CONTROL_MASK,
     );
     let all = [&plain, &plain_back, &header, &ctrl, &code, &table];
     r.check(
-        "Tab and Shift+Tab off a list item, in code and in a table, Ctrl+Tab and Ctrl+Shift+Tab go on to GTK",
+        "Tab and Shift+Tab off a list item and in code, Ctrl+Tab (in a table too) and Ctrl+Shift+Tab go on to GTK",
         all.iter().all(|o| !o.taken),
         || {
             all.iter()
                 .map(|o| o.taken.to_string())
```

`--insert-table` for `--dev-open`, so B6 can be screenshotted before the
insert menu (Task 1) exists. It inserts 2.5 s after the window shows, after
`drive.sh` has sized the window:

```diff
diff --git a/crates/burrow/src/dev/args.rs b/crates/burrow/src/dev/args.rs
index e7ef5d7..4fc4780 100644
--- a/crates/burrow/src/dev/args.rs
+++ b/crates/burrow/src/dev/args.rs
@@ -35,12 +35,16 @@ pub struct DevArgs {
     /// Add the ED-24 spike's fake properties row to the note header.
     pub header_spike: bool,
     /// With `--header-spike`, run the focus/typing/popover probe and print it.
     pub probe: bool,
+    /// Insert a table at the cursor once the window shows (ED-14), as the
+    /// insert menu will.
+    pub insert_table: bool,
 }
 
 pub const USAGE: &str = "usage: burrow (--dev-open | --bench | --nav | --fidelity | --bindings) FILE \
-[--raw] [--cursor LINE:COL] [--scroll LINE] [--dark | --light] [--header-spike [--probe]]";
+[--raw] [--cursor LINE:COL] [--scroll LINE] [--dark | --light] [--header-spike [--probe]] \
+[--insert-table]";
 
 pub fn parse(args: impl IntoIterator<Item = String>) -> Result<DevArgs, String> {
     let mut mode = None;
     let mut file = None;
@@ -52,8 +56,9 @@ pub fn parse(args: impl IntoIterator<Item = String>) -> Result<DevArgs, String>
         scroll: None,
         dark: None,
         header_spike: false,
         probe: false,
+        insert_table: false,
     };
     let mut it = args.into_iter();
     while let Some(a) = it.next() {
         let m = match a.as_str() {
@@ -76,8 +81,9 @@ pub fn parse(args: impl IntoIterator<Item = String>) -> Result<DevArgs, String>
             "--dark" => out.dark = Some(true),
             "--light" => out.dark = Some(false),
             "--header-spike" => out.header_spike = true,
             "--probe" => out.probe = true,
+            "--insert-table" => out.insert_table = true,
             "--scroll" => {
                 let v = it.next().ok_or("--scroll needs LINE")?;
                 out.scroll = Some(v.parse().map_err(|_| format!("bad line {v:?}"))?);
             }
@@ -122,8 +128,18 @@ mod tests {
         let a = p("--dev-open n.md --header-spike --probe").unwrap();
         assert!(a.header_spike && a.probe);
     }
 
+    #[test]
+    fn insert_table_is_a_flag() {
+        assert!(!p("--dev-open n.md").unwrap().insert_table);
+        assert!(
+            p("--dev-open n.md --cursor 3:0 --insert-table")
+                .unwrap()
+                .insert_table
+        );
+    }
+
     #[test]
     fn each_mode_takes_a_file() {
         assert_eq!(p("--bench b.md").unwrap().mode, Mode::Bench);
         assert_eq!(p("--nav b.md").unwrap().mode, Mode::Nav);
diff --git a/crates/burrow/src/dev/window.rs b/crates/burrow/src/dev/window.rs
index 844332b..73f3340 100644
--- a/crates/burrow/src/dev/window.rs
+++ b/crates/burrow/src/dev/window.rs
@@ -74,8 +74,17 @@ impl SimpleComponent for DevWindow {
         }
         view.grab_focus();
         add_shortcuts(&root, &editor);
 
+        if args.insert_table {
+            // ED-14: once the window is laid out, so the hint bar has a
+            // place to point at, and after `drive.sh` has sized it (it
+            // starts its actions 1.5 s after the window shows).
+            let e = editor.clone();
+            gtk::glib::timeout_add_local_once(Duration::from_millis(2500), move || {
+                e.insert_table();
+            });
+        }
         if let Some(line) = args.scroll {
             let v = view.clone();
             gtk::glib::timeout_add_local_once(Duration::from_millis(300), move || {
                 v.scroll_to_pos(Pos::new(line, 0), 0.0);
```

- [ ] **Step 5: The binding audit and the spec**

```diff
diff --git a/docs/editor-notes.md b/docs/editor-notes.md
index e81b27b..781d6f7 100644
--- a/docs/editor-notes.md
+++ b/docs/editor-notes.md
@@ -17,9 +17,10 @@ GtkSourceView 5.22.0, is at the end of this file. Against Burrow's shortcuts:
 | Ctrl+/ (insert menu) | `select-all` (also Ctrl+KP_Divide) | Override in the capture phase, as ED-13 says; Ctrl+A still selects all | 7 |
 | Ctrl+Shift+X (strikethrough) | GtkSourceView `change-number` (−1) | Overridden in the capture phase (`editor/writing.rs`); always taken, even when it changes nothing, so `change-number` never runs. Fidelity check "Ctrl+Shift+X never reaches GtkSourceView's change-number" | 7 |
 | Alt+Left / Alt+Right (back / forward, NAV-07) | GtkSourceView `move-words` (−1 / +1) | The view handles the key before a window shortcut sees it. Claim Alt+Left/Right in a capture-phase controller on the window | 3 |
 | Ctrl+Enter (toggle task) | none | Handled by the editor in the capture phase (Task 14) | 2 |
-| Tab / Shift+Tab (tables, list indent) | Tab inserts a tab; Shift+Tab is GtkSourceView's unindent; Ctrl+Tab and Ctrl+Shift+Tab move focus | Capture phase (`editor/writing.rs`): taken on a list item's line only (ED-17), so Tab elsewhere still inserts a tab, Shift+Tab still unindents, and Ctrl+Shift+Tab still moves to the header (§20). Table lines are left for ED-14 | 7 |
+| Tab / Shift+Tab (tables, list indent) | Tab inserts a tab; Shift+Tab is GtkSourceView's unindent; Ctrl+Tab and Ctrl+Shift+Tab move focus | Capture phase (`editor/writing.rs`): taken on a table's line (ED-14, `editor/tables.rs`: next and previous cell; Shift+Tab in the first cell is taken and does nothing) and on a list item's line (ED-17), so Tab elsewhere still inserts a tab, Shift+Tab still unindents, and Ctrl+Tab and Ctrl+Shift+Tab still move focus (§20) | 7 |
+| Enter, Ctrl+Shift+Enter, Esc in a table (ED-14) | Enter commits a line break; Ctrl+Shift+Enter and Esc: none on the view | Capture phase, on a table's line only (`editor/tables.rs`): Enter moves down a row (or adds one), Ctrl+Shift+Enter adds a column, Esc leaves the table. Shift+Enter and Ctrl+Enter there go on as before. The link popup takes Enter and Esc first while it is open (ED-16) | 7 |
 | Enter, Shift+Enter (list and quote continuation) | none (the view commits a line break) | Capture phase: Enter on a list item or quote line only (ED-17, §20); Shift+Enter is always a plain line break | 7 |
 | Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K, Ctrl+M, Ctrl+F, Ctrl+N, Ctrl+O, Ctrl+Shift+B, Ctrl+Shift+F, Ctrl+Shift+H, Alt+Enter, F2, F9 | none | No clash (rechecked in milestone 7: no window accelerator uses Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K or Ctrl+Shift+H either) | — |
 | Ctrl+G / Ctrl+Shift+G (find next / previous, ED-21) | none on the view; every `GtkSearchEntry`'s own `next-match` / `previous-match` (the find bar's, and Move To…'s folder list steps with them) | A bubble-phase `GtkShortcutController` on the window, as F2: a focused search entry handles them first (§6.1 G16) | 6 |
 | Ctrl+F (find in note) while a dialog is open (quick switcher, Move To…, Unsaved Changes) | none | The window ignores `win.find`, `win.find-next` and `win.find-previous` while a dialog shows | 6 |
```

In the spec, §20, at the end of "Decided while planning milestone 7":

```diff
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index ab4d046..be9adc8 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -2246,8 +2246,54 @@ with rabbit ears, in `design/icon/`).
   and Ctrl+Shift+Tab still move focus.
 - **Enter stays cheap** (controller, Task 4 review, PERF-01): Enter reads
   the cursor's line first and re-parses only on a list, quote or table
   candidate, so a plain Enter costs nothing more.
+- **Table cells split at every unescaped pipe, code included**
+  (controller, Task 2 review, ED-14). The table helpers divide cells as GFM
+  and comrak do, so they agree with the grid (ED-12): `` `a|b` `` in a cell
+  is two cells. Cost: a pipe inside code in a table cell must be written
+  `\|`, as in GFM.
+- **Table helpers** (controller, Task 2 review, ED-14):
+  - **A visit** runs from the cursor coming into a table to it leaving, by a
+    key (Esc, an arrow), a click (after the release, ED-04) or any cursor
+    move. Re-alignment happens when the table's text on leaving differs from
+    its text on coming in, so typing and undoing back changes nothing. A
+    load, a reload (VLT-08) or Burrow's own edit (a link rewrite) starts a
+    fresh visit. Losing focus, switching notes and closing the window don't
+    count as leaving and don't re-align. An autosave during a visit saves the
+    unaligned text, and the re-alignment on leaving is a later save. A
+    deleted table's visit ends; it doesn't pass to a table that moves up onto
+    its line.
+  - **Re-alignment:** each column is as wide as its widest cell (at least 3),
+    padded as the delimiter row's colons say (left, centred, right). The
+    delimiter row is dashes across the slot, colons kept (`|:----|`), as on
+    board B6. A short row gets empty cells; a long row keeps its extra cells.
+    What comes before a row (a list marker, `>` markers, indentation) is
+    kept, and a table in a list item starts at the column the model gives.
+    An aligned table isn't touched.
+  - **Width** is counted in monospace columns: one per grapheme cluster, two
+    for an East Asian wide or fullwidth character or an emoji shown as emoji
+    by default. A symbol made emoji with U+FE0F counts one.
+  - **Moving:** Tab and Enter select the target cell's text (an empty cell
+    gets a cursor one space in). The delimiter row counts as the header.
+    Shift+Tab in the first cell is taken and does nothing (no unindent in a
+    table). Only cells written in the text are visited.
+  - **New rows** have the header's cell count, each as wide as its delimiter
+    cell, and the last row's prefix. **A new column** has an empty header and
+    5-wide cells, in the rows that have the cursor's cell; leaving fits it.
+  - **Modifiers:** the keys are taken only as listed in ED-14. Shift+Enter
+    still breaks the line (it can split a row), and Ctrl+Tab still moves
+    focus. A row without a `|` doesn't take the keys.
+  - **Raw mode** (Ctrl+M) keeps the helpers: ED-14 is about the cursor being
+    in a table, whatever the display.
+  - **The hint bar** shows from an insert until the visit ends or the view
+    loses focus. It sits under the table's last line, its arrow under the
+    first column; after an insert the view scrolls once to make room for it,
+    and it hides rather than cover the table when there is none.
+- **Inserted blocks at the top of a note** (controller, Task 2 review,
+  ED-13): a block whose first line is a dash rule (`---`, the divider) gets a
+  blank line before it on the note's first line, or it would open front
+  matter. A table or callout can start the note.
 
 ## 21. Revision history
 
 - **Rev 1** (2026-11-08): first complete draft.
```

- [ ] **Step 6: Verify**

Run:
```sh
cargo fmt --check
cargo clippy -q --workspace --all-targets -- -D warnings
cargo test -q --workspace
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md
tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md
```
Expected: fmt and clippy silent; 1121 tests pass; fidelity **319 PASS / 0
FAIL**, the 18 new lines being:
```
PASS insert_table puts B6's table on a blank line, blank lines around it, "Column 1" selected, the hint bar showing, one undo (ED-14, ED-13)
PASS insert_table after a line with text goes on a new line after it, and takes the note's line ending (ED-13, FILE-01)
PASS the hint bar shows while the new table is edited and goes when the cursor leaves it (B6)
PASS after an insert at the bottom of the view the view makes room and the hint bar shows under the table (B6)
PASS Tab, Shift+Tab and Enter select the next, previous and lower cell; Shift+Tab in the first cell stays (ED-14)
PASS Tab steps over an escaped pipe, and stops at a pipe in inline code as GFM does (ED-14, §20)
PASS a table in a list item or a quote moves by its own cells and re-aligns keeping - and > (ED-14)
PASS Shift+Enter and Ctrl+Tab in a table go on to GTK (§14)
PASS Tab on the last cell and Enter on the last row add a row; Ctrl+Shift+Enter adds a column; one undo each (ED-14)
PASS a new row takes the note's line ending (FILE-01)
PASS Esc at the end of a CRLF note adds \r\n (ED-14, FILE-01)
PASS Esc moves to the line after the table, adding one when the table ends the note (ED-14)
PASS moving through a table and leaving changes nothing: byte-identical, no buffer change, nothing to save (FILE-03, ED-14)
PASS leaving a changed table re-aligns it as one undo step; leaving it unchanged after that doesn't (ED-14)
PASS a click out of a changed table re-aligns it after the release (ED-14, ED-04)
PASS Esc out of a changed table re-aligns it (ED-14)
PASS deleting the visited table doesn't hand its visit to the table under it (ED-14)
PASS a load mid-visit re-aligns nothing; a read-only view inserts no table (ED-14, FILE-03)
```
(and Task 4's two table lines read "ISO_Enter continues a list; Enter on a
table's last row is the table's (a new row, ED-14)" and "Tab and Shift+Tab
off a list item and in code, Ctrl+Tab (in a table too) and Ctrl+Shift+Tab go
on to GTK"). The log has no GTK warning or critical; the container's portal
line is the only warning. Bench: every line PASS (keystroke p95 under 16 ms;
it is bimodal, ~9 or ~15 ms, as logged in Task 6).

Screenshots (look at each next to `design/mockups/B6-New-table.png`):
```sh
tools/xvfb/drive.sh t2-b6 "size 1000,880; wait 3; shot t2-b6-light" --dev-open docs/spike/home-server.md --cursor 8:0 --insert-table --light
tools/xvfb/drive.sh t2-b6d "size 1000,880; wait 3; shot t2-b6-dark" --dev-open docs/spike/home-server.md --cursor 8:0 --insert-table --dark
tools/xvfb/drive.sh t2-keys "size 1000,880; wait 3; type Host; key Tab; type Port; key Tab; type Notes; key Tab; type nas; key Tab; type 5000; key Return; type 9000; key ctrl+shift+Return; type x; wait 1; shot t2-keys-in; key Escape; wait 1; shot t2-keys-out" --dev-open docs/spike/home-server.md --cursor 8:0 --insert-table --light
```
- `t2-b6-light.png` / `t2-b6-dark.png`: between the paragraph and the
  warning callout, with a blank line each side, the raw table in monospace,
  `| Column 1 | Column 2 | Column 3 |`, `|----------|…|`, `|          |…|`,
  "Column 1" selected; under it the hint bar: keycaps Tab, Shift+Tab,
  Enter, Ctrl+Shift+Enter, Esc with "Next cell", "Previous", "New row",
  "New column", "Done", over the callout's title as in B6. Under Xvfb
  (no compositor) the popover has square corners, no shadow and its arrow
  area shows blank; on a desktop they draw.
- `t2-keys-in.png`: `| Host | Port |     | Notes |`, the delimiter with a
  5-dash new column, `| nas … | 5000 … |`, the added row `| … | 9000 … | x`
  with the cursor after `x`, the hint bar under the last row.
- `t2-keys-out.png`: after Esc, the table renders as a grid (Host, Port, an
  empty header, Notes; rows nas/5000 and 9000/x), the cursor on the blank
  line under it, no hint bar.

Real app (a throwaway vault):
```sh
mkdir -p target/t2-vault && printf '# Servers\n\nIntro line.\n\n| Name | Port |\n|---|---|\n| web | 80 |\n\nAfter the table.\n' > target/t2-vault/Servers.md
tools/xvfb/app.sh t2-app "wait 3; size 1000,700; wait 1; mtime Servers.md; click 400,315; wait 1; wshot t2-app-a; key Tab; key Tab; key shift+Tab; key Return; key Escape; key Down; wait 4; mtime Servers.md; wshot t2-app-b" target/t2-vault
tools/xvfb/app.sh t2-app2 "wait 3; size 1000,700; wait 1; click 400,315; wait 1; key Tab; key Tab; type webserver; wait 1; wshot t2-app2-a; key Escape; wait 4; wshot t2-app2-b; sh cat Servers.md; key ctrl+z; wait 4; wshot t2-app2-c; sh cat Servers.md" target/t2-vault
```
Expected: `t2-app` prints the same mtime twice (moving through the table
wrote nothing). `t2-app2` prints the re-aligned file
(`| Name      | Port |`, `|-----------|------|`, `| webserver | 80   |`), then
after Ctrl+Z the unaligned text with `| webserver | 80 |`.

Remove the container when done: `tools/xvfb/down.sh`.

A near-bottom insert (`tools/xvfb/drive.sh t2-fit "size 1000,880; wait 3;
shot t2-fit" --dev-open docs/spike/home-server.md --cursor 28:0
--insert-table --light`) scrolls the view once, after the new rows are
measured, so the table's last line has 64 px under it, and the bar shows
there. Capture it while the app runs (`drive.sh`'s own `shot` gave a
window-sized image without it in this run): start
`tools/xvfb/drive.sh t2-fit3 "size 1000,880; wait 14" --dev-open
docs/spike/home-server.md --cursor 28:0 --insert-table --light` in the
background, then after ~10 s `podman exec burrow-m7-draft sh -c 'DISPLAY=:99
import -window root /src/shots/t2-fit3.png'`. `shots/t2-fit3.png`: the table
at the bottom of the view, the hint bar under its last row, over the image
placeholder.

- [ ] **Step 7: Commit**

```sh
git add crates docs po
git commit -m "feat: table insertion and keyboard helpers (ED-14)" -m "Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>"
```

### Task 3: Callout insertion and the type picker

**Requirements:** ED-15 (insert `> [!note] Note` and a second line `> `,
"Note" selected; the **Callout Type** picker opens straight away with Note,
Tip, Warning and Danger, each with its icon and alias; Enter applies, Esc
keeps Note; the same picker reopens from a callout's icon and rewrites only
the `[!type]` text, board **B7**), ED-08's callout look
(`CalloutKind::from_type`, unchanged in effect), ED-13 (blank lines around
an inserted block, through Task 2's `place_block`), ED-23 (the keyboard way
in: Ctrl+Enter on a callout's first line), FILE-01 (the inserted lines take
the note's line ending), FILE-03 (choosing the current type, Esc, a cursor
move, a load or focus leaving changes nothing), §6.1 G1/G2 (the icon's
hit-test is Burrow's own), §14 (binding audit), §15 (copy through gettext),
THEME-01 (the picker's icon colours are libadwaita's named colours).

**Files:**
- Create: `crates/burrow-core/src/callout.rs` (+ 7 unit tests): `KINDS`,
  `Header` and `header` (the `[!type]` and title spans from the callout's
  `>` column), `new_callout`, `Retyped` and `retype` (rewrite the type, and
  the title when it is the old type's default title or reads as the written
  type; `None` for the callout's own type).
- Modify: `crates/burrow-core/src/markdown/model.rs` (`CalloutKind::known`,
  `name`, `alias`; `from_type` now `known(..).unwrap_or(Note)`),
  `crates/burrow-core/src/edit.rs` (`Splice::new` is `pub(crate)`),
  `crates/burrow-core/src/lib.rs`.
- Create: `crates/burrow/src/editor/callout.rs`: the picker (declared with
  `view!`), its keys, the icon click, Ctrl+Enter, the type change,
  `LiveEditor::insert_callout` and test hooks.
- Modify: `crates/burrow/src/editor/view.rs` (`callout_icon_rect`,
  `callout_icon_drawn`, `callout_icon_at`; the icon draw uses the rect),
  `crates/burrow/src/editor/mod.rs` (the `callouts` field, its dispose and
  install, the capture-phase keys moved into `Inner::editor_key` with the
  picker first and Ctrl+Enter's callout fallback, the icon in the click
  gesture, the focus-leave close, the position idle, `click_at` and
  `key_press` for tests), `crates/burrow/src/editor/complete.rs`
  (`Completion::close` is `pub(super)`; `Inner::complete_list`),
  `crates/burrow/src/style.css` (`popover.callout-picker`).
- Create: `crates/burrow/src/dev/callout.rs`: 14 fidelity checks.
- Modify: `crates/burrow/src/dev/fidelity.rs` (one call), `dev/mod.rs`,
  `dev/args.rs` and `dev/window.rs` (`--insert-callout`),
  `docs/editor-notes.md` (§14 and G2 audit rows),
  `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§20: the callout
  decisions), `po/POTFILES`, `po/burrow.pot`.

**Interfaces:**
```rust
// burrow_core::markdown::CalloutKind
impl CalloutKind {
    pub fn from_type(name: &str) -> Self;          // unchanged behaviour
    pub fn known(name: &str) -> Option<Self>;       // the four's names and aliases; None for others
    pub fn name(self) -> &'static str;              // "note", "tip", "warning", "danger"
    pub fn alias(self) -> Option<&'static str>;     // B7's hint: info, success, —, error
}
// burrow_core::callout
pub const KINDS: [CalloutKind; 4];
pub struct Header { pub ty: Range<usize>, pub title: Range<usize> }
pub fn header(line: &str, col: usize) -> Option<Header>;
pub fn new_callout(kind: CalloutKind, title: &str) -> (String, Range<usize>);
pub struct Retyped { pub splices: Vec<Splice>, pub title: Range<usize> }
pub fn retype(line: &str, col: usize, kind: CalloutKind,
              default_title: impl Fn(CalloutKind) -> String) -> Option<Retyped>;
// editor (contract with Task 1, as briefed)
impl LiveEditor {
    pub fn insert_callout(&self, kind: Option<CalloutKind>); // None: Note + picker; Some: that type, no picker
    pub fn key_press(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool; // tests: the editor's key controller
    pub fn callout_picker(&self) -> Option<CalloutKind>;     // tests: open, and its selection
    pub fn callout_picker_shown(&self) -> bool;              // tests
    pub fn callout_picker_esc_hint(&self) -> String;         // tests
    pub fn click_callout_row(&self, kind: CalloutKind);      // tests
    pub fn callout_icon_centre(&self, line: i32) -> Option<(f64, f64)>; // tests
}
// click_at now also hits a callout's icon.
// LiveView: callout_icon_rect(Pos) -> gdk::Rectangle, callout_icon_drawn(Pos) -> bool,
//           callout_icon_at(x, y) -> Option<Pos>
```

**Verification:** container-verified. `cargo test --workspace` 1128 pass;
clippy and fmt clean; fidelity r1 **333 PASS / 0 FAIL** (319 before, 14
new); release bench on long-5000 17 PASS / 0 FAIL on three runs (keystroke
p95 18.06, 10.82 and 11.58 ms; every verdict PASS, the known bimodal spread);
`shots/t3-bottom-open.png` and `shots/t3-bottom-applied.png` (inserted on
the last line in view of long-5000, the picker shows and takes keys),
`shots/t3-rowclick.png` (a real pointer click on the Tip row applies it);
screenshots `shots/t3-b7-light.png`, `shots/t3-b7-dark.png` (B7),
`shots/t3-keys-picked.png` and `shots/t3-keys-applied.png` (real Down, Down,
Return), `shots/t3-icon-open.png` and `shots/t3-icon-applied.png` (a click
on the icon reopens it), `shots/t3-ctrl-open.png` (real Ctrl+Return);
real-app runs `t3-app` (FILE-03: mtime unchanged after Enter on the same
type, Esc, and Down/Up/Enter back to it) and `t3-app2` (a type change saved;
Ctrl+Z restores it).

Work in `/home/ben/source/burrow-m7-draft` on `m7-draft`, after Task 2
(`27996bf`). The steps reproduce `cfb11a7` and its review fixes `3e31862`
together.
`export BURROW_XVFB_CONTAINER=burrow-m7-draft` for every container run.

**Decisions this task made** (recorded in spec §20 in Step 5, with the
Danger icon staying the editor's filled one): the title follows the type only while it is the old type's default
title or reads as the written type (`[!info] Info`); a choice in the picker
is its own undo step after the insertion's; Ctrl+Enter on a callout's first
line is the keyboard way in; any key but the picker's closes it and goes
on; an unknown type (`[!abstract]`) selects Note and its Esc hint reads
"Close"; the reopened picker's Esc hint names the callout's type ("Keep
Tip"); the picker hides (not closes) while its line is out of view, and a
key then closes it; opening it closes the link popup and the table hint
bar.

- [ ] **Step 1: The core callout module, tests first**

Create `crates/burrow-core/src/callout.rs`, whole:

```rust
//! Callouts (spec ED-15, board B7): the text of a new one, and changing a
//! callout's type. Pure: the editor (`editor/callout.rs`) applies the
//! splices.
//!
//! - **A new callout** is `> [!note] Note` and a second line `> `, with the
//!   title selected. The title is the type's name in the user's language,
//!   which the editor passes in.
//! - **Changing the type** rewrites only the `[!type]` text: the title is
//!   kept, unless it is still the old type's default title ("Note" →
//!   "Warning"), or reads as the type itself (`[!info] Info`). A fold
//!   marker (`[!tip]-`) stays. Choosing the type the callout already has
//!   (an alias too: `[!success]` is a tip) changes nothing (FILE-03).

use crate::edit::Splice;
use crate::markdown::CalloutKind;
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

/// A callout's first line from its `>`: the same rule as the parser's
/// (`markdown::parse`).
static HEADER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t]*>[ \t]?\[!([A-Za-z-]+)\][+-]?[ \t]*").unwrap());

/// The four types the picker lists, in B7's order.
pub const KINDS: [CalloutKind; 4] = [
    CalloutKind::Note,
    CalloutKind::Tip,
    CalloutKind::Warning,
    CalloutKind::Danger,
];

/// Where a callout's first line holds its parts (bytes in the line).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The type's text, inside `[!` and `]`.
    pub ty: Range<usize>,
    /// The title, without the spaces after it (empty at the line's end).
    pub title: Range<usize>,
}

/// The header of the callout whose `>` is at byte `col` of `line` (after a
/// list marker or an outer quote's `>`), if `line` starts one.
pub fn header(line: &str, col: usize) -> Option<Header> {
    let col = col.min(line.len());
    let rest = line.get(col..)?;
    let c = HEADER_RE.captures(rest)?;
    let ty = c.get(1)?.range();
    let start = col + c.get(0)?.end();
    let end = line.trim_end().len().max(start);
    Some(Header {
        ty: col + ty.start..col + ty.end,
        title: start..end,
    })
}

/// A new callout of `kind` titled `title`, as `"\n"`-joined lines, and
/// where the title is in its first line.
pub fn new_callout(kind: CalloutKind, title: &str) -> (String, Range<usize>) {
    let head = format!("> [!{}] ", kind.name());
    let at = head.len();
    (format!("{head}{title}\n> "), at..at + title.len())
}

/// A type change for one callout's first line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retyped {
    /// In order, on the line, not overlapping.
    pub splices: Vec<Splice>,
    /// Where the title is once they are made.
    pub title: Range<usize>,
}

/// Make the callout whose `>` is at byte `col` of `line` a `kind` one.
/// `default_title` is a type's default title (the editor's translated
/// names). `None`: not a callout's first line, or `kind` is its type
/// already, so nothing changes (FILE-03).
pub fn retype(
    line: &str,
    col: usize,
    kind: CalloutKind,
    default_title: impl Fn(CalloutKind) -> String,
) -> Option<Retyped> {
    let h = header(line, col)?;
    let written = &line[h.ty.clone()];
    let old = CalloutKind::known(written);
    if old == Some(kind) {
        return None;
    }
    let name = kind.name();
    let mut splices = vec![Splice::new(h.ty.clone(), name)];
    let title = &line[h.title.clone()];
    let is_default = !title.is_empty()
        && (old.is_some_and(|k| default_title(k) == title) || title.eq_ignore_ascii_case(written));
    let new_title = if is_default {
        let t = default_title(kind);
        splices.push(Splice::new(h.title.clone(), t.clone()));
        t
    } else {
        title.to_string()
    };
    let start = h.title.start + name.len() - h.ty.len();
    Some(Retyped {
        splices,
        title: start..start + new_title.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(k: CalloutKind) -> String {
        match k {
            CalloutKind::Note => "Note",
            CalloutKind::Tip => "Tip",
            CalloutKind::Warning => "Warning",
            CalloutKind::Danger => "Danger",
        }
        .to_string()
    }

    /// The line after retyping, and its title.
    fn re(line: &str, col: usize, kind: CalloutKind) -> Option<(String, String)> {
        let r = retype(line, col, kind, titles)?;
        let mut out = line.to_string();
        for s in r.splices.iter().rev() {
            out.replace_range(s.range.clone(), &s.text);
        }
        let title = out[r.title.clone()].to_string();
        Some((out, title))
    }

    #[test]
    fn known_types_and_aliases() {
        assert_eq!(CalloutKind::known("note"), Some(CalloutKind::Note));
        assert_eq!(CalloutKind::known("Info"), Some(CalloutKind::Note));
        assert_eq!(CalloutKind::known("success"), Some(CalloutKind::Tip));
        assert_eq!(CalloutKind::known("FAQ"), Some(CalloutKind::Warning));
        assert_eq!(CalloutKind::known("error"), Some(CalloutKind::Danger));
        assert_eq!(CalloutKind::known("abstract"), None);
        // Unknown types still render as notes.
        assert_eq!(CalloutKind::from_type("abstract"), CalloutKind::Note);
        let names: Vec<_> = KINDS.iter().map(|k| k.name()).collect();
        assert_eq!(names, ["note", "tip", "warning", "danger"]);
        let aliases: Vec<_> = KINDS.iter().map(|k| k.alias()).collect();
        assert_eq!(
            aliases,
            [Some("info"), Some("success"), None, Some("error")]
        );
    }

    #[test]
    fn a_new_callout_is_two_lines_with_its_title_marked() {
        let (text, t) = new_callout(CalloutKind::Note, "Note");
        assert_eq!(text, "> [!note] Note\n> ");
        assert_eq!(&text[t], "Note");
        let (text, t) = new_callout(CalloutKind::Warning, "Achtung");
        assert_eq!(text, "> [!warning] Achtung\n> ");
        assert_eq!(&text[t], "Achtung");
    }

    #[test]
    fn the_header_is_found_from_the_quote_column() {
        let h = header("> [!tip] Remember this  ", 0).unwrap();
        assert_eq!(h.ty, 4..7);
        assert_eq!(h.title, 9..22);
        // In a list item, and in an outer quote.
        let h = header("- > [!note] x", 2).unwrap();
        assert_eq!(h.ty, 6..10);
        assert_eq!(h.title, 12..13);
        assert_eq!(header("> > [!danger]", 2).unwrap().ty, 6..12);
        // No title: an empty range at the end.
        let h = header("> [!note]", 0).unwrap();
        assert_eq!(h.title, 9..9);
        // A fold marker sits between the type and the title.
        assert_eq!(header("> [!tip]- Folded", 0).unwrap().title, 10..16);
        assert_eq!(header("> plain quote", 0), None);
        assert_eq!(header("> [!note] x", 9), None);
    }

    #[test]
    fn retyping_rewrites_only_the_type_and_keeps_a_title() {
        assert_eq!(
            re("> [!tip] Remember this", 0, CalloutKind::Warning),
            Some(("> [!warning] Remember this".into(), "Remember this".into()))
        );
        // The fold marker and the spaces stay.
        assert_eq!(
            re("> [!note]-  Folded ", 0, CalloutKind::Danger).unwrap().0,
            "> [!danger]-  Folded "
        );
        // Nested: only the callout's own `[!type]`.
        assert_eq!(
            re("- > [!note] x", 2, CalloutKind::Tip).unwrap().0,
            "- > [!tip] x"
        );
        // No title: none is added.
        assert_eq!(
            re("> [!note]", 0, CalloutKind::Tip),
            Some(("> [!tip]".into(), String::new()))
        );
    }

    #[test]
    fn a_default_title_follows_the_type() {
        // The old type's default title.
        assert_eq!(
            re("> [!note] Note", 0, CalloutKind::Warning),
            Some(("> [!warning] Warning".into(), "Warning".into()))
        );
        assert_eq!(
            re("> [!warning] Warning", 0, CalloutKind::Note),
            Some(("> [!note] Note".into(), "Note".into()))
        );
        // A title that reads as the written type, an alias too.
        assert_eq!(
            re("> [!info] Info", 0, CalloutKind::Tip).unwrap().0,
            "> [!tip] Tip"
        );
        assert_eq!(
            re("> [!abstract] abstract", 0, CalloutKind::Note)
                .unwrap()
                .0,
            "> [!note] Note"
        );
        // Another type's default title is the user's text.
        assert_eq!(
            re("> [!tip] Note", 0, CalloutKind::Danger).unwrap().0,
            "> [!danger] Note"
        );
    }

    #[test]
    fn the_current_type_changes_nothing() {
        assert_eq!(re("> [!note] Note", 0, CalloutKind::Note), None);
        // Aliases are that type.
        assert_eq!(re("> [!success] Done", 0, CalloutKind::Tip), None);
        assert_eq!(re("> [!info] x", 0, CalloutKind::Note), None);
        assert_eq!(re("> [!ERROR] x", 0, CalloutKind::Danger), None);
        // A type that isn't one of the four is rewritten, Note too.
        assert_eq!(
            re("> [!abstract] Sum", 0, CalloutKind::Note).unwrap().0,
            "> [!note] Sum"
        );
        // Not a callout.
        assert_eq!(re("> quote", 0, CalloutKind::Tip), None);
    }
}
```

Modify `crates/burrow-core/src/lib.rs` (register the module), as this diff against `27996bf`:

```diff
diff --git a/crates/burrow-core/src/lib.rs b/crates/burrow-core/src/lib.rs
index ba8227a..9f9839b 100644
--- a/crates/burrow-core/src/lib.rs
+++ b/crates/burrow-core/src/lib.rs
@@ -1,7 +1,8 @@
 //! Burrow's GTK-free core (spec §16).
 
 pub mod attach;
+pub mod callout;
 pub mod doc;
 pub mod edit;
 pub mod fixture;
 pub mod frontmatter;
```

Modify `crates/burrow-core/src/edit.rs` (`Splice::new` for the callout module), as this diff against `27996bf`:

```diff
diff --git a/crates/burrow-core/src/edit.rs b/crates/burrow-core/src/edit.rs
index bcc9075..9130596 100644
--- a/crates/burrow-core/src/edit.rs
+++ b/crates/burrow-core/src/edit.rs
@@ -16,9 +16,9 @@ pub struct Splice {
     pub text: String,
 }
 
 impl Splice {
-    fn new(range: Range<usize>, text: impl Into<String>) -> Self {
+    pub(crate) fn new(range: Range<usize>, text: impl Into<String>) -> Self {
         Self {
             range,
             text: text.into(),
         }
```

Modify `crates/burrow-core/src/markdown/model.rs` (`known`, `name`, `alias`), as this diff against `27996bf`:

```diff
diff --git a/crates/burrow-core/src/markdown/model.rs b/crates/burrow-core/src/markdown/model.rs
index cd87662..76b7fd1 100644
--- a/crates/burrow-core/src/markdown/model.rs
+++ b/crates/burrow-core/src/markdown/model.rs
@@ -14,14 +14,44 @@ pub enum CalloutKind {
 }
 
 impl CalloutKind {
     /// Obsidian callout type names, mapped to the four v1 kinds (spec ED-07).
+    /// A type that isn't one of them renders as a note.
     pub fn from_type(name: &str) -> Self {
-        match name.to_ascii_lowercase().as_str() {
+        Self::known(name).unwrap_or(Self::Note)
+    }
+
+    /// The kind a type name is written for: the four kinds' names and their
+    /// aliases (ED-15: the type picker's current type). `None` for any
+    /// other type (`abstract`, `todo`, …).
+    pub fn known(name: &str) -> Option<Self> {
+        Some(match name.to_ascii_lowercase().as_str() {
+            "note" | "info" => Self::Note,
             "tip" | "success" | "check" | "done" | "hint" | "important" => Self::Tip,
             "warning" | "caution" | "attention" | "question" | "help" | "faq" => Self::Warning,
             "danger" | "error" | "failure" | "fail" | "missing" | "bug" => Self::Danger,
-            _ => Self::Note,
+            _ => return None,
+        })
+    }
+
+    /// The type name Burrow writes (`[!note]`).
+    pub fn name(self) -> &'static str {
+        match self {
+            Self::Note => "note",
+            Self::Tip => "tip",
+            Self::Warning => "warning",
+            Self::Danger => "danger",
+        }
+    }
+
+    /// The alias the type picker shows beside the name (board B7: "also
+    /// info").
+    pub fn alias(self) -> Option<&'static str> {
+        match self {
+            Self::Note => Some("info"),
+            Self::Tip => Some("success"),
+            Self::Warning => None,
+            Self::Danger => Some("error"),
         }
     }
 }
 
```

Run:
```sh
cargo test -q -p burrow-core --lib callout
```
Expected: before `model.rs` has `known`, `name` and `alias`, the module
doesn't compile; with them, `7 passed`.

- [ ] **Step 2: The icon as a click target in `LiveView`**

Modify `crates/burrow/src/editor/view.rs` (the icon's rectangle, shared by the draw and the hit-test), as this diff against `27996bf`:

```diff
diff --git a/crates/burrow/src/editor/view.rs b/crates/burrow/src/editor/view.rs
index 90c5cac..daff7e2 100644
--- a/crates/burrow/src/editor/view.rs
+++ b/crates/burrow/src/editor/view.rs
@@ -837,21 +837,65 @@ impl LiveView {
         for (at, kind) in self.imp().icons.borrow().iter() {
             if at.line < first || at.line > last {
                 continue;
             }
-            let r = self.pos_rect(&self.iter_at(*at));
-            let size = 16;
+            let r = self.callout_icon_rect(*at);
+            let size = CALLOUT_ICON;
             let icon = self.callout_paintable(*kind, size);
-            let x = margin + BLOCK_INSET;
-            let y = r.y() + (r.height() - size) / 2;
             snapshot.save();
-            snapshot.translate(&graphene::Point::new(x as f32, y as f32));
+            snapshot.translate(&graphene::Point::new(r.x() as f32, r.y() as f32));
             icon.snapshot_symbolic(snapshot, size as f64, size as f64, &[pal.callout(*kind).fg]);
             snapshot.restore();
         }
     }
+
+    /// Where the icon of the callout whose title starts at `at` is drawn,
+    /// in buffer coordinates: at the box's inset, centred on the title's
+    /// line, from the cursor's own locations (§6.1 G1).
+    pub fn callout_icon_rect(&self, at: Pos) -> gdk::Rectangle {
+        let r = self.pos_rect(&self.iter_at(at));
+        let x = self.column_margin() + BLOCK_INSET;
+        let y = r.y() + (r.height() - CALLOUT_ICON) / 2;
+        gdk::Rectangle::new(x, y, CALLOUT_ICON, CALLOUT_ICON)
+    }
+
+    /// An icon is drawn for the callout whose title starts at `at`.
+    pub fn callout_icon_drawn(&self, at: Pos) -> bool {
+        self.imp().icons.borrow().iter().any(|(p, _)| *p == at)
+    }
+
+    /// ED-15: the callout icon under a pointer at (x, y) in the view's
+    /// widget coordinates, as the title position it was drawn for. Burrow's
+    /// own hit-test over the drawn icons (§6.1 G1, G2): no GTK position
+    /// look-up, so it is safe on the hidden `> [!type]` before the title.
+    pub fn callout_icon_at(&self, x: f64, y: f64) -> Option<Pos> {
+        let (bx, by) =
+            self.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
+        let (first, last) = self.visible_lines();
+        self.imp()
+            .icons
+            .borrow()
+            .iter()
+            .filter(|(at, _)| (first..=last).contains(&at.line))
+            .map(|(at, _)| *at)
+            .find(|at| {
+                let r = self.callout_icon_rect(*at);
+                let p = CALLOUT_ICON_SLOP;
+                bx >= r.x() - p
+                    && bx < r.x() + r.width() + p
+                    && by >= r.y() - p
+                    && by < r.y() + r.height() + p
+            })
+    }
 }
 
+/// A callout icon's size, in px (R1).
+const CALLOUT_ICON: i32 = 16;
+/// How far round a callout icon a click still hits it (ED-15), in px: less
+/// than the gap to the title, so a click on the title's first letter is
+/// the text's.
+const CALLOUT_ICON_SLOP: i32 = 3;
+
 /// Whether the character at `it` is hidden (an invisible tag is on it).
 fn is_hidden(it: &gtk::TextIter) -> bool {
     it.tags().iter().any(|t| t.is_invisible())
 }
```

The hit-test reads only the drawn icons' rectangles, each from the cursor
locations of its title's start (§6.1 G1); no GTK position look-up runs, so
the hidden `> [!type]` before the title can't reach G2.

- [ ] **Step 3: The editor side: picker, keys, icon, insert**

Create `crates/burrow/src/editor/callout.rs`, whole:

```rust
//! Callouts in the editor (spec ED-15, board B7): inserting one, and the
//! Callout Type picker. The text rules are `burrow_core::callout`.
//!
//! - **Inserting** puts `> [!note] Note` and a second line `> ` at the
//!   cursor's line (as the insert menu places blocks, ED-13), with "Note"
//!   selected, and opens the picker pointing at the title. Choosing a type
//!   there changes it as below, its default title too, and keeps the title
//!   selected; Esc keeps Note. The insertion and the choice are an undo
//!   step each.
//! - **The picker reopens** from a callout's icon (a click, hit-tested by
//!   `LiveView::callout_icon_at`, §6.1 G1/G2) or, from the keyboard,
//!   Ctrl+Enter on a callout's first line (ED-23, as Ctrl+Enter toggles a
//!   task). The callout's type is selected; choosing another rewrites the
//!   `[!type]` text (and a default title), as one undo step. Choosing the
//!   same type, Esc, a click elsewhere or focus leaving changes nothing
//!   (FILE-03).
//! - **Keys:** the editor keeps the focus. While the picker is open, Up,
//!   Down, Enter and Esc go to it from the editor's capture-phase key
//!   controller (`Inner::editor_key`); any other key closes it and goes on
//!   to the text, so typing replaces the selected title.

use super::view::callout_icon;
use super::{Inner, LiveEditor};
use crate::i18n::{gettext, gettext_f};
use burrow_core::callout::{self, KINDS};
use burrow_core::edit;
use burrow_core::markdown::{CalloutKind, ElementKind, Pos};
use relm4::gtk::{self, gdk, prelude::*};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::view;
use std::cell::{Cell, RefCell};

/// What the picker points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Anchor {
    /// The title of a callout just inserted (B7).
    Title,
    /// The callout's icon, which was clicked.
    Icon,
    /// The `[!type]` text, showing while the cursor is on the line.
    Type,
}

/// The callout the picker is open for.
struct Target {
    /// At the start of the callout's first line. Left gravity, so it stays
    /// there while that line is rewritten.
    mark: gtk::TextMark,
    /// The byte column of the callout's `>` on that line.
    col: usize,
    /// The type it has, if its written type is one of the four's names or
    /// aliases.
    current: Option<CalloutKind>,
    /// Just inserted: a choice leaves the title selected.
    inserted: bool,
    anchor: Anchor,
}

pub(super) struct Callouts {
    picker: gtk::Popover,
    list: gtk::ListBox,
    /// "Keep Note" in the footer: Esc keeps the callout's type.
    esc_hint: gtk::Label,
    target: RefCell<Option<Target>>,
    /// Burrow is making the change chosen: its own edits and cursor moves
    /// don't close the picker.
    busy: Cell<bool>,
}

/// A type's name in the picker, and a new callout's default title.
pub(super) fn kind_label(kind: CalloutKind) -> String {
    match kind {
        // Translators: a callout type, in the Callout Type picker; also the
        // title a new callout of that type gets (and so for Tip, Warning
        // and Danger).
        CalloutKind::Note => gettext("Note"),
        CalloutKind::Tip => gettext("Tip"),
        CalloutKind::Warning => gettext("Warning"),
        CalloutKind::Danger => gettext("Danger"),
    }
}

/// B7's picker: the title, a row per type, and the key hints.
fn picker() -> (gtk::Popover, gtk::ListBox, gtk::Label) {
    view! {
        popover = gtk::Popover {
            // The editor keeps the focus and the keys; the picker only
            // shows (ED-15, as the link popup, ED-16).
            set_autohide: false,
            set_focusable: false,
            set_position: gtk::PositionType::Bottom,
            set_halign: gtk::Align::Start,
            set_offset: (-12, 4),
            add_css_class: "callout-picker",

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_width_request: 308,

                gtk::Label {
                    set_label: &gettext("Callout Type"),
                    set_xalign: 0.0,
                    add_css_class: "picker-title",
                },

                #[name = "list"]
                gtk::ListBox {
                    set_selection_mode: gtk::SelectionMode::Browse,
                    set_focusable: false,
                    add_css_class: "navigation-sidebar",
                    update_property: &[gtk::accessible::Property::Label(&gettext("Callout Type"))],
                },

                gtk::Box {
                    add_css_class: "complete-hints",
                    set_spacing: 12,

                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: "↑↓",
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Choose"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Enter"),
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Apply"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Esc"),
                            add_css_class: "keycap",
                        },
                        #[name = "esc_hint"]
                        gtk::Label {
                            add_css_class: "dim-label",
                        },
                    },
                },
            }
        }
    }
    for kind in KINDS {
        list.append(&row(kind));
    }
    (popover, list, esc_hint)
}

/// B7's hint beside a type: another name it is written with.
fn alias_hint(kind: CalloutKind) -> String {
    kind.alias()
        // Translators: beside a callout type in the picker; {alias} is
        // another Markdown name for it (info, success, error), as written.
        .map(|a| gettext_f("also {alias}", &[("alias", a)]))
        .unwrap_or_default()
}

/// What a screen reader says for a type's row.
fn spoken(kind: CalloutKind) -> String {
    let alias = alias_hint(kind);
    if alias.is_empty() {
        kind_label(kind)
    } else {
        format!("{}, {alias}", kind_label(kind))
    }
}

/// A type's row: its icon in its colour, its name, and its alias.
fn row(kind: CalloutKind) -> gtk::ListBoxRow {
    let alias = alias_hint(kind);
    view! {
        row = gtk::ListBoxRow {
            set_focusable: false,

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 10,

                gtk::Image {
                    set_icon_name: Some(callout_icon(kind)),
                    add_css_class: &format!("callout-{}", kind.name()),
                },
                gtk::Label {
                    set_label: &kind_label(kind),
                    set_xalign: 0.0,
                    set_hexpand: true,
                },
                gtk::Label {
                    set_label: &alias,
                    set_visible: !alias.is_empty(),
                    add_css_class: "dim-label",
                    add_css_class: "alias",
                },
            },
        }
    }
    row.update_property(&[gtk::accessible::Property::Label(&spoken(kind))]);
    row
}

impl Callouts {
    /// The picker is parented to `view`, as the link popup is.
    pub(super) fn new(view: &gtk::TextView) -> Self {
        let (picker, list, esc_hint) = picker();
        picker.set_parent(view);
        Self {
            picker,
            list,
            esc_hint,
            target: RefCell::new(None),
            busy: Cell::new(false),
        }
    }

    /// Before the view goes: a popover left parented to it would warn.
    pub(super) fn dispose(&self) {
        self.close();
        self.picker.unparent();
    }

    /// Close without a choice: nothing changes.
    fn close(&self) {
        if let Some(t) = self.target.borrow_mut().take()
            && !t.mark.is_deleted()
            && let Some(b) = t.mark.buffer()
        {
            b.delete_mark(&t.mark);
        }
        self.picker.popdown();
    }

    fn is_open(&self) -> bool {
        self.target.borrow().is_some()
    }

    /// The selected row's type.
    fn selected(&self) -> CalloutKind {
        let at = self.list.selected_row().map_or(0, |r| r.index().max(0));
        KINDS[(at as usize).min(KINDS.len() - 1)]
    }

    fn select(&self, kind: CalloutKind) {
        let at = KINDS.iter().position(|k| *k == kind).unwrap_or(0);
        // Unselected first, so the row is announced even when it was
        // selected last time.
        self.list.unselect_all();
        if let Some(r) = self.list.row_at_index(at as i32) {
            self.list.select_row(Some(&r));
        }
    }
}

/// A key that only modifies others: it leaves the picker open.
fn is_modifier(key: gdk::Key) -> bool {
    use gdk::Key as K;
    matches!(
        key,
        K::Shift_L
            | K::Shift_R
            | K::Control_L
            | K::Control_R
            | K::Alt_L
            | K::Alt_R
            | K::Meta_L
            | K::Meta_R
            | K::Super_L
            | K::Super_R
            | K::ISO_Level3_Shift
            | K::Caps_Lock
            | K::Num_Lock
    )
}

impl Inner {
    /// Wire the picker to this editor: row clicks, the announcement of the
    /// selection, and closing when the text or the cursor changes. Called
    /// once, after the editor is in its `Rc`.
    pub(super) fn install_callouts(self: &std::rc::Rc<Self>) {
        let w = std::rc::Rc::downgrade(self);
        self.callouts.list.connect_row_activated(move |_, row| {
            if let Some(i) = w.upgrade() {
                let at = (row.index().max(0) as usize).min(KINDS.len() - 1);
                i.choose_callout(KINDS[at]);
            }
        });
        // The focus stays in the editor, so the selection is announced.
        let w = self.callouts.picker.downgrade();
        self.callouts.list.connect_row_selected(move |_, row| {
            if let (Some(p), Some(row)) = (w.upgrade(), row) {
                let at = (row.index().max(0) as usize).min(KINDS.len() - 1);
                p.announce(
                    &spoken(KINDS[at]),
                    gtk::AccessibleAnnouncementPriority::Medium,
                );
            }
        });
        // Accessibility (ED-23), as the link popup does: the view says
        // which lists it controls (the link popup's set this first, so
        // both are named here), and that one is open while the picker
        // shows.
        self.view
            .update_relation(&[gtk::accessible::Relation::Controls(&[
                self.complete_list().upcast_ref(),
                self.callouts.list.upcast_ref(),
            ])]);
        let w = self.view.downgrade();
        self.callouts.picker.connect_map(move |_| {
            if let Some(v) = w.upgrade() {
                v.update_state(&[gtk::accessible::State::Expanded(Some(true))]);
            }
        });
        let w = self.view.downgrade();
        self.callouts.picker.connect_unmap(move |_| {
            if let Some(v) = w.upgrade() {
                v.update_state(&[gtk::accessible::State::Expanded(Some(false))]);
            }
        });
        // An edit or a cursor move that isn't Burrow's own closes the
        // picker, changing nothing (FILE-03).
        let w = std::rc::Rc::downgrade(self);
        self.buffer.connect_changed(move |_| {
            if let Some(i) = w.upgrade() {
                i.callout_moved_on();
            }
        });
        let w = std::rc::Rc::downgrade(self);
        self.buffer
            .connect_notify_local(Some("cursor-position"), move |_, _| {
                if let Some(i) = w.upgrade() {
                    i.callout_moved_on();
                }
            });
        let w = std::rc::Rc::downgrade(self);
        self.buffer.connect_mark_set(move |b, _, mark| {
            if mark == &b.selection_bound()
                && let Some(i) = w.upgrade()
            {
                i.callout_moved_on();
            }
        });
    }

    fn callout_moved_on(&self) {
        let c = &self.callouts;
        if !c.busy.get() && c.is_open() {
            c.close();
        }
    }

    /// Focus left the view, or the note is going: the picker closes,
    /// changing nothing.
    pub(super) fn close_callout_picker(&self) {
        self.callouts.close();
    }

    /// The callout whose first line is `line`: the column of its `>`.
    fn callout_on(&self, line: i32) -> Option<usize> {
        let st = self.state.borrow();
        let m = &st.model;
        st.index.elements(m, line, line).find_map(|ei| {
            let e = &m.elements[ei];
            (e.kind == ElementKind::Callout && e.range.start.line == line)
                .then(|| e.markers.first().map(|r| r.start.col as usize))
                .flatten()
        })
    }

    /// Open the picker for the callout on `line`, its type selected.
    fn open_callout_picker(&self, line: i32, anchor: Anchor, inserted: bool) -> bool {
        self.reparse_if_stale();
        let Some(col) = self.callout_on(line) else {
            return false;
        };
        let text = self.line_text(line);
        let Some(h) = callout::header(&text, col) else {
            return false;
        };
        let current = CalloutKind::known(&text[h.ty]);
        let c = &self.callouts;
        c.close();
        // One popover at a time: an icon click doesn't move the cursor, so
        // the link popup (ED-16) and the table hint bar (ED-14) would stay.
        self.complete.close();
        self.end_table_hint();
        let b = &self.buffer;
        let mark = b.create_mark(None, &self.iter(Pos::new(line, 0)), true);
        *c.target.borrow_mut() = Some(Target {
            mark,
            col,
            current,
            inserted,
            anchor,
        });
        c.esc_hint.set_label(&match current {
            // Translators: the Esc key's hint in the Callout Type picker:
            // it keeps the callout's type ("Keep Note").
            Some(k) => gettext_f("Keep {type}", &[("type", &kind_label(k))]),
            // A type that isn't one of the four: Esc leaves it as written.
            None => gettext("Close"),
        });
        c.select(current.unwrap_or(CalloutKind::Note));
        // Shown by the position pass, once the line is laid out.
        self.schedule_position();
        true
    }

    /// Point the picker at its callout (§6.1 G1: the cursor's own
    /// locations), and show it. It hides while its line is out of view and
    /// shows again when the line comes back (a scroll brings the next
    /// pass); keys meanwhile close it (`callout_key`).
    pub(super) fn place_callout_picker(&self) {
        let b = &self.buffer;
        let (line, col, anchor) = match self.callouts.target.borrow().as_ref() {
            Some(t) => (b.iter_at_mark(&t.mark).line(), t.col, t.anchor),
            None => return,
        };
        let p = &self.callouts.picker;
        // §6.1 G9: until GTK has measured the line it counts 0 px; the
        // adjustment's `changed` signal brings the next pass.
        if self
            .view
            .line_yrange(&self.view.iter_at(Pos::new(line, 0)))
            .1
            <= 0
        {
            return;
        }
        let text = self.line_text(line);
        let Some(h) = callout::header(&text, col) else {
            self.callouts.close();
            return;
        };
        let span = |a: usize, z: usize| {
            let s = self.view.pos_rect(&self.iter(Pos::new(line, a as i32)));
            let e = self.view.pos_rect(&self.iter(Pos::new(line, z as i32)));
            let w = if e.y() == s.y() { e.x() - s.x() } else { 1 };
            gdk::Rectangle::new(s.x(), s.y(), w.max(1), s.height())
        };
        let r = match anchor {
            Anchor::Title => span(h.title.start, h.title.end),
            Anchor::Type => span(h.ty.start, h.ty.end),
            Anchor::Icon => self
                .view
                .callout_icon_rect(Pos::new(line, h.title.start as i32)),
        };
        let (x, y) = self
            .view
            .buffer_to_window_coords(gtk::TextWindowType::Widget, r.x(), r.y());
        if y + r.height() < 0 || y > self.view.height() {
            // Not closed: right after an insert at the bottom of the view,
            // this pass can run before GTK applies the scroll to the new
            // lines, and the next one shows it.
            p.popdown();
            return;
        }
        p.set_pointing_to(Some(&gdk::Rectangle::new(x, y, r.width(), r.height())));
        if p.is_visible() {
            p.present();
        } else {
            p.popup();
        }
    }

    /// A key while the picker is open, from the editor's key controller.
    /// True: taken. Up and Down choose, Enter applies, Esc closes; any
    /// other key closes it and goes on.
    pub(super) fn callout_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        let c = &self.callouts;
        if !c.is_open() || self.complete.composing() {
            return false;
        }
        // Open but not on screen (its line is out of view, or it isn't
        // placed yet): no key goes to a picker that can't be seen.
        if !c.picker.is_visible() {
            if !is_modifier(key) {
                c.close();
            }
            return false;
        }
        use gdk::Key as K;
        if mods.is_empty() {
            let at = KINDS.iter().position(|k| *k == c.selected()).unwrap_or(0) as i32;
            let n = KINDS.len() as i32;
            match key {
                K::Up | K::KP_Up => c.select(KINDS[((at + n - 1) % n) as usize]),
                K::Down | K::KP_Down => c.select(KINDS[((at + 1) % n) as usize]),
                K::Return | K::KP_Enter | K::ISO_Enter => self.choose_callout(c.selected()),
                K::Escape => c.close(),
                _ if is_modifier(key) => return false,
                _ => {
                    c.close();
                    return false;
                }
            }
            return true;
        }
        if !is_modifier(key) {
            c.close();
        }
        false
    }

    /// Make the picker's callout a `kind` one (ED-15), as one undo step;
    /// its own type changes nothing (FILE-03). A callout just inserted
    /// keeps its title selected, so typing replaces it.
    fn choose_callout(&self, kind: CalloutKind) {
        let c = &self.callouts;
        let Some(t) = c.target.borrow_mut().take() else {
            return;
        };
        c.picker.popdown();
        let b = &self.buffer;
        let line = b.iter_at_mark(&t.mark).line();
        b.delete_mark(&t.mark);
        if t.current == Some(kind) || !self.view.is_editable() {
            return;
        }
        self.reparse_if_stale();
        let text = self.line_text(line);
        let Some(r) = callout::retype(&text, t.col, kind, kind_label) else {
            return;
        };
        c.busy.set(true);
        b.begin_user_action();
        // Back to front, so earlier columns stay valid. Each splice puts
        // its text in after the old text and then deletes the old text, so
        // a selection over the old title is never empty on the way.
        // Measured under Xvfb: deleting the selected title and then
        // selecting the new one left the selection empty a moment later
        // (GTK gives up the PRIMARY selection when it empties and claims it
        // again, the likely cause).
        for (k, sp) in r.splices.iter().enumerate().rev() {
            let (s, e) = (sp.range.start as i32, sp.range.end as i32);
            let mut at = self.iter(Pos::new(line, e));
            b.insert(&mut at, &sp.text);
            // `retype`'s second splice is the title's: a callout just
            // inserted selects the new title before the old one goes.
            if t.inserted && k == 1 {
                let n = sp.text.len() as i32;
                b.select_range(
                    &self.iter(Pos::new(line, e + n)),
                    &self.iter(Pos::new(line, e)),
                );
            }
            let mut from = self.iter(Pos::new(line, s));
            let mut to = self.iter(Pos::new(line, e));
            b.delete(&mut from, &mut to);
        }
        b.end_user_action();
        c.busy.set(false);
        self.reparse_if_stale();
    }

    /// Put a new `kind` callout at the cursor's line, its title selected,
    /// as one undo step (ED-15, placed as ED-13 places blocks). Returns its
    /// first line.
    fn place_callout(&self, kind: CalloutKind) -> i32 {
        let (text, title) = callout::new_callout(kind, &kind_label(kind));
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        let prev = (line > 0).then(|| self.line_text(line - 1));
        let next = (line + 1 < b.line_count()).then(|| self.line_text(line + 1));
        let placed = edit::place_block(
            prev.as_deref(),
            &self.line_text(line),
            next.as_deref(),
            &text,
        );
        let first = line + placed.splice.text[..placed.block_at].matches('\n').count() as i32;
        b.begin_user_action();
        let mut s = self.iter(Pos::new(line, placed.splice.range.start as i32));
        let mut e = self.iter(Pos::new(line, placed.splice.range.end as i32));
        if s != e {
            b.delete(&mut s, &mut e);
        }
        // Its line breaks become the note's as it goes in (FILE-01).
        b.insert(&mut s, &placed.splice.text);
        b.select_range(
            &self.iter(Pos::new(first, title.end as i32)),
            &self.iter(Pos::new(first, title.start as i32)),
        );
        b.end_user_action();
        self.reparse_if_stale();
        self.view.scroll_mark_onscreen(&b.get_insert());
        first
    }

    /// ED-23: Ctrl+Enter on a callout's first line opens the picker. False
    /// anywhere else, so the key goes on.
    pub(super) fn callout_picker_at_cursor(&self) -> bool {
        if !self.view.is_editable() {
            return false;
        }
        self.reparse_if_stale();
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        self.open_callout_picker(line, Anchor::Type, false)
    }

    /// A press at (x, y), in the view's widget coordinates, on a callout's
    /// icon (ED-15). True: it is the icon's, and the text view mustn't see
    /// it. The picker opens on the first press only.
    pub(super) fn click_callout_icon(&self, x: f64, y: f64, n_press: i32) -> bool {
        if !self.view.is_editable() {
            return false;
        }
        self.reparse_if_stale();
        let Some(at) = self.view.callout_icon_at(x, y) else {
            return false;
        };
        if n_press == 1 {
            self.view.grab_focus();
            self.open_callout_picker(at.line, Anchor::Icon, false);
        }
        true
    }
}

impl LiveEditor {
    /// ED-15, board B7: insert a callout at the cursor's line, in place of
    /// a blank line or on a new line after a line with text, with a blank
    /// line around it where needed (ED-13), its title selected. `None`: a
    /// Note, with the Callout Type picker open; `Some`: that type, the
    /// picker not opened (the insert menu's `/warn`). One undo step (a
    /// choice in the picker is another). The insert menu calls this.
    pub fn insert_callout(&self, kind: Option<CalloutKind>) {
        let i = &self.inner;
        if !i.view.is_editable() {
            return;
        }
        i.callouts.close();
        let first = i.place_callout(kind.unwrap_or(CalloutKind::Note));
        if kind.is_none() {
            i.open_callout_picker(first, Anchor::Title, true);
        }
    }

    /// For tests: the picker is open (it takes keys once it shows), and
    /// its selected type.
    pub fn callout_picker(&self) -> Option<CalloutKind> {
        let c = &self.inner.callouts;
        c.is_open().then(|| c.selected())
    }

    /// For tests: the picker is on screen.
    pub fn callout_picker_shown(&self) -> bool {
        self.inner.callouts.picker.is_visible()
    }

    /// For tests: the picker's Esc hint.
    pub fn callout_picker_esc_hint(&self) -> String {
        self.inner.callouts.esc_hint.label().to_string()
    }

    /// For tests: click the picker's row for `kind`.
    pub fn click_callout_row(&self, kind: CalloutKind) {
        let at = KINDS.iter().position(|k| *k == kind).unwrap_or(0);
        if let Some(r) = self.inner.callouts.list.row_at_index(at as i32) {
            r.emit_activate();
        }
    }

    /// For tests: the centre of the icon of the callout whose first line is
    /// `line`, in the view's widget coordinates, if it is drawn.
    pub fn callout_icon_centre(&self, line: i32) -> Option<(f64, f64)> {
        let i = &self.inner;
        let col = i.callout_on(line)?;
        let h = callout::header(&i.line_text(line), col)?;
        let at = Pos::new(line, h.title.start as i32);
        if !i.view.callout_icon_drawn(at) {
            return None;
        }
        let r = i.view.callout_icon_rect(at);
        let (x, y) = i.view.buffer_to_window_coords(
            gtk::TextWindowType::Widget,
            r.x() + r.width() / 2,
            r.y() + r.height() / 2,
        );
        Some((x as f64, y as f64))
    }
}
```

Modify `crates/burrow/src/editor/mod.rs` (the field, install, dispose, keys, click, focus, position idle, test hooks), as this diff against `27996bf`:

```diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index 8d83669..fc03b37 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -3,8 +3,9 @@
 //! The buffer always holds exactly the file's text (ED-01). Styling is tags;
 //! syntax hides with an invisible tag unless its element is active (ED-03).
 
 pub mod attach;
+mod callout;
 pub mod complete;
 pub mod find;
 pub mod highlight;
 pub mod images;
@@ -193,11 +194,43 @@ struct Inner {
     /// ED-22: spell check, once the app turns it on for this editor.
     spell: RefCell<Option<spell::Spell>>,
     /// ED-14: the table visit and the hint bar.
     tables: tables::Tables,
+    /// ED-15: the Callout Type picker.
+    callouts: callout::Callouts,
 }
 
 impl Inner {
+    /// The editor's capture-phase keys, after the link popup's (ED-16):
+    /// the Callout Type picker while it is open (ED-15), Ctrl+Enter (a task,
+    /// or a callout's picker, ED-23), Alt+Enter (ED-10), then the writing
+    /// helpers (ED-17). `code` is the hardware keycode, 0 if unknown. True:
+    /// the key was taken.
+    fn editor_key(&self, key: gtk::gdk::Key, code: u32, mods: gtk::gdk::ModifierType) -> bool {
+        use gtk::gdk::ModifierType as M;
+        let mods = mods & gtk::accelerator_get_default_mod_mask();
+        if self.callout_key(key, mods) {
+            return true;
+        }
+        let enter = matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter);
+        if enter
+            && mods == M::CONTROL_MASK
+            && (self.toggle_task_at_cursor() || self.callout_picker_at_cursor())
+        {
+            return true;
+        }
+        // ED-10: Alt+Enter follows the link under the cursor, and
+        // Ctrl+Alt+Enter opens it in a new window.
+        if enter
+            && (mods == M::ALT_MASK || mods == M::ALT_MASK | M::CONTROL_MASK)
+            && self.follow_at_cursor(mods.contains(M::CONTROL_MASK))
+        {
+            return true;
+        }
+        // ED-17: lists, quotes and the formatting keys.
+        self.writing_key(key, code, mods)
+    }
+
     fn disconnect_adjustment(&self) {
         for (adj, id) in self.adj_handlers.take() {
             if let Some(adj) = adj.upgrade() {
                 adj.disconnect(id);
@@ -209,8 +242,9 @@ impl Inner {
 impl Drop for Inner {
     fn drop(&mut self) {
         self.complete.dispose();
         self.tables.dispose();
+        self.callouts.dispose();
         let sm = adw::StyleManager::default();
         for h in self.style_handlers.take() {
             sm.disconnect(h);
         }
@@ -252,8 +286,9 @@ impl LiveEditor {
         tags.set_monospace(&tags::monospace_family());
         let view = LiveView::new(&buffer);
         let complete = complete::Completion::new(view.upcast_ref());
         let tables = tables::Tables::new(view.upcast_ref());
+        let callouts = callout::Callouts::new(view.upcast_ref());
         let front_warning = overlays::front_matter_warning();
         view.add_overlay(&front_warning, 0, 0);
         let inner = Rc::new(Inner {
             view,
@@ -291,12 +326,14 @@ impl LiveEditor {
             find_active: Cell::new(false),
             attach: attach::Attach::default(),
             spell: RefCell::default(),
             tables,
+            callouts,
         });
         *inner.me.borrow_mut() = Rc::downgrade(&inner);
         inner.install_completion();
         inner.install_attach();
+        inner.install_callouts();
         inner.apply_palette();
 
         // §6.1 G5: overlays never get clicks, so hit-test them here, before
         // the text view sees the press.
@@ -313,10 +350,12 @@ impl LiveEditor {
             if button == gtk::gdk::BUTTON_SECONDARY && n_press == 1 {
                 i.spell_at_point(x, y);
             }
             // A second click of a double click selects a word, as before.
+            // ED-15: a callout's icon opens the Callout Type picker.
             let claimed = if button == 1 {
                 i.click_overlay(x, y)
+                    || i.click_callout_icon(x, y, n_press)
                     || (n_press == 1 && i.link_pressed(button, g.current_event_state(), x, y))
             } else {
                 n_press == 1 && i.link_pressed(button, g.current_event_state(), x, y)
             };
@@ -330,35 +369,11 @@ impl LiveEditor {
         // sees keys before this one.
         let keys = gtk::EventControllerKey::new();
         keys.set_propagation_phase(gtk::PropagationPhase::Capture);
         let w = Rc::downgrade(&inner);
-        keys.connect_key_pressed(move |_, key, code, mods| {
-            let enter = matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter);
-            let mods = mods & gtk::accelerator_get_default_mod_mask();
-            let ctrl_enter = enter && mods == gtk::gdk::ModifierType::CONTROL_MASK;
-            // ED-10: Alt+Enter follows the link under the cursor, and
-            // Ctrl+Alt+Enter opens it in a new window.
-            let follow = enter
-                .then(|| match mods {
-                    m if m == gtk::gdk::ModifierType::ALT_MASK => Some(false),
-                    m if m
-                        == gtk::gdk::ModifierType::ALT_MASK
-                            | gtk::gdk::ModifierType::CONTROL_MASK =>
-                    {
-                        Some(true)
-                    }
-                    _ => None,
-                })
-                .flatten();
-            match w.upgrade() {
-                Some(i) if ctrl_enter && i.toggle_task_at_cursor() => glib::Propagation::Stop,
-                Some(i) if follow.is_some_and(|nw| i.follow_at_cursor(nw)) => {
-                    glib::Propagation::Stop
-                }
-                // ED-17: lists, quotes and the formatting keys.
-                Some(i) if i.writing_key(key, code, mods) => glib::Propagation::Stop,
-                _ => glib::Propagation::Proceed,
-            }
+        keys.connect_key_pressed(move |_, key, code, mods| match w.upgrade() {
+            Some(i) if i.editor_key(key, code, mods) => glib::Propagation::Stop,
+            _ => glib::Propagation::Proceed,
         });
         inner.view.add_controller(keys);
         // Ruling 17: copy and cut take the raw Markdown. GTK's own handlers
         // (which run last) copy only the visible text, which would drop
@@ -537,8 +552,10 @@ impl LiveEditor {
             if let Some(i) = w.upgrade() {
                 i.set_pointer_down(false);
                 // ED-14: the hint bar is for a table being edited.
                 i.end_table_hint();
+                // ED-15: the picker closes, changing nothing.
+                i.close_callout_picker();
             }
         });
         inner.view.add_controller(focus);
         // ED-05: refuse deletions that cross into hidden front matter. The
@@ -1205,11 +1222,17 @@ impl LiveEditor {
     }
 
     /// For tests: a pointer press at (x, y) in the view's widget
     /// coordinates, as the editor's click handler sees it (§6.1 G5).
-    /// Returns true if it hit an overlay.
+    /// Returns true if it hit an overlay or a callout's icon (ED-15).
     pub fn click_at(&self, x: f64, y: f64) -> bool {
-        self.inner.click_overlay(x, y)
+        self.inner.click_overlay(x, y) || self.inner.click_callout_icon(x, y, 1)
+    }
+
+    /// For tests: what the editor's capture-phase key controller does with
+    /// a key (after the link popup's). True: the key was taken.
+    pub fn key_press(&self, key: gtk::gdk::Key, mods: gtk::gdk::ModifierType) -> bool {
+        self.inner.editor_key(key, 0, mods)
     }
 
     /// For tests: the centre of the `n`th task's checkbox, if it's showing.
     pub fn task_centre(&self, n: usize) -> Option<(f64, f64)> {
@@ -1420,8 +1443,9 @@ impl Inner {
             if let Some(i) = w.upgrade() {
                 i.position_pending.set(false);
                 i.position_overlays();
                 i.place_table_hint();
+                i.place_callout_picker();
             }
         });
     }
 
```

Modify `crates/burrow/src/editor/complete.rs` (the picker closes the link popup and names its list), as this diff against `27996bf`:

```diff
diff --git a/crates/burrow/src/editor/complete.rs b/crates/burrow/src/editor/complete.rs
index ada8dad..616cc2f 100644
--- a/crates/burrow/src/editor/complete.rs
+++ b/crates/burrow/src/editor/complete.rs
@@ -605,9 +605,9 @@ impl Completion {
         self.popover.popdown();
         self.popover.unparent();
     }
 
-    fn close(&self) {
+    pub(super) fn close(&self) {
         self.stop();
         drop_mark(&self.closer);
     }
 
@@ -1182,8 +1182,14 @@ impl Inner {
         let b = &self.buffer;
         b.iter_at_mark(&b.get_insert()) == b.iter_at_mark(&b.selection_bound())
     }
 
+    /// The link popup's result list (the view's `Controls` relation names
+    /// it with the callout picker's, ED-23).
+    pub(super) fn complete_list(&self) -> &gtk::ListBox {
+        &self.complete.list
+    }
+
     /// A key on the view. True if the popover or a bracket rule took it.
     pub(super) fn complete_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
         let mods = mods & gtk::accelerator_get_default_mod_mask();
         // An input method is composing: its keys are its own.
```

Modify `crates/burrow/src/style.css` (B7's picker), as this diff against `27996bf`:

```diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index c06d1df..a4b253e 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -357,15 +357,46 @@ popover.table-hints > contents {
 }
 popover.table-hints label:not(.keycap) {
   font-size: 13px;
 }
-popover.wikilink-complete box.complete-hints {
+popover.wikilink-complete box.complete-hints,
+popover.callout-picker box.complete-hints {
   margin: 8px 10px 2px 10px;
 }
 /* B3's hints are a size down from the rows. */
-popover.wikilink-complete box.complete-hints label.dim-label {
+popover.wikilink-complete box.complete-hints label.dim-label,
+popover.callout-picker box.complete-hints label.dim-label {
   font-size: 13px;
 }
+/* B7's Callout Type picker (ED-15): a small bold title, rows as the link
+   popup's but taller (44 px), each type's icon in its callout colour from
+   libadwaita's named colours (THEME-01), the alias a size down. */
+popover.callout-picker > contents {
+  padding: 6px;
+}
+popover.callout-picker label.picker-title {
+  font-size: 13px;
+  font-weight: 700;
+  margin: 6px 10px 4px 10px;
+}
+popover.callout-picker list.navigation-sidebar {
+  padding: 0;
+}
+popover.callout-picker list.navigation-sidebar > row {
+  margin: 0;
+  min-height: 0;
+  padding: 13px 10px;
+  border-radius: 8px;
+}
+popover.callout-picker label.alias {
+  font-size: 13px;
+}
+popover.callout-picker image.callout-note {
+  color: oklab(from var(--accent-blue) var(--standalone-color-oklab));
+}
+popover.callout-picker image.callout-tip { color: var(--success-color); }
+popover.callout-picker image.callout-warning { color: var(--warning-color); }
+popover.callout-picker image.callout-danger { color: var(--error-color); }
 /* B4's header (`.ph`) shares the rows' left edge. */
 popover.backlinks > contents > box > label {
   padding: 6px 10px 4px 10px;
 }
```

Run:
```sh
cargo build -q -p burrow
```
Expected: no warnings once Step 4 uses the test hooks.

- [ ] **Step 4: Fidelity checks and the developer flag**

Create `crates/burrow/src/dev/callout.rs`, whole:

```rust
//! Callout insertion and the Callout Type picker's fidelity checks (spec
//! ED-15, board B7, FILE-03), run by `--fidelity` after the table checks.
//! Keys go through `LiveEditor::key_press`, what the editor's capture-phase
//! key controller does; clicks through `LiveEditor::click_at`, what its
//! click gesture does. The insert menu's entry is
//! `LiveEditor::insert_callout`.
//!
//! - Inserting puts `> [!note] Note` and `> ` on a blank line, or after a
//!   line with text, with blank lines around it, "Note" selected and the
//!   picker open with Note; in the note's line ending. Up and Down choose
//!   (wrapping), Enter applies (the default title follows the type and
//!   stays selected; the choice is an undo step of its own), a click on a
//!   row applies,
//!   Esc keeps Note, and any other key closes the picker and goes on.
//!   `insert_callout(Some(kind))` inserts that type with no picker.
//! - A click on a callout's icon (and Ctrl+Enter on its first line, ED-23)
//!   reopens the picker with the callout's type selected. Choosing another
//!   rewrites only the `[!type]` text (and a default title), as one undo
//!   step; choosing the same type, Esc, a cursor move or a load changes
//!   nothing (FILE-03). A type that isn't one of the four selects Note and
//!   is rewritten only when a type is chosen. A press beside the icon is
//!   the text's.
//! - A read-only view inserts nothing and opens no picker.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use burrow_core::markdown::{CalloutKind, Pos};
use relm4::gtk::gdk::{Key, ModifierType as Mods};
use relm4::gtk::{self, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

/// The callout B7 inserts.
const NEW: &str = "> [!note] Note\n> ";

/// Load `note` with the cursor at `at`, laid out.
fn fresh(ed: &LiveEditor, note: &str, at: Pos) {
    ed.load(note);
    ed.place_cursor(at);
    ed.reparse_now();
    pump(60);
}

/// The selection as (line, start column, end column), or the cursor's.
fn selection(ed: &LiveEditor) -> (i32, i32, i32) {
    let b = ed.buffer();
    let (s, e) = b.selection_bounds().unwrap_or_else(|| {
        (
            b.iter_at_mark(&b.get_insert()),
            b.iter_at_mark(&b.get_insert()),
        )
    });
    (s.line(), s.line_index(), e.line_index())
}

/// A key with no modifiers, as the key controller gets it.
fn key(ed: &LiveEditor, k: Key) -> bool {
    let taken = ed.key_press(k, Mods::empty());
    ed.reparse_now();
    taken
}

/// Count the buffer's `changed` signals until the returned guard goes.
struct Changes {
    n: Rc<Cell<u32>>,
    buffer: sourceview5::Buffer,
    id: Option<gtk::glib::SignalHandlerId>,
}

impl Changes {
    fn watch(ed: &LiveEditor) -> Self {
        let n = Rc::new(Cell::new(0));
        let c = n.clone();
        let id = ed.buffer().connect_changed(move |_| c.set(c.get() + 1));
        Self {
            n,
            buffer: ed.buffer().clone(),
            id: Some(id),
        }
    }

    fn count(&self) -> u32 {
        self.n.get()
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.buffer.disconnect(id);
        }
    }
}

/// One undo, then the text.
fn undo(ed: &LiveEditor) -> String {
    ed.buffer().undo();
    ed.reparse_now();
    pump(30);
    ed.text()
}

/// Click the icon of the callout starting on `line`. False if it isn't
/// drawn or the click missed it.
fn click_icon(ed: &LiveEditor, line: i32) -> bool {
    let hit = ed
        .callout_icon_centre(line)
        .is_some_and(|(x, y)| ed.click_at(x, y));
    pump(60);
    hit
}

pub fn run(ed: &LiveEditor, r: &mut Report) {
    insert(ed, r);
    at_the_bottom(ed, r);
    picker_keys(ed, r);
    reopen(ed, r);
    keyboard_and_limits(ed, r);
}

fn insert(ed: &LiveEditor, r: &mut Report) {
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_callout(None);
    pump(150);
    let text = ed.text();
    let sel = selection(ed);
    let open = ed.callout_picker();
    let shown = ed.callout_picker_shown();
    let hint = ed.callout_picker_esc_hint();
    let undone = undo(ed) == "a\n\nb\n";
    r.check(
        "insert_callout puts B7's callout on a blank line, blank lines around it, \"Note\" selected, the picker open on Note with \"Keep Note\", one undo (ED-15, ED-13)",
        text == format!("a\n\n{NEW}\n\nb\n")
            && sel == (2, 10, 14)
            && open == Some(CalloutKind::Note)
            && shown
            && hint == "Keep Note"
            && undone,
        || format!("{text:?}, selection {sel:?}, picker {open:?} shown {shown} {hint:?}, undone {undone}"),
    );

    // After a line with text, in a CRLF note; and a given type, no picker.
    fresh(ed, "a\r\nb\r\n", Pos::new(0, 1));
    ed.set_newline("\r\n");
    ed.insert_callout(None);
    let crlf = ed.text();
    fresh(ed, "a\n", Pos::new(1, 0));
    ed.insert_callout(Some(CalloutKind::Warning));
    pump(60);
    let warn = ed.text();
    let warn_sel = selection(ed);
    let warn_picker = ed.callout_picker();
    let warn_undone = undo(ed) == "a\n";
    r.check(
        "insert_callout after a line with text goes on a new line after it in the note's line ending; Some(Warning) inserts a Warning callout, title selected, no picker (ED-15, ED-13, FILE-01)",
        crlf == "a\r\n\r\n> [!note] Note\r\n> \r\n\r\nb\r\n"
            && warn == "a\n\n> [!warning] Warning\n> "
            && warn_sel == (2, 13, 20)
            && warn_picker.is_none()
            && warn_undone,
        || format!("{crlf:?}; {warn:?} {warn_sel:?} {warn_picker:?} undone {warn_undone}"),
    );
}

/// Inserted on the last line in view of a scrolled note, the picker still
/// shows: the position pass may run before GTK applies the scroll to the
/// new lines, and it hides the picker then rather than closing it. Scrolled
/// out of view it hides, and a key then closes it and goes on.
fn at_the_bottom(ed: &LiveEditor, r: &mut Report) {
    let note: String = (0..300).map(|n| format!("Paragraph {n}.\n\n")).collect();
    ed.load(&note);
    ed.reparse_now();
    ed.view().scroll_to_pos(Pos::new(200, 0), 0.0);
    pump(300);
    let last = ed.view().visible_lines().1;
    ed.place_cursor(Pos::new(last, 0));
    pump(60);
    ed.insert_callout(None);
    pump(400);
    let open = ed.callout_picker();
    let shown = ed.callout_picker_shown();
    ed.view().scroll_to_pos(Pos::new(0, 0), 0.0);
    pump(300);
    let hidden = !ed.callout_picker_shown() && ed.callout_picker().is_some();
    let taken = ed.key_press(Key::Down, Mods::empty());
    let closed = ed.callout_picker().is_none();
    r.check(
        "inserted on the last line in view of a scrolled note, the picker shows; scrolled away it hides, and a key then closes it and goes on (ED-15)",
        open == Some(CalloutKind::Note) && shown && hidden && !taken && closed,
        || format!("line {last}: {open:?} shown {shown}; hidden {hidden}, key taken {taken}, closed {closed}"),
    );
}

fn picker_keys(ed: &LiveEditor, r: &mut Report) {
    // Down, Down, Enter: a Warning callout, one undo step with the insert.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_callout(None);
    pump(60);
    let taken = key(ed, Key::Down) && key(ed, Key::Down);
    let chosen = ed.callout_picker();
    let applied = key(ed, Key::Return);
    pump(30);
    let text = ed.text();
    let sel = selection(ed);
    let closed = ed.callout_picker().is_none() && !ed.callout_picker_shown();
    let undone = undo(ed);
    let twice = undo(ed);
    r.check(
        "the picker's Down, Down, Enter make the new callout a Warning titled \"Warning\" (selected); one undo takes the choice back, another the insertion (ED-15)",
        taken
            && chosen == Some(CalloutKind::Warning)
            && applied
            && text == "a\n\n> [!warning] Warning\n> \n\nb\n"
            && sel == (2, 13, 20)
            && closed
            && undone == format!("a\n\n{NEW}\n\nb\n")
            && twice == "a\n\nb\n",
        || format!("taken {taken} {chosen:?} {applied}: {text:?} {sel:?} closed {closed}; undone {undone:?} {twice:?}"),
    );

    // Up wraps from Note to Danger; a click on a row applies it.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_callout(None);
    pump(60);
    key(ed, Key::Up);
    let wrapped = ed.callout_picker();
    ed.click_callout_row(CalloutKind::Tip);
    ed.reparse_now();
    let clicked = ed.text();
    r.check(
        "Up wraps from Note to Danger, and a click on a row applies it (ED-15)",
        wrapped == Some(CalloutKind::Danger)
            && clicked == "a\n\n> [!tip] Tip\n> \n\nb\n"
            && ed.callout_picker().is_none(),
        || format!("{wrapped:?}; {clicked:?}"),
    );

    // Esc keeps Note and changes nothing.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_callout(None);
    pump(60);
    let before = ed.text();
    let changes = Changes::watch(ed);
    key(ed, Key::Down);
    let esc = key(ed, Key::Escape);
    pump(30);
    let n = changes.count();
    drop(changes);
    let sel = selection(ed);
    r.check(
        "Esc keeps Note: the text and the selected title stay, no change at all (ED-15, FILE-03)",
        esc && n == 0
            && ed.text() == before
            && sel == (2, 10, 14)
            && ed.callout_picker().is_none()
            && !ed.callout_picker_shown(),
        || format!("taken {esc}, {n} changes, selection {sel:?}"),
    );

    // Any other key closes the picker and goes on to the text.
    fresh(ed, "a\n\nb\n", Pos::new(1, 0));
    ed.insert_callout(None);
    pump(60);
    let shift = ed.key_press(Key::Shift_L, Mods::empty());
    let still = ed.callout_picker();
    let letter = ed.key_press(Key::x, Mods::empty());
    let closed = ed.callout_picker().is_none();
    r.check(
        "a modifier leaves the picker open; any other key closes it and goes on to the text (ED-15)",
        !shift && still == Some(CalloutKind::Note) && !letter && closed,
        || format!("shift taken {shift}, {still:?}; letter taken {letter}, closed {closed}"),
    );
}

fn reopen(ed: &LiveEditor, r: &mut Report) {
    const NOTE: &str = "> [!tip] Remember\n> body\n\nafter\n";
    // A click on the icon: Tip selected; Down, Enter makes it a Warning,
    // keeping the title; the cursor stays where it was; one undo.
    fresh(ed, NOTE, Pos::new(3, 2));
    let hit = click_icon(ed, 0);
    let open = ed.callout_picker();
    let shown = ed.callout_picker_shown();
    let hint = ed.callout_picker_esc_hint();
    key(ed, Key::Down);
    key(ed, Key::Return);
    let text = ed.text();
    let cursor = ed.cursor_pos();
    let undone = undo(ed);
    r.check(
        "a click on a callout's icon reopens the picker on its type; Warning rewrites only [!tip], keeping the title and the cursor, one undo (ED-15)",
        hit && open == Some(CalloutKind::Tip)
            && shown
            && hint == "Keep Tip"
            && text == "> [!warning] Remember\n> body\n\nafter\n"
            && cursor == Pos::new(3, 2)
            && undone == NOTE,
        || format!("hit {hit} {open:?} shown {shown} {hint:?}: {text:?} {cursor:?}; undone {undone:?}"),
    );

    // The same type, Esc, and a cursor move change nothing.
    fresh(ed, NOTE, Pos::new(3, 2));
    let changes = Changes::watch(ed);
    let a = click_icon(ed, 0) && key(ed, Key::Return);
    let b = click_icon(ed, 0);
    ed.click_callout_row(CalloutKind::Tip);
    let c = click_icon(ed, 0) && key(ed, Key::Escape);
    let d = click_icon(ed, 0);
    ed.place_cursor(Pos::new(3, 0));
    let moved_closed = ed.callout_picker().is_none();
    let n = changes.count();
    drop(changes);
    let e = click_icon(ed, 0);
    ed.load(NOTE);
    let load_closed = ed.callout_picker().is_none();
    r.check(
        "choosing the callout's own type (Enter or a click), Esc or a cursor move change nothing; a load closes the picker (ED-15, FILE-03)",
        a && b && c && d && e && moved_closed && load_closed && n == 0,
        || format!("{a} {b} {c} {d} {e}, closed {moved_closed} {load_closed}, {n} changes"),
    );

    // A default title follows the type; an alias written as the title too.
    fresh(ed, "> [!tip] Tip\n\n> [!info] Info\n\nx\n", Pos::new(4, 0));
    click_icon(ed, 0);
    key(ed, Key::Down);
    key(ed, Key::Down);
    key(ed, Key::Return);
    click_icon(ed, 2);
    key(ed, Key::Down);
    key(ed, Key::Return);
    let text = ed.text();
    r.check(
        "a callout's default title follows its new type ([!tip] Tip → [!danger] Danger; [!info] Info → [!tip] Tip) (ED-15)",
        text == "> [!danger] Danger\n\n> [!tip] Tip\n\nx\n",
        || format!("{text:?}"),
    );

    // A type that isn't one of the four: Note selected, kept unless chosen.
    fresh(ed, "> [!abstract] Sum\n\nx\n", Pos::new(2, 0));
    let changes = Changes::watch(ed);
    click_icon(ed, 0);
    let open = ed.callout_picker();
    let hint = ed.callout_picker_esc_hint();
    key(ed, Key::Escape);
    let kept = changes.count() == 0;
    drop(changes);
    click_icon(ed, 0);
    key(ed, Key::Return);
    let text = ed.text();
    r.check(
        "an unknown type's icon lists the four with Note selected and \"Close\"; Esc keeps it, choosing Note writes [!note] (ED-15, FILE-03)",
        open == Some(CalloutKind::Note) && hint == "Close" && kept && text == "> [!note] Sum\n\nx\n",
        || format!("{open:?} {hint:?} kept {kept}: {text:?}"),
    );

    // A press beside the icon, on the title, is the text's (§6.1 G1/G2: no
    // GTK position look-up, hidden markers on the line).
    fresh(ed, NOTE, Pos::new(3, 0));
    let beside = ed
        .callout_icon_centre(0)
        .map(|(x, y)| ed.click_at(x + 30.0, y));
    pump(30);
    r.check(
        "a press beside a callout's icon, on its title, isn't the icon's (ED-15, §6.1 G2)",
        beside == Some(false) && ed.callout_picker().is_none(),
        || format!("{beside:?}"),
    );
}

fn keyboard_and_limits(ed: &LiveEditor, r: &mut Report) {
    // ED-23: Ctrl+Enter on a callout's first line opens the picker; on its
    // body it does nothing; in a list item it rewrites the callout's own
    // type.
    fresh(ed, "> [!warning] W\n> body\n", Pos::new(0, 14));
    let first = ed.key_press(Key::Return, Mods::CONTROL_MASK);
    pump(60);
    let open = ed.callout_picker();
    key(ed, Key::Escape);
    ed.place_cursor(Pos::new(1, 3));
    let body = ed.key_press(Key::Return, Mods::CONTROL_MASK);
    let body_open = ed.callout_picker();
    fresh(ed, "- > [!note] x\n", Pos::new(0, 13));
    let nested = ed.key_press(Key::Return, Mods::CONTROL_MASK);
    pump(60);
    key(ed, Key::Down);
    key(ed, Key::Return);
    let text = ed.text();
    r.check(
        "Ctrl+Enter on a callout's first line opens the picker on its type, not on its body; a callout in a list item keeps its marker (ED-23, ED-15)",
        first
            && open == Some(CalloutKind::Warning)
            && !body
            && body_open.is_none()
            && nested
            && text == "- > [!tip] x\n",
        || format!("{first} {open:?}; body {body} {body_open:?}; nested {nested}: {text:?}"),
    );

    // Read-only: nothing is inserted, no picker opens.
    fresh(ed, "> [!tip] T\n\nx\n", Pos::new(2, 0));
    ed.view().set_editable(false);
    ed.insert_callout(None);
    let hit = click_icon(ed, 0);
    ed.place_cursor(Pos::new(0, 10));
    let ctrl = ed.key_press(Key::Return, Mods::CONTROL_MASK);
    let text = ed.text();
    let open = ed.callout_picker();
    ed.view().set_editable(true);
    r.check(
        "a read-only view inserts no callout and opens no picker (ED-15, FILE-03)",
        text == "> [!tip] T\n\nx\n" && !hit && !ctrl && open.is_none(),
        || format!("{text:?} hit {hit} ctrl {ctrl} {open:?}"),
    );
}
```

Modify `crates/burrow/src/dev/mod.rs` (the module), as this diff against `27996bf`:

```diff
diff --git a/crates/burrow/src/dev/mod.rs b/crates/burrow/src/dev/mod.rs
index a8cd99f..8960a2d 100644
--- a/crates/burrow/src/dev/mod.rs
+++ b/crates/burrow/src/dev/mod.rs
@@ -4,8 +4,9 @@
 pub mod args;
 pub mod attach;
 pub mod bench;
 pub mod bindings;
+pub mod callout;
 pub mod fidelity;
 pub mod nav;
 pub mod spell;
 pub mod tables;
```

Modify `crates/burrow/src/dev/fidelity.rs` (run after the table checks), as this diff against `27996bf`:

```diff
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index 8fb7d92..2fff02d 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -156,8 +156,10 @@ pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -
     super::writing::run(ed, &mut r);
     ed.load(original);
     super::tables::run(ed, &mut r);
     ed.load(original);
+    super::callout::run(ed, &mut r);
+    ed.load(original);
     r
 }
 
 /// §6.1 G2, ED-21: the audit of `GtkSourceSearchContext` on hidden text.
```

Modify `crates/burrow/src/dev/args.rs` (`--insert-callout`, with a test), as this diff against `27996bf`:

```diff
diff --git a/crates/burrow/src/dev/args.rs b/crates/burrow/src/dev/args.rs
index 4fc4780..c1d0ac5 100644
--- a/crates/burrow/src/dev/args.rs
+++ b/crates/burrow/src/dev/args.rs
@@ -38,13 +38,16 @@ pub struct DevArgs {
     pub probe: bool,
     /// Insert a table at the cursor once the window shows (ED-14), as the
     /// insert menu will.
     pub insert_table: bool,
+    /// Insert a callout at the cursor once the window shows, with the
+    /// Callout Type picker open (ED-15), as the insert menu will.
+    pub insert_callout: bool,
 }
 
 pub const USAGE: &str = "usage: burrow (--dev-open | --bench | --nav | --fidelity | --bindings) FILE \
 [--raw] [--cursor LINE:COL] [--scroll LINE] [--dark | --light] [--header-spike [--probe]] \
-[--insert-table]";
+[--insert-table] [--insert-callout]";
 
 pub fn parse(args: impl IntoIterator<Item = String>) -> Result<DevArgs, String> {
     let mut mode = None;
     let mut file = None;
@@ -57,8 +60,9 @@ pub fn parse(args: impl IntoIterator<Item = String>) -> Result<DevArgs, String>
         dark: None,
         header_spike: false,
         probe: false,
         insert_table: false,
+        insert_callout: false,
     };
     let mut it = args.into_iter();
     while let Some(a) = it.next() {
         let m = match a.as_str() {
@@ -82,8 +86,9 @@ pub fn parse(args: impl IntoIterator<Item = String>) -> Result<DevArgs, String>
             "--light" => out.dark = Some(false),
             "--header-spike" => out.header_spike = true,
             "--probe" => out.probe = true,
             "--insert-table" => out.insert_table = true,
+            "--insert-callout" => out.insert_callout = true,
             "--scroll" => {
                 let v = it.next().ok_or("--scroll needs LINE")?;
                 out.scroll = Some(v.parse().map_err(|_| format!("bad line {v:?}"))?);
             }
@@ -138,8 +143,18 @@ mod tests {
                 .insert_table
         );
     }
 
+    #[test]
+    fn insert_callout_is_a_flag() {
+        assert!(!p("--dev-open n.md").unwrap().insert_callout);
+        assert!(
+            p("--dev-open n.md --cursor 3:0 --insert-callout")
+                .unwrap()
+                .insert_callout
+        );
+    }
+
     #[test]
     fn each_mode_takes_a_file() {
         assert_eq!(p("--bench b.md").unwrap().mode, Mode::Bench);
         assert_eq!(p("--nav b.md").unwrap().mode, Mode::Nav);
```

Modify `crates/burrow/src/dev/window.rs` (`--insert-callout`), as this diff against `27996bf`:

```diff
diff --git a/crates/burrow/src/dev/window.rs b/crates/burrow/src/dev/window.rs
index 73f3340..4a698a6 100644
--- a/crates/burrow/src/dev/window.rs
+++ b/crates/burrow/src/dev/window.rs
@@ -83,8 +83,16 @@ impl SimpleComponent for DevWindow {
             gtk::glib::timeout_add_local_once(Duration::from_millis(2500), move || {
                 e.insert_table();
             });
         }
+        if args.insert_callout {
+            // ED-15: as `--insert-table`, once the window is laid out and
+            // sized, so the picker has a place to point at.
+            let e = editor.clone();
+            gtk::glib::timeout_add_local_once(Duration::from_millis(2500), move || {
+                e.insert_callout(None);
+            });
+        }
         if let Some(line) = args.scroll {
             let v = view.clone();
             gtk::glib::timeout_add_local_once(Duration::from_millis(300), move || {
                 v.scroll_to_pos(Pos::new(line, 0), 0.0);
```

Run:
```sh
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md > shots/t3-fid.log 2>&1
grep -c '^PASS' shots/t3-fid.log; grep '^FAIL' shots/t3-fid.log
```
Expected: 333 PASS, no FAIL. The 14 new lines:
- insert_callout puts B7's callout on a blank line, blank lines around it, "Note" selected, the picker open on Note with "Keep Note", one undo (ED-15, ED-13)
- inserted on the last line in view of a scrolled note, the picker shows; scrolled away it hides, and a key then closes it and goes on (ED-15)
- insert_callout after a line with text goes on a new line after it in the note's line ending; Some(Warning) inserts a Warning callout, title selected, no picker (ED-15, ED-13, FILE-01)
- the picker's Down, Down, Enter make the new callout a Warning titled "Warning" (selected); one undo takes the choice back, another the insertion (ED-15)
- Up wraps from Note to Danger, and a click on a row applies it (ED-15)
- Esc keeps Note: the text and the selected title stay, no change at all (ED-15, FILE-03)
- a modifier leaves the picker open; any other key closes it and goes on to the text (ED-15)
- a click on a callout's icon reopens the picker on its type; Warning rewrites only [!tip], keeping the title and the cursor, one undo (ED-15)
- choosing the callout's own type (Enter or a click), Esc or a cursor move change nothing; a load closes the picker (ED-15, FILE-03)
- a callout's default title follows its new type ([!tip] Tip → [!danger] Danger; [!info] Info → [!tip] Tip) (ED-15)
- an unknown type's icon lists the four with Note selected and "Close"; Esc keeps it, choosing Note writes [!note] (ED-15, FILE-03)
- a press beside a callout's icon, on its title, isn't the icon's (ED-15, §6.1 G2)
- Ctrl+Enter on a callout's first line opens the picker on its type, not on its body; a callout in a list item keeps its marker (ED-23, ED-15)
- a read-only view inserts no callout and opens no picker (ED-15, FILE-03)

The log's only warning is the container's portal line
(`xdg-desktop-portal-gtk-WARNING … Could not connect`); no GTK warning or
critical.

The bottom-of-view check fails if `place_callout_picker` closes the picker
instead of hiding it (checked by putting `close()` back: `None shown
false`).

A GTK behaviour this step met: with the title "Note" selected, deleting it
and then selecting the new title left the selection empty a moment later
under Xvfb (the first draft of this check failed with `(2, 20, 20)`).
`choose_callout` therefore puts each splice's text in after the old text,
selects the new title (the title splice, `retype`'s second), and only then
deletes the old text, so the selection is never empty on the way. The likely
cause is GTK giving up and re-claiming the PRIMARY selection; the comment
says so without claiming more.

- [ ] **Step 5: i18n and the audits**

Modify `po/POTFILES` (the new file), as this diff against `27996bf`:

```diff
diff --git a/po/POTFILES b/po/POTFILES
index 42da269..e6db9e4 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -30,4 +30,5 @@ crates/burrow/src/properties/chips.rs
 crates/burrow/src/properties/date.rs
 crates/burrow/src/properties/suggest.rs
 crates/burrow/src/app/window/find_bar.rs
 crates/burrow/src/editor/attach.rs
+crates/burrow/src/editor/callout.rs
```

Then regenerate the template:
```sh
tools/i18n/update-pot.sh
```
Expected: `po/burrow.pot: 218 entries (including the header)`. New
msgids: "Note", "Tip", "Danger", "Callout Type", "Apply", "also {alias}"
and "Keep {type}" (each with its Translators comment where the code has
one); "Warning", "Close", "Choose", "Enter" and "Esc" were there already.

Modify `docs/editor-notes.md` (§14 and G2 audit rows), as this diff against `27996bf`:

```diff
diff --git a/docs/editor-notes.md b/docs/editor-notes.md
index 781d6f7..cdfba11 100644
--- a/docs/editor-notes.md
+++ b/docs/editor-notes.md
@@ -17,8 +17,10 @@ GtkSourceView 5.22.0, is at the end of this file. Against Burrow's shortcuts:
 | Ctrl+/ (insert menu) | `select-all` (also Ctrl+KP_Divide) | Override in the capture phase, as ED-13 says; Ctrl+A still selects all | 7 |
 | Ctrl+Shift+X (strikethrough) | GtkSourceView `change-number` (−1) | Overridden in the capture phase (`editor/writing.rs`); always taken, even when it changes nothing, so `change-number` never runs. Fidelity check "Ctrl+Shift+X never reaches GtkSourceView's change-number" | 7 |
 | Alt+Left / Alt+Right (back / forward, NAV-07) | GtkSourceView `move-words` (−1 / +1) | The view handles the key before a window shortcut sees it. Claim Alt+Left/Right in a capture-phase controller on the window | 3 |
 | Ctrl+Enter (toggle task) | none | Handled by the editor in the capture phase (Task 14) | 2 |
+| Ctrl+Enter on a callout's first line (Callout Type picker, ED-15, ED-23) | none | Capture phase (`editor/callout.rs`), after the task toggle: taken only on a callout's first line, so Ctrl+Enter elsewhere is still ignored (§20) | 7 |
+| Up, Down, Enter, Esc while the Callout Type picker is open (ED-15) | arrows move the cursor; Enter commits a line break | Capture phase, first among the editor's keys (after the link popup's), only while the picker is open. Any other key closes it and goes on unchanged; modifier keys leave it open | 7 |
 | Tab / Shift+Tab (tables, list indent) | Tab inserts a tab; Shift+Tab is GtkSourceView's unindent; Ctrl+Tab and Ctrl+Shift+Tab move focus | Capture phase (`editor/writing.rs`): taken on a table's line (ED-14, `editor/tables.rs`: next and previous cell; Shift+Tab in the first cell is taken and does nothing) and on a list item's line (ED-17), so Tab elsewhere still inserts a tab, Shift+Tab still unindents, and Ctrl+Tab and Ctrl+Shift+Tab still move focus (§20) | 7 |
 | Enter, Ctrl+Shift+Enter, Esc in a table (ED-14) | Enter commits a line break; Ctrl+Shift+Enter and Esc: none on the view | Capture phase, on a table's line only (`editor/tables.rs`): Enter moves down a row (or adds one), Ctrl+Shift+Enter adds a column, Esc leaves the table. Shift+Enter and Ctrl+Enter there go on as before. The link popup takes Enter and Esc first while it is open (ED-16) | 7 |
 | Enter, Shift+Enter (list and quote continuation) | none (the view commits a line break) | Capture phase: Enter on a list item or quote line only (ED-17, §20); Shift+Enter is always a plain line break | 7 |
 | Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K, Ctrl+M, Ctrl+F, Ctrl+N, Ctrl+O, Ctrl+Shift+B, Ctrl+Shift+F, Ctrl+Shift+H, Alt+Enter, F2, F9 | none | No clash (rechecked in milestone 7: no window accelerator uses Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K or Ctrl+Shift+H either) | — |
@@ -52,8 +54,9 @@ Built-in bindings to keep, but know about:
 | Emoji chooser (Ctrl+.) | **Safe:** opens beside the cursor | `drive.sh`, same line, root screenshot `g2-emoji` |
 | Completion (Ctrl+Space) | Inert (no providers); process survived | Binding list; `drive.sh`; Burrow uses its own popovers |
 | Clicks in text, drag selection | Safe (the spike), and with ED-04's deferral | Spike, `drive.sh` |
 | Hover providers, gutters, space drawing | Not used | Never enabled |
+| Callout icon clicks (ED-15) | **Burrow's own:** `LiveView::callout_icon_at` compares the pointer with the drawn icons' rectangles (from `cursor_locations` of each title's start), so a click on the hidden `> [!type]` before the title never reaches a GTK position look-up; the press is claimed before the text view sees it | Fidelity checks "a click on a callout's icon reopens the picker …" and "a press beside a callout's icon … isn't the icon's" (milestone 7) |
 | `GtkSourceSearchContext` | **Not used** since 2026-11-27 (find matches with Burrow's matcher, §20). **Safe** (2026-11-26): it walks buffer iterators only; the view's search hooks use `gtk_text_view_get_line_at_y` | Source read and Xvfb run, below (milestone 6, ED-21) |
 | libspelling menu and word-at-pointer | **Safe** (2026-11-28): libspelling 0.4.11 calls no `gtk_text_view_*` function; it corrects the word at the cursor. Its sample moves the cursor to a right-click with `get_iter_at_location`; Burrow uses its own hit-test (`LiveView::iter_at_point`) | Source read and Xvfb runs, below (milestone 7, ED-22) |
 | Drop positions (drag and drop) | **Files: Burrow's own** (ED-18, 2026-11-28): a capture-phase `GtkDropTarget` for `GdkFileList` maps the point with `LiveView::pos_at` (`line_at_y`, then `cursor_locations` per character), so a file drop never reaches GTK's target. **Text: safe while G11 holds**: GtkTextView's own `G_TYPE_STRING` drop target and its drop-scroll timeout map the pointer with `gtk_text_layout_get_iter_at_pixel`, the click path | Source read and fidelity checks, below (milestone 7) |
 | GtkSourceView's colour drop (`gtk_source_view_rgba_drop`) | **Removed** (2026-11-26): it maps the drop point with `get_iter_at_location`. `LiveView::new` removes the view's `GdkRGBA` drop target | Source read (`gtksourceview.c:1578`, `4733`); fidelity check "the view has no colour drop target (G2)" (milestone 6) |
```

Then record the decisions in spec §20, at the end of "Decided while
planning milestone 7" (before "## 21. Revision history"), as this diff:

```diff
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index be9adc8..aa63d2c 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -2292,8 +2292,48 @@ with rabbit ears, in `design/icon/`).
 - **Inserted blocks at the top of a note** (controller, Task 2 review,
   ED-13): a block whose first line is a dash rule (`---`, the divider) gets a
   blank line before it on the note's first line, or it would open front
   matter. A table or callout can start the note.
+- **Callout insertion and the type picker** (controller, Task 3 review,
+  ED-15, ED-23):
+  - **The title follows the type** only while it is the old type's default
+    title in the user's language ("Note" → "Warning"), or reads as the
+    written type, ignoring case (`[!info] Info` → `[!tip] Tip`). Any other
+    title is kept, an empty one stays empty, and a fold marker (`[!tip]-`)
+    and the spacing stay.
+  - **A callout's current type** is the kind its written type is a name or
+    alias of (`[!success]` is a tip), so choosing it changes nothing
+    (FILE-03). A type that isn't one of the four (`[!abstract]`, `[!todo]`)
+    renders as a note: the picker selects Note, its Esc hint reads "Close",
+    and any row chosen rewrites the type, Note included.
+  - **Undo:** the insertion and a choice in the picker are an undo step each.
+  - **The keyboard way in** is Ctrl+Enter on a callout's first line, as
+    Ctrl+Enter toggles a task; it is tried after the task toggle. Elsewhere
+    Ctrl+Enter is still ignored.
+  - **Keys:** while the picker shows, Up and Down (wrapping), Enter and Esc
+    are its own. Modifier keys leave it open. Any other key closes it,
+    changing nothing, and goes on, so typing after an insert replaces the
+    selected "Note". A cursor move, a click elsewhere, an edit that isn't
+    Burrow's, a load or reload, and focus leaving close it the same way.
+    While its line is scrolled out of view it hides, and a key closes it.
+  - **The Esc hint names the callout's type** when the picker is reopened
+    ("Keep Tip"): one string, "Keep {type}", of which B7's "Keep Note" is the
+    Note case.
+  - **After a choice,** a callout just inserted keeps its new title
+    selected; a reopened one leaves the cursor where it was. A click on the
+    icon gives the editor the focus, so the keys reach the picker, and closes
+    the link popup and the table hint bar.
+  - **Where the picker points:** at the title after an insert (B7), at the
+    icon after a click, and at the `[!type]` text after Ctrl+Enter.
+  - **The icon's click area** is the 16 px icon and 3 px around it, less than
+    the 8 px gap to the title, so a press on the title is the text's.
+  - **Colours:** the picker's icons use libadwaita's colours (THEME-01): the
+    standalone form of `--accent-blue` for Note, and `--success-color`,
+    `--warning-color` and `--error-color`.
+  - **Danger keeps the editor's existing icon**, the filled
+    `dialog-error-symbolic`, in the picker as in the text (ED-07), not B7's
+    outlined "!".
+  - **Read-only views** insert no callout and open no picker.
 
 ## 21. Revision history
 
 - **Rev 1** (2026-11-08): first complete draft.
```

- [ ] **Step 6: Verify**

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace            # 1128 pass
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md   # 333 PASS / 0 FAIL
tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md   # every line PASS
```
The keystroke path gains one `RefCell` look-up (is the picker open?) per
key; the bench's keystroke verdicts passed on every run (p95 between
10.8 and 18.1 ms, the known bimodal spread).

Screenshots (look at each next to `design/mockups/B7-New-callout.png`):
```sh
tools/xvfb/drive.sh t3-b7 "size 1000,880; wait 3; shot t3-b7-light" --dev-open docs/spike/home-server.md --cursor 8:0 --insert-callout --light
tools/xvfb/drive.sh t3-b7d "size 1000,880; wait 3; shot t3-b7-dark" --dev-open docs/spike/home-server.md --cursor 8:0 --insert-callout --dark
tools/xvfb/drive.sh t3-keys "size 1000,880; wait 3; key Down; key Down; wait 1; shot t3-keys-picked; key Return; wait 1; shot t3-keys-applied" --dev-open docs/spike/home-server.md --cursor 8:0 --insert-callout --light
tools/xvfb/drive.sh t3-icon "size 1000,880; wait 3; click 143,302; wait 1; shot t3-icon-open; key Up; key Return; wait 1; shot t3-icon-applied" --dev-open docs/spike/home-server.md --cursor 12:0 --light
tools/xvfb/drive.sh t3-ctrl "size 1000,880; wait 3; key ctrl+Return; wait 1; shot t3-ctrl-open" --dev-open docs/spike/home-server.md --cursor 9:20 --light
tools/xvfb/drive.sh t3-bottom "size 1000,880; wait 3; shot t3-bottom-open; key Down; key Return; wait 1; shot t3-bottom-applied" --dev-open target/fixtures/long-5000.md --cursor 33:0 --insert-callout --light
tools/xvfb/drive.sh t3-rowclick "size 1000,880; wait 3; click 300,426; wait 1; shot t3-rowclick" --dev-open docs/spike/home-server.md --cursor 8:0 --insert-callout --light
```
Expected:
- `t3-b7-light.png` / `t3-b7-dark.png`: between the paragraph and the
  Static IP callout, a blue callout with `> [!note] Note` revealed and
  "Note" selected, `>` on the next line; under it the picker: "Callout
  Type", rows Note (blue circled i, "also info", selected), Tip (green bulb,
  "also success"), Warning (yellow-brown triangle, no alias), Danger (red,
  "also error"); footer `↑↓ Choose`, `Enter Apply`, `Esc Keep Note`. In
  dark the icons are the light tints. Xvfb has no compositor: no rounded
  corners, shadow or arrow (as Task 2 found).
- `t3-keys-picked.png`: Warning selected; `t3-keys-applied.png`: a yellow
  callout `> [!warning] Warning` with "Warning" selected, picker gone.
- `t3-icon-open.png`: the picker under the Static IP callout's icon, Warning
  selected, `Esc Keep Warning`; `t3-icon-applied.png`: the callout green
  with its bulb, still titled "Static IP", the cursor still on "## To do".
- `t3-ctrl-open.png`: the picker under `warning` in the revealed
  `> [!warning] Static IP`, Warning selected.
- `t3-bottom-open.png`: line 33 is the last in view of long-5000; the view
  scrolls a little, the new callout sits at the bottom with "Note"
  selected, and the picker shows above it (GTK flips it: no room below).
  `t3-bottom-applied.png`: Down, Return made it `> [!tip] Tip`.
- `t3-rowclick.png`: a pointer click on the Tip row made the new callout
  `> [!tip] Tip`, "Tip" selected; the view's click gesture didn't take it.

The icon's position, 143,302, is where a plain shot of this note at
1000×880 (cursor on line 12) draws it; take one first if the layout
differs.

Real app (a throwaway vault):
```sh
mkdir -p target/t3-vault && printf '# Tips\n\nIntro line.\n\n> [!tip] Remember\n> Back up first.\n\nAfter the callout.\n' > target/t3-vault/Tips.md
tools/xvfb/app.sh t3-app "wait 3; size 1000,700; wait 1; mtime Tips.md; click 357,277; wait 1; key Return; click 357,277; wait 1; key Escape; click 357,277; wait 1; key Down; key Up; key Return; wait 4; mtime Tips.md" target/t3-vault
tools/xvfb/app.sh t3-app2 "wait 3; size 1000,700; wait 1; click 357,277; wait 1; key Down; key Return; wait 4; wshot t3-app2-a; sh cat Tips.md; key ctrl+z; wait 4; sh cat Tips.md" target/t3-vault
```
Expected: `t3-app` prints the same mtime twice (FILE-03). `t3-app2` prints
the file with `> [!warning] Remember`, then after Ctrl+Z with
`> [!tip] Remember`.

Remove the container when done: `tools/xvfb/down.sh`.

- [ ] **Step 7: Commit**

```sh
git add -A crates docs po
git commit -m "feat: callout insertion and the type picker (ED-15)" \
  -m "Co-Authored-By: <your harness's trailer>"
```

(The original work landed as `cfb11a7` and the review fixes as `3e31862`,
"fix: Task 3 review fixes; picker at the bottom of the view (ED-15, ED-23,
§20)"; reproducing both as the one commit above gives the same tree.)

### Task 4: Lists, quotes, formatting shortcuts and URL paste

**Requirements:**
- **ED-17:**
  - Enter continues a list, and ends it on an empty item.
  - Tab and Shift+Tab indent and outdent list items outside tables.
  - Ctrl+B, Ctrl+I, Ctrl+Shift+X, Ctrl+Shift+H, Ctrl+E and Ctrl+K wrap the selection, or insert their markers with the cursor between them.
  - A URL pasted over selected text makes `[text](url)`. Other text is pasted verbatim, with its line endings converted.
- **Spec §20, "Decided while planning milestone 7":**
  - Ctrl+K makes `[text]()`, or `[]()` with nothing selected.
  - Enter continues a quote or callout with its nesting, and Enter on an empty `>` line ends it.
  - Ben's rulings of 2026-11-29: an empty nested item outdents one level, and shows as an item, not a setext underline.
- **Spec §20, "Decided at milestone 2's checklist":** Shift+Tab is list outdent, and Ctrl+Shift+Tab still moves to the header.
- **Also:**
  - ED-19 and ED-23: Ctrl+Enter is left as it is.
  - §14 and the binding audit.
  - FILE-01 and FILE-03.

**Files:**
- Create:
  - `crates/burrow-core/src/edit.rs`: the pure helpers and their unit tests.
  - `crates/burrow/src/editor/writing.rs`: the keys, the table seam, the Latin-key fallback and the paste rule.
  - `crates/burrow/src/dev/writing.rs`: the fidelity checks.
- Modify:
  - `crates/burrow-core/src/lib.rs`: `pub mod edit;`.
  - `crates/burrow-core/src/markdown/parse.rs`: an empty nested item is a list item (Ben, 2026-11-29), with tests in `crates/burrow-core/tests/markdown.rs`.
  - `crates/burrow/src/editor/mod.rs`: `mod writing;`, the keycode passed through, and one arm in the capture-phase key controller.
  - `crates/burrow/src/editor/attach.rs`:
    - `Spot`, `weak`, `cursor_spot` and `drop_spot` become `pub(super)`.
    - The paste handler tries `paste_over_selection`.
    - The `// Task 4:` URI fallback goes through `paste_text_at`.
  - `crates/burrow/src/editor/complete.rs`: adds `Completion::composing`, and makes `in_code` `pub(super)`.
  - `crates/burrow/src/dev/mod.rs`.
  - `crates/burrow/src/dev/fidelity.rs`: one call.
  - `docs/editor-notes.md`: the binding audit rows.
  - The spec's §20: Ben's two rulings and Task 4's choices.
- Unchanged:
  - `po/POTFILES`: there are no new user-visible strings.
  - §14: every row already describes what was built.

**Interfaces:**
```rust
// burrow_core::edit
pub struct Splice { pub range: Range<usize>, pub text: String }   // bytes of a line → text ("\n" for line breaks)
pub type EnterEdit = Splice;                                      // cursor goes after `text`
pub struct LineSplice { pub line: usize, pub range: Range<usize>, pub text: String }
pub enum ItemKind { Bullet(char), Ordered { number: u64, digits: usize, delim: char } }
pub struct Item { pub kind: ItemKind, pub marker: usize, pub marker_end: usize, pub after_marker: usize, pub task: Option<usize>, pub content: usize }
pub struct Prefix { pub quote: usize, pub depth: usize, pub item: Option<Item> }
pub fn prefix(line: &str) -> Prefix;
pub fn on_enter(line: &str, cursor_col: usize) -> Option<EnterEdit>;      // the line alone; None: plain newline
pub fn on_enter_in(lines: &[&str], line: usize, cursor_col: usize) -> Option<Vec<LineSplice>>; // with nesting: an empty nested item outdents, an empty nested `>` line drops one `>`
pub fn indent(lines: &[&str], first: usize, last: usize) -> Option<Vec<LineSplice>>;  // None: not a list item; Some(empty): taken, no change (first item)
pub fn outdent(lines: &[&str], first: usize, last: usize) -> Option<Vec<LineSplice>>; // Some(empty): taken, no change (top level)
pub enum Marker { Bold, Italic, Strike, Highlight, Code, Link }
pub struct Wrapped { pub splices: Vec<Splice>, pub selection: Range<usize> } // open and close are always separate splices
pub fn wrap(line: &str, sel: Range<usize>, marker: Marker) -> Wrapped;
pub fn is_url(text: &str) -> bool;
pub fn paste_link(selected: &str, pasted: &str) -> Option<String>;

// editor (crate-private, `impl Inner` in editor/writing.rs)
fn writing_key(&self, key: gdk::Key, code: u32, mods: gdk::ModifierType) -> bool; // from the capture-phase key controller
fn table_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> Option<bool>;     // THE SEAM for Task 2, called first: Some(taken) for Tab/Shift+Tab/Enter/Ctrl+Shift+Enter/Esc on a table line (today Some(false): GTK's); None elsewhere
pub(super) fn paste_over_selection(&self) -> bool;
pub(super) fn paste_text_at(&self, cb: gdk::Clipboard, spot: attach::Spot);
// public, for the developer modes
impl LiveEditor {
    pub fn writing_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool;
    pub fn writing_key_code(&self, key: gdk::Key, code: u32, mods: gdk::ModifierType) -> bool;
}
```
How this differs from the brief's sketch:
- `wrap` takes one line and returns splices plus the new selection, so only the markers' bytes change (FILE-03).
- `EnterEdit` is a `Splice`.
- Nesting-aware Enter, indent and outdent work over a window of lines.

**Verification:** container-verified.
- Fidelity r1: 301 PASS / 0 FAIL, 24 of them new.
- Release bench on long-5000: 17 PASS / 0 FAIL, two runs.
- Real-app runs:
  - `t4-list-a`: Enter continues a list, and Tab nests an item.
  - `t4-format`: Ctrl+B, Ctrl+K and Ctrl+Shift+X, and a quote continued and then ended.
  - `t4-nest-a` and `t4-nest-b`: Enter then Tab under “Coffee beans” leaves it plain text, not a heading, and the next Enter outdents the empty item to `- `.

**Behaviour:** recorded in spec §20, under "Decided while planning milestone 7":
- Ben's two rulings of 2026-11-29.
- List indent and outdent: the indent unit, sub-items, renumbering to 1, and the first item.
- Enter continuing a list.
- The formatting keys.
- A pasted URL.
- Where Enter and Tab stay plain.
- Enter staying cheap.

- [ ] **Step 1: Write the core helpers and their tests**

Create `crates/burrow-core/src/edit.rs` with exactly:

```rust
//! Writing helpers (spec ED-17, §20 "Decided while planning milestone 7"):
//! what Enter does on a list or quote line, list indent and outdent, the
//! formatting keys' markers, and the URL-paste rule. Pure text in, edits
//! out; the editor applies each result as one undo step.
//!
//! Every result is a set of [`Splice`]s: byte ranges of a line and the text
//! that replaces them. Line breaks in inserted text are `"\n"`; the editor
//! converts them to the note's line ending as they go in (FILE-01).

use std::ops::Range;

/// Replace bytes `range` of a line with `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    pub range: Range<usize>,
    pub text: String,
}

impl Splice {
    fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self {
            range,
            text: text.into(),
        }
    }
}

/// What Enter does instead of a plain line break: replace `range` of the
/// cursor's line with `text`, and put the cursor after `text`.
pub type EnterEdit = Splice;

/// A [`Splice`] on line `line` of the lines given to [`indent`] or
/// [`outdent`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineSplice {
    pub line: usize,
    pub range: Range<usize>,
    pub text: String,
}

/// A list item's marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    /// `-`, `*` or `+`.
    Bullet(char),
    /// `1.` or `1)`: the number, how many digits it was written with, and
    /// the delimiter.
    Ordered {
        number: u64,
        digits: usize,
        delim: char,
    },
}

/// A list item at the start of a line (after any quote markers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: ItemKind,
    /// Where the marker starts: `Prefix::quote..marker` is the indentation.
    pub marker: usize,
    /// Just after the marker.
    pub marker_end: usize,
    /// After the whitespace that follows the marker.
    pub after_marker: usize,
    /// Where a task's box (`[ ]`, `[x]` or `[X]`, three bytes) starts.
    pub task: Option<usize>,
    /// Where the item's text starts.
    pub content: usize,
}

/// How a line starts: its quote markers, then a list item's marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefix {
    /// Bytes `..quote` are the line's `>` markers, with the spaces before,
    /// between and after them (`"> > "`). 0 on a line outside a quote.
    pub quote: usize,
    /// How many `>` markers there are.
    pub depth: usize,
    /// The list item the line starts, if any.
    pub item: Option<Item>,
}

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

/// How `line` starts (CommonMark's rules, simplified to one line): up to
/// three spaces then `>` (and one space or tab) for each quote level; then
/// any indentation and a bullet (`-`, `*`, `+`) or an ordered marker (one to
/// nine digits and `.` or `)`), followed by a space, a tab or the line's end;
/// then an optional task box. Whether the line really is a list item (and
/// not, say, a `- - -` rule or a line in a code block) is the parser's
/// call: the editor checks its model too.
pub fn prefix(line: &str) -> Prefix {
    let b = line.as_bytes();
    let (mut quote, mut depth) = (0, 0);
    loop {
        let mut j = quote;
        while j < b.len() && b[j] == b' ' && j - quote < 3 {
            j += 1;
        }
        if j < b.len() && b[j] == b'>' {
            j += 1;
            if j < b.len() && is_blank(b[j]) {
                j += 1;
            }
            quote = j;
            depth += 1;
        } else {
            break;
        }
    }
    let mut marker = quote;
    while marker < b.len() && is_blank(b[marker]) {
        marker += 1;
    }
    let ends_marker = |at: usize| at == b.len() || is_blank(b[at]);
    let kind_end = match b.get(marker) {
        Some(&c @ (b'-' | b'*' | b'+')) if ends_marker(marker + 1) => {
            Some((ItemKind::Bullet(c as char), marker + 1))
        }
        Some(c) if c.is_ascii_digit() => {
            let digits = b[marker..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            let at = marker + digits;
            match b.get(at) {
                Some(&d @ (b'.' | b')')) if digits <= 9 && ends_marker(at + 1) => Some((
                    ItemKind::Ordered {
                        number: line[marker..at].parse().unwrap_or(0),
                        digits,
                        delim: d as char,
                    },
                    at + 1,
                )),
                _ => None,
            }
        }
        _ => None,
    };
    let item = kind_end.map(|(kind, marker_end)| {
        let skip = |mut at: usize| {
            while at < b.len() && is_blank(b[at]) {
                at += 1;
            }
            at
        };
        let after_marker = skip(marker_end);
        let rest = &b[after_marker..];
        let task = (rest.len() >= 3
            && rest[0] == b'['
            && matches!(rest[1], b' ' | b'x' | b'X')
            && rest[2] == b']'
            && (rest.len() == 3 || is_blank(rest[3])))
        .then_some(after_marker);
        let content = task.map_or(after_marker, |t| skip(t + 3));
        Item {
            kind,
            marker,
            marker_end,
            after_marker,
            task,
            content,
        }
    });
    Prefix { quote, depth, item }
}

/// The marker of the item after one of `kind`: the same bullet, or the
/// next number with the same delimiter (`9.` → `10.`, `1)` → `2)`). A
/// number written with leading zeros keeps its width (`07.` → `08.`).
fn next_marker(kind: ItemKind) -> String {
    match kind {
        ItemKind::Bullet(c) => c.to_string(),
        ItemKind::Ordered {
            number,
            digits,
            delim,
        } => {
            let next = number.saturating_add(1);
            let width = if digits > 1 && next.to_string().len() < digits {
                digits
            } else {
                0
            };
            format!("{next:0width$}{delim}")
        }
    }
}

/// What Enter does at byte `cursor_col` of `line` (ED-17, §20), or `None`
/// for a plain line break.
///
/// - **A list item with text** continues: a new line with the same quote
///   markers and indentation, the same bullet or the next number, the same
///   spacing, and `[ ] ` for a task (a done task continues as an open one).
///   Text after the cursor moves to the new item, without the spaces in
///   front of it.
/// - **An empty item** (nothing after its marker or box) ends the list: its
///   marker and indentation go, and no line is added. In a quote the line
///   keeps its `>` markers, so the next Enter ends the quote.
/// - **A quote or callout line with text** continues with the same `>`
///   markers, nesting kept. **An empty `>` line** ends the quote: the line
///   is left empty.
/// - With the cursor in the markers or the indentation, Enter is plain.
///
/// This is the line on its own; [`on_enter_in`] adds the nesting rules
/// (an empty nested item outdents first), which need the lines above.
pub fn on_enter(line: &str, cursor_col: usize) -> Option<EnterEdit> {
    let col = cursor_col.min(line.len());
    let p = prefix(line);
    let rest_start = |from: usize| from + line[from..].bytes().take_while(|c| is_blank(*c)).count();
    if let Some(it) = p.item {
        if line[it.content..].trim().is_empty() {
            return (col >= it.marker_end).then(|| Splice::new(p.quote..line.len(), ""));
        }
        if col < it.content {
            return None;
        }
        let task = it.task.map_or(String::new(), |t| {
            format!("[ ]{}", &line[t + 3..it.content])
        });
        let text = format!(
            "\n{}{}{}{}",
            &line[..it.marker],
            next_marker(it.kind),
            &line[it.marker_end..it.after_marker],
            task
        );
        return Some(Splice::new(col..rest_start(col), text));
    }
    if p.depth == 0 {
        return None;
    }
    if line[p.quote..].trim().is_empty() {
        return Some(Splice::new(0..line.len(), ""));
    }
    if col < p.quote {
        return None;
    }
    Some(Splice::new(
        col..rest_start(col),
        format!("\n{}", &line[..p.quote]),
    ))
}

/// Byte where the first `depth` quote markers of `line` (with the spaces
/// around them) end.
fn quote_end(line: &str, depth: usize) -> usize {
    if depth == 0 {
        return 0;
    }
    let b = line.as_bytes();
    let (mut at, mut seen) = (0, 0);
    while at < b.len() && seen < depth {
        if b[at] == b'>' {
            seen += 1;
            at += 1;
            if at < b.len() && is_blank(b[at]) {
                at += 1;
            }
        } else {
            at += 1;
        }
    }
    at
}

/// Enter at byte `cursor_col` of line `line` of `lines` (ED-17, §20, Ben's
/// ruling of 2026-11-29), as line splices; the cursor ends after the text
/// they insert (or where they deleted). `None`: a plain line break.
///
/// As [`on_enter`], except for nesting: **an empty nested item outdents one
/// level** (as Shift+Tab, [`outdent`]), and only an empty top-level item
/// ends the list. Likewise **an empty `>` line in a nested quote** drops one
/// `>` (`> > ` → `> `), and only an empty `>` line at the first level ends
/// the quote. Only the nested-item case reads the lines above (for the
/// item's parent); otherwise `lines` may hold just the cursor's line.
pub fn on_enter_in(lines: &[&str], line: usize, cursor_col: usize) -> Option<Vec<LineSplice>> {
    let text = *lines.get(line)?;
    let e = on_enter(text, cursor_col)?;
    let p = prefix(text);
    let one = |range: Range<usize>, t: String| {
        Some(vec![LineSplice {
            line,
            range,
            text: t,
        }])
    };
    match p.item {
        // Nested means under a parent item, not merely indented: ` - `
        // after ` - a` is top-level and ends the list.
        Some(it)
            if text[it.content..].trim().is_empty()
                && it.marker > p.quote
                && above(
                    &lines.iter().map(|l| lead(l)).collect::<Vec<_>>(),
                    line,
                    true,
                )
                .0
                .is_some() =>
        {
            outdent(lines, line, line)
        }
        None if p.depth > 1 && text[p.quote..].trim().is_empty() => one(
            0..text.len(),
            text[..quote_end(text, p.depth - 1)].to_string(),
        ),
        _ => one(e.range, e.text),
    }
}

/// Columns of leading whitespace in `ws` (a tab moves to the next multiple
/// of four).
fn columns(ws: &str) -> usize {
    ws.chars().fold(0, |col, c| match c {
        '\t' => col + 4 - col % 4,
        _ => col + 1,
    })
}

/// A line's quote prefix, the end of its indentation, and that
/// indentation's width in columns.
struct Lead {
    quote: usize,
    depth: usize,
    ws_end: usize,
    cols: usize,
    blank: bool,
    item: Option<Item>,
}

fn lead(line: &str) -> Lead {
    let p = prefix(line);
    let ws = line[p.quote..].bytes().take_while(|c| is_blank(*c)).count();
    Lead {
        quote: p.quote,
        depth: p.depth,
        ws_end: p.quote + ws,
        cols: columns(&line[p.quote..p.quote + ws]),
        blank: line[p.quote..].trim().is_empty(),
        item: p.item,
    }
}

/// The lines indent and outdent move: `first..=last`, then the lines below
/// that are deeper than the shallowest of them (the last item's sub-items
/// and continuation lines, blank lines between them included). Returns the
/// shallowest indentation and the block's last line.
fn block(lines: &[&str], leads: &[Lead], first: usize, last: usize) -> (usize, usize) {
    let depth = leads[first].depth;
    let base = (first..=last)
        .filter(|&k| !leads[k].blank)
        .map(|k| leads[k].cols)
        .min()
        .unwrap_or(0);
    let mut end = last;
    for (k, l) in leads.iter().enumerate().take(lines.len()).skip(last + 1) {
        if l.blank {
            continue;
        }
        if l.depth != depth || l.cols <= base {
            break;
        }
        end = k;
    }
    (base, end)
}

/// The item above `first` that it would nest under (`deeper == false`:
/// the nearest item at the same indentation), or that is its parent
/// (`deeper == true`: the nearest item less indented). Stops at a line
/// less indented than `first` that isn't an item (the paragraph before the
/// list), or at another quote level. Also reports whether any item line
/// passed on the way is indented with a tab.
fn above(leads: &[Lead], first: usize, parent: bool) -> (Option<usize>, bool) {
    let me = &leads[first];
    let mut tabbed = false;
    for k in (0..first).rev() {
        let l = &leads[k];
        if l.blank {
            continue;
        }
        if l.depth != me.depth {
            break;
        }
        if l.item.is_none() && l.cols < me.cols {
            break;
        }
        if l.item.is_some() {
            tabbed |= l.cols > 0 && l.ws_end > l.quote && l.cols != l.ws_end - l.quote;
            let found = if parent {
                l.cols < me.cols
            } else {
                l.cols == me.cols
            };
            if found {
                return (Some(k), tabbed);
            }
            if l.cols < me.cols {
                break;
            }
        }
    }
    (None, tabbed)
}

/// The splice that makes an ordered item number 1, keeping its delimiter
/// and, when written with leading zeros, its width (`03.` → `01.`); `None`
/// for a bullet or an item already numbered 1. CommonMark only lets an
/// ordered list interrupt a paragraph (the parent item's text) when it
/// starts at 1, so an item that becomes the first at a new level must be
/// renumbered or it reads as text (`1. a` / `   2. b` is `a 2. b`).
fn renumber_first(lines: &[&str], leads: &[Lead], k: usize) -> Option<LineSplice> {
    let it = leads[k].item?;
    let ItemKind::Ordered { number, digits, .. } = it.kind else {
        return None;
    };
    if number == 1 {
        return None;
    }
    let written = &lines[k][it.marker..it.marker_end - 1];
    let width = if written.starts_with('0') { digits } else { 0 };
    Some(LineSplice {
        line: k,
        range: it.marker..it.marker_end - 1,
        text: format!("{:0width$}", 1),
    })
}

/// Tab on a list item (ED-17): lines `first..=last` of `lines` (the
/// cursor's line, or the selection's), with the sub-items below the last,
/// move one level in. `None` when `first` isn't a list item (the key isn't
/// the list's).
///
/// The indent unit follows the list: a tab when its items are indented with
/// tabs, else the width of the item above's marker and the space after it
/// (`- ` is two columns, `1. ` three, `10. ` four), which is what nests the
/// item under it in CommonMark. The first item of a list has nothing above
/// to nest under: the key is taken and nothing changes (an empty list), as
/// Shift+Tab at the top level. An ordered item that becomes the first item
/// at its new level is renumbered to 1 ([`renumber_first`]). Blank lines
/// are left alone.
pub fn indent(lines: &[&str], first: usize, last: usize) -> Option<Vec<LineSplice>> {
    let leads: Vec<Lead> = lines.iter().map(|l| lead(l)).collect();
    let me = leads.get(first)?;
    me.item?;
    let last = last.clamp(first, lines.len() - 1);
    let (sibling, tabbed) = above(&leads, first, false);
    let (Some(sk), Some(s)) = (sibling, sibling.and_then(|k| leads[k].item)) else {
        return Some(Vec::new());
    };
    let own_tab = lines[first][me.quote..me.ws_end].contains('\t');
    let unit = if own_tab || tabbed {
        "\t".to_string()
    } else {
        " ".repeat((s.after_marker - s.marker).max(1))
    };
    let ws = &lines[first][me.quote..me.ws_end];
    let new_cols = columns(&format!("{unit}{ws}"));
    // The sibling's own sub-items already at the new level: then the moved
    // item isn't the first there.
    let joins = (sk + 1..first).any(|k| {
        !leads[k].blank
            && leads[k].depth == me.depth
            && leads[k].item.is_some()
            && leads[k].cols == new_cols
    });
    let (_, end) = block(lines, &leads, first, last);
    let mut out = Vec::new();
    for k in (first..=end).filter(|&k| !leads[k].blank && leads[k].depth == me.depth) {
        out.push(LineSplice {
            line: k,
            range: leads[k].quote..leads[k].quote,
            text: unit.clone(),
        });
        if k == first
            && !joins
            && let Some(r) = renumber_first(lines, &leads, k)
        {
            out.push(r);
        }
    }
    Some(out)
}

/// Shift+Tab on a list item (ED-17): lines `first..=last`, with the
/// sub-items below the last, move one level out, to the indentation of the
/// item they are nested under (or to none, without one). `None` when
/// `first` isn't a list item; an empty list when there is nothing to
/// outdent (the key is still the list's).
pub fn outdent(lines: &[&str], first: usize, last: usize) -> Option<Vec<LineSplice>> {
    let leads: Vec<Lead> = lines.iter().map(|l| lead(l)).collect();
    let me = leads.get(first)?;
    me.item?;
    let last = last.clamp(first, lines.len() - 1);
    let (base, end) = block(lines, &leads, first, last);
    if base == 0 || me.cols == 0 {
        return Some(Vec::new());
    }
    let target = above(&leads, first, true).0.map_or(0, |k| leads[k].cols);
    let delta = me.cols.saturating_sub(target).min(base);
    let mut out: Vec<LineSplice> = (first..=end)
        .filter(|&k| !leads[k].blank && leads[k].depth == me.depth)
        .map(|k| {
            let l = &leads[k];
            let ws = &lines[k][l.quote..l.ws_end];
            let (mut cols, mut bytes) = (0, 0);
            for c in ws.chars() {
                if cols >= delta {
                    break;
                }
                cols = columns(&ws[..bytes + 1]);
                bytes += c.len_utf8();
            }
            LineSplice {
                line: k,
                range: l.quote..l.quote + bytes,
                text: String::new(),
            }
        })
        .collect();
    // The old sibling below now follows the moved item, deeper than it: it
    // becomes its first sub-item when the moved item had none.
    let next = (end + 1..lines.len()).find(|&k| !leads[k].blank);
    // Sub-items below the selection, moved along, come first instead.
    let had_items = (last + 1..=end).any(|k| leads[k].item.is_some());
    if let Some(k) = next
        && !had_items
        && leads[k].depth == me.depth
        && leads[k].cols > target
        && let Some(r) = renumber_first(lines, &leads, k)
    {
        out.push(r);
    }
    Some(out)
}

/// A formatting key's markers (ED-17, §14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    /// Ctrl+B: `**`.
    Bold,
    /// Ctrl+I: `*`.
    Italic,
    /// Ctrl+Shift+X: `~~`.
    Strike,
    /// Ctrl+Shift+H: `==`.
    Highlight,
    /// Ctrl+E: backticks.
    Code,
    /// Ctrl+K: `[text]()` (§20).
    Link,
}

/// What a formatting key does: the edits, and the selection afterwards (in
/// the edited line's bytes; empty for a cursor).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrapped {
    pub splices: Vec<Splice>,
    pub selection: Range<usize>,
}

/// How many `c` end `s`.
fn run_before(s: &str, c: u8) -> usize {
    s.bytes().rev().take_while(|b| *b == c).count()
}

/// How many `c` start `s`.
fn run_after(s: &str, c: u8) -> usize {
    s.bytes().take_while(|b| *b == c).count()
}

/// Whether runs of `l` and `r` emphasis characters hold italic (`n == 1`:
/// an odd run, `*x*` or `***x***`) or bold (`n == 2`: two or more).
fn emphasis(l: usize, r: usize, n: usize) -> bool {
    if n == 1 {
        l % 2 == 1 && r % 2 == 1
    } else {
        l >= 2 && r >= 2
    }
}

/// The lengths of the runs of `c` in `s`, in order.
fn runs(s: &str, c: u8) -> Vec<usize> {
    let mut out = Vec::new();
    let mut n = 0;
    for b in s.bytes() {
        if b == c {
            n += 1;
        } else if n > 0 {
            out.push(n);
            n = 0;
        }
    }
    if n > 0 {
        out.push(n);
    }
    out
}

/// Whether `c` is a letter or digit (`_` emphasis can't open or close
/// inside a word: `my_var_name`).
fn wordy(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// Undo a marker already around bytes `a..b` of `line`, if there is one:
/// either just outside the selection (`**|text|**`, what selecting rendered
/// text gives) or as its first and last characters (`|**text**|`). With an
/// empty selection, an empty pair around the cursor (`**|**`, the key
/// pressed twice) is taken out.
///
/// The markers must open a span: the runs of that marker before them on the
/// line pair up (so `` `a`|`b` `` and `` `a`b`c` `` don't count). The text
/// between them must not hold the marker itself (a selection from one span
/// into the next), and `_` must not sit inside a word.
fn unwrap(line: &str, a: usize, b: usize, marker: Marker) -> Option<Wrapped> {
    let (before, sel, after) = (&line[..a], &line[a..b], &line[b..]);
    let outside = |n: usize, m: usize| Wrapped {
        splices: vec![Splice::new(a - n..a, ""), Splice::new(b..b + m, "")],
        selection: a - n..b - n,
    };
    let inside = |n: usize, m: usize| Wrapped {
        splices: vec![Splice::new(a..a + n, ""), Splice::new(b - m..b, "")],
        selection: a..b - n - m,
    };
    // Runs are counted after the line's list or quote prefix: a `*` bullet
    // isn't an emphasis marker.
    let skip = {
        let p = prefix(line);
        p.item.map_or(p.quote, |it| it.content).min(a)
    };
    let even = |upto: usize, c: u8| runs(&line[skip.min(upto)..upto], c).len().is_multiple_of(2);
    match marker {
        Marker::Bold | Marker::Italic => {
            let n = if marker == Marker::Bold { 2 } else { 1 };
            let holds = |inner: &str, c: u8| runs(inner, c).iter().any(|&k| emphasis(k, k, n));
            for c in *b"*_" {
                let flanked = |pre: &str, post: &str| {
                    c != b'_' || !(wordy(pre.chars().next_back()) || wordy(post.chars().next()))
                };
                let (l, r) = (run_before(before, c), run_after(after, c));
                if emphasis(l, r, n)
                    && even(a - l, c)
                    && !holds(sel, c)
                    && flanked(&before[..a - l], &after[r..])
                {
                    return Some(outside(n, n));
                }
                let (l, r) = (run_after(sel, c), run_before(sel, c));
                if l < sel.len()
                    && emphasis(l, r, n)
                    && even(a, c)
                    && !holds(&sel[l..sel.len() - r], c)
                    && flanked(before, after)
                {
                    return Some(inside(n, n));
                }
            }
            None
        }
        Marker::Strike | Marker::Highlight => {
            let d = if marker == Marker::Strike { "~~" } else { "==" };
            let pairs = |s: &str| s.matches(d).count().is_multiple_of(2);
            if before.ends_with(d)
                && after.starts_with(d)
                && pairs(&before[..a - 2])
                && !sel.contains(d)
            {
                Some(outside(2, 2))
            } else if sel.len() > 4
                && sel.starts_with(d)
                && sel.ends_with(d)
                && pairs(before)
                && !sel[2..sel.len() - 2].contains(d)
            {
                Some(inside(2, 2))
            } else {
                None
            }
        }
        Marker::Code => {
            let holds = |inner: &str, k: usize| runs(inner, b'`').contains(&k);
            let (l, r) = (run_before(before, b'`'), run_after(after, b'`'));
            if l > 0 && l == r && even(a - l, b'`') && !holds(sel, l) {
                return Some(outside(l, r));
            }
            let (l, r) = (run_after(sel, b'`'), run_before(sel, b'`'));
            if l > 0
                && l == r
                && sel.len() > 2 * l
                && even(a, b'`')
                && !holds(&sel[l..sel.len() - r], l)
            {
                // `` `` a`b `` ``: the padding spaces go with the fence.
                let inner = &sel[l..sel.len() - r];
                let pad = usize::from(
                    inner.len() >= 2
                        && inner.starts_with(' ')
                        && inner.ends_with(' ')
                        && inner.trim().len() + 2 == inner.len()
                        && (inner.trim().starts_with('`') || inner.trim().ends_with('`')),
                );
                return Some(inside(l + pad, r + pad));
            }
            None
        }
        Marker::Link => None,
    }
}

/// A formatting key on bytes `sel` of `line` (ED-17, §20).
///
/// - **With a selection** the key wraps it: `**text**`, `*text*`,
///   `~~text~~`, `==text==`, `` `text` `` (a longer fence, padded, when the
///   text has backticks of its own), and `[text]()` with the cursor between
///   the parentheses (Ctrl+K, §20). Spaces at the selection's ends stay
///   outside the markers (`** text**` isn't bold). The text stays selected.
/// - **Without one** it inserts the markers with the cursor between them;
///   Ctrl+K inserts `[]()` with the cursor between the brackets. The open
///   and close markers are always separate splices (in order; at a cursor,
///   both at the same place), so each key is its own undo step.
/// - **Toggling:** when the text is already wrapped in that marker (just
///   outside the selection, or as its first and last characters), the key
///   takes the markers off instead, so pressing it twice gives back the
///   original text. Bold and italic tell `**` from `*` by the length of the
///   run (`***x***` is both). Ctrl+K never unwraps.
pub fn wrap(line: &str, sel: Range<usize>, marker: Marker) -> Wrapped {
    let end = sel.end.min(line.len());
    let start = sel.start.min(end);
    let s = &line[start..end];
    let (a, b) = if s.trim().is_empty() {
        (end, end)
    } else {
        (
            start + s.len() - s.trim_start().len(),
            end - (s.len() - s.trim_end().len()),
        )
    };
    if let Some(done) = unwrap(line, a, b, marker) {
        return done;
    }
    let text = &line[a..b];
    let (open, close) = match marker {
        Marker::Bold => ("**".to_string(), "**".to_string()),
        Marker::Italic => ("*".to_string(), "*".to_string()),
        Marker::Strike => ("~~".to_string(), "~~".to_string()),
        Marker::Highlight => ("==".to_string(), "==".to_string()),
        Marker::Code => {
            let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            let fence = "`".repeat(longest + 1);
            let pad = if text.starts_with('`') || text.ends_with('`') {
                " "
            } else {
                ""
            };
            (format!("{fence}{pad}"), format!("{pad}{fence}"))
        }
        Marker::Link => {
            return if a == b {
                // Two inserts, not one: GTK's undo history merges a single
                // insert with the word typed just before it.
                Wrapped {
                    splices: vec![Splice::new(a..a, "["), Splice::new(a..a, "]()")],
                    selection: a + 1..a + 1,
                }
            } else {
                Wrapped {
                    splices: vec![Splice::new(a..a, "["), Splice::new(b..b, "]()")],
                    selection: b + 3..b + 3,
                }
            };
        }
    };
    let shift = open.len();
    // At a cursor the open and close markers are two splices at the same
    // place (applied back to front, close first): GTK's undo history merges
    // a single insert with the word typed just before it, so one insert
    // would undo together with that word.
    Wrapped {
        splices: vec![Splice::new(a..a, open), Splice::new(b..b, close)],
        selection: a + shift..b + shift,
    }
}

/// Whether `text` is a URL for ED-17's paste rule: one word (no spaces or
/// control characters, no `<` or `>`) starting with `http://`, `https://`
/// or `ftp://` and something after it, or `mailto:` and an address.
/// Letter case in the scheme doesn't matter.
pub fn is_url(text: &str) -> bool {
    if text.is_empty()
        || text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '<' || c == '>')
    {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    ["http://", "https://", "ftp://"]
        .iter()
        .any(|s| lower.starts_with(s) && lower.len() > s.len())
        || lower
            .strip_prefix("mailto:")
            .is_some_and(|rest| rest.contains('@') && !rest.starts_with('@'))
}

/// Whether every `[` in `text` is closed by a `]` after it (escaped ones
/// don't count): link text can hold balanced brackets only.
fn brackets_balance(text: &str) -> bool {
    let mut depth = 0i32;
    let mut escaped = false;
    for c in text.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

/// The Markdown a paste of `pasted` over the selected text `selected`
/// makes, when it is a link (ED-17): `[selected](url)`, when `pasted`
/// (spaces around it ignored) is a URL and `selected` is text on one line
/// that isn't a URL itself. Spaces at the selection's ends stay outside the
/// brackets. A URL with unbalanced parentheses goes in angle brackets, so
/// the link still ends where it should. `None`: paste the text as it is.
pub fn paste_link(selected: &str, pasted: &str) -> Option<String> {
    let url = pasted.trim();
    let text = selected.trim();
    if text.is_empty()
        || selected.contains(['\n', '\r', '\u{2029}'])
        || is_url(text)
        || !is_url(url)
        || !brackets_balance(text)
        || text.ends_with('\\')
    {
        return None;
    }
    let mut depth = 0i32;
    let balanced = url.chars().all(|c| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        depth >= 0
    }) && depth == 0;
    let dest = if balanced {
        url.to_string()
    } else {
        format!("<{url}>")
    };
    let lead = &selected[..selected.len() - selected.trim_start().len()];
    let trail = &selected[selected.trim_end().len()..];
    Some(format!("{lead}[{text}]({dest}){trail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line after applying `e`, and where the cursor ends up.
    fn enter(line: &str, col: usize) -> Option<(String, usize)> {
        on_enter(line, col).map(|e| {
            let mut s = line.to_string();
            s.replace_range(e.range.clone(), &e.text);
            (s, e.range.start + e.text.len())
        })
    }

    fn enter_end(line: &str) -> Option<String> {
        enter(line, line.len()).map(|(s, _)| s)
    }

    #[test]
    fn prefix_reads_bullets_numbers_tasks_and_quotes() {
        let p = prefix("  - [x] done");
        let it = p.item.unwrap();
        assert_eq!((p.quote, p.depth), (0, 0));
        assert_eq!(it.kind, ItemKind::Bullet('-'));
        assert_eq!((it.marker, it.marker_end, it.after_marker), (2, 3, 4));
        assert_eq!(it.task, Some(4));
        assert_eq!(it.content, 8);
        let p = prefix("> > 12) x");
        assert_eq!((p.quote, p.depth), (4, 2));
        assert_eq!(
            p.item.unwrap().kind,
            ItemKind::Ordered {
                number: 12,
                digits: 2,
                delim: ')'
            }
        );
        assert_eq!(prefix("-").item.unwrap().content, 1);
        assert!(prefix("-x").item.is_none());
        assert!(prefix("**bold**").item.is_none());
        assert!(prefix("1234567890. x").item.is_none());
        assert!(prefix("2020 was").item.is_none());
        assert!(prefix("- [ ]x").item.unwrap().task.is_none());
        assert_eq!(prefix(">quote").quote, 1);
        assert_eq!(prefix("    > deep").depth, 0);
    }

    #[test]
    fn enter_continues_every_list_form() {
        assert_eq!(enter_end("- a").as_deref(), Some("- a\n- "));
        assert_eq!(enter_end("* a").as_deref(), Some("* a\n* "));
        assert_eq!(enter_end("+ a").as_deref(), Some("+ a\n+ "));
        assert_eq!(enter_end("1. a").as_deref(), Some("1. a\n2. "));
        assert_eq!(enter_end("9. a").as_deref(), Some("9. a\n10. "));
        assert_eq!(enter_end("1) a").as_deref(), Some("1) a\n2) "));
        assert_eq!(enter_end("07. a").as_deref(), Some("07. a\n08. "));
        assert_eq!(enter_end("09. a").as_deref(), Some("09. a\n10. "));
        assert_eq!(enter_end("-   wide").as_deref(), Some("-   wide\n-   "));
        assert_eq!(enter_end("-\ttab").as_deref(), Some("-\ttab\n-\t"));
    }

    #[test]
    fn enter_continues_tasks_open() {
        assert_eq!(enter_end("- [ ] a").as_deref(), Some("- [ ] a\n- [ ] "));
        assert_eq!(enter_end("- [x] a").as_deref(), Some("- [x] a\n- [ ] "));
        assert_eq!(enter_end("- [X] a").as_deref(), Some("- [X] a\n- [ ] "));
        assert_eq!(enter_end("3. [x] a").as_deref(), Some("3. [x] a\n4. [ ] "));
    }

    #[test]
    fn enter_keeps_nesting() {
        assert_eq!(enter_end("  - a").as_deref(), Some("  - a\n  - "));
        assert_eq!(enter_end("\t\t1. a").as_deref(), Some("\t\t1. a\n\t\t2. "));
        assert_eq!(enter_end("> - a").as_deref(), Some("> - a\n> - "));
        assert_eq!(
            enter_end("> >   - [x] a").as_deref(),
            Some("> >   - [x] a\n> >   - [ ] ")
        );
    }

    #[test]
    fn enter_on_an_empty_item_ends_the_list() {
        assert_eq!(enter("- ", 2), Some((String::new(), 0)));
        assert_eq!(enter("-", 1), Some((String::new(), 0)));
        assert_eq!(enter("  - ", 4), Some((String::new(), 0)));
        assert_eq!(enter("10. ", 4), Some((String::new(), 0)));
        assert_eq!(enter("- [ ] ", 6), Some((String::new(), 0)));
        assert_eq!(enter("- [x]", 5), Some((String::new(), 0)));
        assert_eq!(enter("> - ", 4), Some(("> ".to_string(), 2)));
        assert_eq!(enter("> > 1. ", 7), Some(("> > ".to_string(), 4)));
        // In the indentation: a plain line break.
        assert_eq!(enter("  - ", 1), None);
    }

    #[test]
    fn enter_splits_an_item_at_the_cursor() {
        assert_eq!(enter("- foobar", 5), Some(("- foo\n- bar".to_string(), 8)));
        assert_eq!(enter("- foo bar", 5), Some(("- foo\n- bar".to_string(), 8)));
        assert_eq!(
            enter("- [ ] a b", 7),
            Some(("- [ ] a\n- [ ] b".to_string(), 14))
        );
        // At the text's start: an empty item above.
        assert_eq!(enter("- foo", 2), Some(("- \n- foo".to_string(), 5)));
        // In the marker or before it: plain.
        assert_eq!(enter("- foo", 1), None);
        assert_eq!(enter("  - foo", 0), None);
        assert_eq!(enter("- [ ] foo", 4), None);
    }

    #[test]
    fn enter_continues_quotes_and_callouts() {
        assert_eq!(enter_end("> a").as_deref(), Some("> a\n> "));
        assert_eq!(enter_end("> > a").as_deref(), Some("> > a\n> > "));
        assert_eq!(enter_end(">a").as_deref(), Some(">a\n>"));
        assert_eq!(
            enter_end("> [!note] Title").as_deref(),
            Some("> [!note] Title\n> ")
        );
        assert_eq!(enter("> ab", 3), Some(("> a\n> b".to_string(), 6)));
        assert_eq!(enter("> ab", 1), None);
    }

    #[test]
    fn enter_on_an_empty_quote_line_ends_the_quote() {
        assert_eq!(enter("> ", 2), Some((String::new(), 0)));
        assert_eq!(enter(">", 1), Some((String::new(), 0)));
        assert_eq!(enter("> > ", 4), Some((String::new(), 0)));
        assert_eq!(enter("> ", 0), Some((String::new(), 0)));
    }

    /// The lines after Enter through [`on_enter_in`], line breaks split.
    fn enter_in(lines: &[&str], line: usize, col: usize) -> Option<Vec<String>> {
        on_enter_in(lines, line, col).map(|sp| {
            apply(lines, &sp)
                .join("\n")
                .split('\n')
                .map(String::from)
                .collect()
        })
    }

    #[test]
    fn enter_on_an_empty_nested_item_outdents_it() {
        // Ben, 2026-11-29: one level out; only the top level ends the list.
        let l = ["- a", "  - b", "    - "];
        assert_eq!(enter_in(&l, 2, 6).unwrap(), ["- a", "  - b", "  - "]);
        let l = ["- a", "  - "];
        assert_eq!(enter_in(&l, 1, 4).unwrap(), ["- a", "- "]);
        let l = ["- a", "- "];
        assert_eq!(enter_in(&l, 1, 2).unwrap(), ["- a", ""]);
        let l = ["1. a", "   1. "];
        assert_eq!(enter_in(&l, 1, 6).unwrap(), ["1. a", "1. "]);
        let l = ["> - a", ">   - "];
        assert_eq!(enter_in(&l, 1, 6).unwrap(), ["> - a", "> - "]);
        // N4: indented, but with no parent item: top level, so it ends.
        let l = [" - a", " - "];
        assert_eq!(enter_in(&l, 1, 3).unwrap(), [" - a", ""]);
        // Not empty: continues as before, on the line alone.
        let l = ["  - b"];
        assert_eq!(enter_in(&l, 0, 5).unwrap(), ["  - b", "  - "]);
    }

    #[test]
    fn enter_on_an_empty_nested_quote_line_drops_one_level() {
        assert_eq!(enter_in(&["> > "], 0, 4).unwrap(), ["> "]);
        assert_eq!(enter_in(&["> > > "], 0, 6).unwrap(), ["> > "]);
        assert_eq!(enter_in(&[">>"], 0, 2).unwrap(), [">"]);
        assert_eq!(enter_in(&["> "], 0, 2).unwrap(), [""]);
        assert_eq!(enter_in(&["> > a"], 0, 5).unwrap(), ["> > a", "> > "]);
    }

    #[test]
    fn enter_on_other_lines_is_plain() {
        assert_eq!(on_enter("plain text", 5), None);
        assert_eq!(on_enter("", 0), None);
        assert_eq!(on_enter("# Heading", 9), None);
        assert_eq!(on_enter("    code", 8), None);
        assert_eq!(on_enter("-x", 2), None);
    }

    fn apply(lines: &[&str], splices: &[LineSplice]) -> Vec<String> {
        let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        for s in splices.iter().rev() {
            out[s.line].replace_range(s.range.clone(), &s.text);
        }
        out
    }

    #[test]
    fn indent_nests_under_the_item_above() {
        let l = ["- a", "- b"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["- a", "  - b"]);
        // An ordered item that becomes the first at its level starts at 1,
        // or CommonMark reads it as the parent's text.
        let l = ["1. a", "2. b"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["1. a", "   1. b"]);
        let l = ["10. a", "11. b"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["10. a", "    1. b"]);
        let l = ["1. a", "02) b"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["1. a", "   01) b"]);
        // Joining sub-items already there: the number stays.
        let l = ["1. a", "   1. x", "2. b"];
        assert_eq!(
            apply(&l, &indent(&l, 2, 2).unwrap()),
            ["1. a", "   1. x", "   2. b"]
        );
        let l = ["- a", "  - b", "  - c"];
        assert_eq!(
            apply(&l, &indent(&l, 2, 2).unwrap()),
            ["- a", "  - b", "    - c"]
        );
        // A deeper line between: the sibling is still found.
        let l = ["- a", "  - x", "- b"];
        assert_eq!(
            apply(&l, &indent(&l, 2, 2).unwrap()),
            ["- a", "  - x", "  - b"]
        );
    }

    #[test]
    fn indent_follows_tabs_and_falls_back_to_the_marker() {
        let l = ["- a", "\t- b", "- c"];
        assert_eq!(
            apply(&l, &indent(&l, 2, 2).unwrap()),
            ["- a", "\t- b", "\t- c"]
        );
        let l = ["- a", "\t- x", "\t- b"];
        assert_eq!(
            apply(&l, &indent(&l, 2, 2).unwrap()),
            ["- a", "\t- x", "\t\t- b"]
        );
        // The first item has nothing to nest under: taken, no change.
        let l = ["Intro", "1. a"];
        assert_eq!(indent(&l, 1, 1), Some(Vec::new()));
        let l = ["- a", "  - b"];
        assert_eq!(indent(&l, 1, 1), Some(Vec::new()));
    }

    #[test]
    fn indent_takes_sub_items_and_continuations_along() {
        let l = ["- a", "- b", "  - c", "", "    more", "- d"];
        assert_eq!(
            apply(&l, &indent(&l, 1, 1).unwrap()),
            ["- a", "  - b", "    - c", "", "      more", "- d"]
        );
        // A selection over two items, then the last one's sub-item.
        let l = ["- a", "- b", "- c", "  - d", "e"];
        assert_eq!(
            apply(&l, &indent(&l, 1, 2).unwrap()),
            ["- a", "  - b", "  - c", "    - d", "e"]
        );
    }

    #[test]
    fn indent_in_a_quote_goes_after_the_markers() {
        let l = ["> - a", "> - b"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["> - a", ">   - b"]);
    }

    #[test]
    fn indent_and_outdent_leave_other_lines_to_gtk() {
        let l = ["plain", "- a"];
        assert_eq!(indent(&l, 0, 0), None);
        assert_eq!(outdent(&l, 0, 0), None);
    }

    #[test]
    fn outdent_moves_to_the_parent_level() {
        let l = ["- a", "  - b"];
        assert_eq!(apply(&l, &outdent(&l, 1, 1).unwrap()), ["- a", "- b"]);
        let l = ["1. a", "   - b", "     - c"];
        assert_eq!(
            apply(&l, &outdent(&l, 2, 2).unwrap()),
            ["1. a", "   - b", "   - c"]
        );
        let l = ["- a", "\t- b", "\t\t- c"];
        assert_eq!(
            apply(&l, &outdent(&l, 1, 1).unwrap()),
            ["- a", "- b", "\t- c"]
        );
        // No parent above: all the way out.
        let l = ["   - a"];
        assert_eq!(apply(&l, &outdent(&l, 0, 0).unwrap()), ["- a"]);
    }

    #[test]
    fn outdent_renumbers_the_item_that_becomes_a_first_sub_item() {
        let l = ["1. a", "   1. x", "   2. y"];
        assert_eq!(
            apply(&l, &outdent(&l, 1, 1).unwrap()),
            ["1. a", "1. x", "   1. y"]
        );
        // The moved item keeps its own sub-items first: no renumbering.
        let l = ["1. a", "   1. x", "      1. z", "   2. y"];
        assert_eq!(
            apply(&l, &outdent(&l, 1, 1).unwrap()),
            ["1. a", "1. x", "   1. z", "   2. y"]
        );
    }

    #[test]
    fn outdent_of_a_selection_renumbers_the_line_after_it() {
        // N3: x and y move out; z becomes y's first sub-item.
        let l = ["1. a", "   1. x", "   2. y", "   3. z"];
        assert_eq!(
            apply(&l, &outdent(&l, 1, 2).unwrap()),
            ["1. a", "1. x", "2. y", "   1. z"]
        );
    }

    #[test]
    fn outdent_at_the_top_level_changes_nothing() {
        let l = ["- a", "- b"];
        assert_eq!(outdent(&l, 1, 1), Some(Vec::new()));
    }

    #[test]
    fn outdent_takes_sub_items_along() {
        let l = ["- a", "  - b", "    - c", "  - d"];
        assert_eq!(
            apply(&l, &outdent(&l, 1, 1).unwrap()),
            ["- a", "- b", "  - c", "  - d"]
        );
        let l = ["> - a", ">   - b"];
        assert_eq!(apply(&l, &outdent(&l, 1, 1).unwrap()), ["> - a", "> - b"]);
    }

    /// The line after `wrap`, and its selection as text with `|` marks.
    fn fmt(line: &str, sel: Range<usize>, m: Marker) -> String {
        let w = wrap(line, sel, m);
        let mut s = line.to_string();
        for sp in w.splices.iter().rev() {
            s.replace_range(sp.range.clone(), &sp.text);
        }
        let (a, b) = (w.selection.start, w.selection.end);
        if a == b {
            format!("{}|{}", &s[..a], &s[a..])
        } else {
            format!("{}|{}|{}", &s[..a], &s[a..b], &s[b..])
        }
    }

    #[test]
    fn wrap_wraps_a_selection_and_keeps_it_selected() {
        assert_eq!(fmt("a word b", 2..6, Marker::Bold), "a **|word|** b");
        assert_eq!(fmt("a word b", 2..6, Marker::Italic), "a *|word|* b");
        assert_eq!(fmt("a word b", 2..6, Marker::Strike), "a ~~|word|~~ b");
        assert_eq!(fmt("a word b", 2..6, Marker::Highlight), "a ==|word|== b");
        assert_eq!(fmt("a word b", 2..6, Marker::Code), "a `|word|` b");
    }

    #[test]
    fn wrap_inserts_markers_around_the_cursor() {
        assert_eq!(fmt("ab", 1..1, Marker::Bold), "a**|**b");
        assert_eq!(fmt("ab", 1..1, Marker::Italic), "a*|*b");
        assert_eq!(fmt("ab", 1..1, Marker::Strike), "a~~|~~b");
        assert_eq!(fmt("ab", 1..1, Marker::Highlight), "a==|==b");
        assert_eq!(fmt("ab", 1..1, Marker::Code), "a`|`b");
        assert_eq!(fmt("", 0..0, Marker::Bold), "**|**");
    }

    #[test]
    fn ctrl_k_makes_a_markdown_link() {
        assert_eq!(fmt("see docs now", 4..8, Marker::Link), "see [docs](|) now");
        assert_eq!(fmt("see ", 4..4, Marker::Link), "see [|]()");
        // Never unwraps.
        assert_eq!(fmt("[docs]()", 1..5, Marker::Link), "[[docs](|)]()");
    }

    #[test]
    fn wrap_keeps_spaces_outside_the_markers() {
        assert_eq!(fmt("a word b", 1..7, Marker::Bold), "a **|word|** b");
        // Only spaces selected: the markers go at its end.
        assert_eq!(fmt("a  b", 1..3, Marker::Bold), "a  **|**b");
        assert_eq!(fmt("a word b", 1..7, Marker::Link), "a [word](|) b");
    }

    #[test]
    fn wrap_toggles_markers_off() {
        // Just outside the selection (selecting rendered text).
        assert_eq!(fmt("a **word** b", 4..8, Marker::Bold), "a |word| b");
        assert_eq!(fmt("a *word* b", 3..7, Marker::Italic), "a |word| b");
        assert_eq!(fmt("a ~~word~~ b", 4..8, Marker::Strike), "a |word| b");
        assert_eq!(fmt("a ==word== b", 4..8, Marker::Highlight), "a |word| b");
        assert_eq!(fmt("a `word` b", 3..7, Marker::Code), "a |word| b");
        assert_eq!(fmt("a __word__ b", 4..8, Marker::Bold), "a |word| b");
        assert_eq!(fmt("a _word_ b", 3..7, Marker::Italic), "a |word| b");
        // The markers selected too.
        assert_eq!(fmt("a **word** b", 2..10, Marker::Bold), "a |word| b");
        assert_eq!(fmt("a ==word== b", 2..10, Marker::Highlight), "a |word| b");
        assert_eq!(fmt("a `word` b", 2..8, Marker::Code), "a |word| b");
        // An empty pair around the cursor: the key pressed twice.
        assert_eq!(fmt("a****b", 3..3, Marker::Bold), "a|b");
        assert_eq!(fmt("a**b", 2..2, Marker::Italic), "a|b");
        assert_eq!(fmt("a``b", 2..2, Marker::Code), "a|b");
        assert_eq!(fmt("a~~~~b", 3..3, Marker::Strike), "a|b");
    }

    #[test]
    fn wrap_tells_bold_from_italic() {
        // Italic inside bold, bold inside italic, and both at once.
        assert_eq!(fmt("**word**", 2..6, Marker::Italic), "***|word|***");
        assert_eq!(fmt("*word*", 1..5, Marker::Bold), "***|word|***");
        assert_eq!(fmt("***word***", 3..7, Marker::Bold), "*|word|*");
        assert_eq!(fmt("***word***", 3..7, Marker::Italic), "**|word|**");
        assert_eq!(fmt("**word**", 0..8, Marker::Italic), "*|**word**|*");
    }

    #[test]
    fn wrap_at_a_cursor_inserts_open_and_close_separately() {
        // One insert would join the typed word's undo step in GTK.
        let w = wrap("ab", 1..1, Marker::Bold);
        assert_eq!(
            w.splices,
            [Splice::new(1..1, "**"), Splice::new(1..1, "**")]
        );
        let w = wrap("ab", 1..1, Marker::Link);
        assert_eq!(
            w.splices,
            [Splice::new(1..1, "["), Splice::new(1..1, "]()")]
        );
    }

    #[test]
    fn wrap_does_not_unwrap_what_isnt_a_span() {
        // `_` inside a word isn't emphasis.
        assert_eq!(fmt("my_var_name", 3..6, Marker::Italic), "my_*|var|*_name");
        // A selection from one span into the next.
        assert_eq!(
            fmt("**a** and **b**", 2..13, Marker::Bold),
            "****|a** and **b|****"
        );
        // A cursor between two code spans: those backticks close and open.
        assert_eq!(fmt("`a``b`", 3..3, Marker::Code), "`a``|``b`");
        assert_eq!(fmt("`a`b`c`", 3..4, Marker::Code), "`a``|b|``c`");
        assert_eq!(
            fmt("~~a~~b~~c~~", 5..6, Marker::Strike),
            "~~a~~~~|b|~~~~c~~"
        );
        // Still unwrapped: a real span.
        assert_eq!(fmt("x _word_ y", 3..7, Marker::Italic), "x |word| y");
    }

    #[test]
    fn wrap_unwraps_on_a_star_bullet_line() {
        // N1: the bullet `*` isn't counted as an emphasis run.
        assert_eq!(
            fmt("* hello **world**", 10..15, Marker::Bold),
            "* hello |world|"
        );
        assert_eq!(fmt("* x *y*", 5..6, Marker::Italic), "* x |y|");
        assert_eq!(fmt("> * a `b`", 7..8, Marker::Code), "> * a |b|");
    }

    #[test]
    fn wrap_code_uses_a_longer_fence_around_backticks() {
        assert_eq!(fmt("a`b", 0..3, Marker::Code), "``|a`b|``");
        assert_eq!(fmt("`x`", 0..3, Marker::Code), "|x|");
        assert_eq!(fmt("x `a` y", 2..5, Marker::Code), "x |a| y");
        assert_eq!(fmt("``a``", 0..5, Marker::Code), "|a|");
        assert_eq!(fmt("`` `a ``", 0..8, Marker::Code), "|`a|");
        let w = wrap("`a", 0..2, Marker::Code);
        assert_eq!(w.splices[0].text, "`` ");
        assert_eq!(w.splices[1].text, " ``");
    }

    #[test]
    fn wrap_works_on_multibyte_text() {
        assert_eq!(fmt("é café ü", 3..8, Marker::Bold), "é **|café|** ü");
    }

    #[test]
    fn urls() {
        for u in [
            "https://example.com",
            "http://x.org/a?b=c#d",
            "HTTPS://EXAMPLE.COM",
            "ftp://files.example.com/a",
            "mailto:ben@example.com",
            "https://en.wikipedia.org/wiki/Rust_(programming_language)",
        ] {
            assert!(is_url(u), "{u}");
        }
        for u in [
            "",
            "https://",
            "example.com",
            "www.example.com",
            "https://a b",
            "see https://x.org",
            "mailto:",
            "mailto:@x",
            "javascript:alert(1)",
            "https://x.org/<b>",
            "file:///etc/passwd",
        ] {
            assert!(!is_url(u), "{u}");
        }
    }

    #[test]
    fn a_url_pasted_over_text_makes_a_link() {
        assert_eq!(
            paste_link("docs", "https://example.com").as_deref(),
            Some("[docs](https://example.com)")
        );
        assert_eq!(
            paste_link("docs", "  https://example.com\n").as_deref(),
            Some("[docs](https://example.com)")
        );
        assert_eq!(
            paste_link(" docs ", "https://x.org").as_deref(),
            Some(" [docs](https://x.org) ")
        );
        assert_eq!(
            paste_link("Rust", "https://en.wikipedia.org/wiki/Rust_(lang)").as_deref(),
            Some("[Rust](https://en.wikipedia.org/wiki/Rust_(lang))")
        );
        assert_eq!(
            paste_link("odd", "https://x.org/a)b").as_deref(),
            Some("[odd](<https://x.org/a)b>)")
        );
    }

    #[test]
    fn other_pastes_are_verbatim() {
        assert_eq!(paste_link("", "https://x.org"), None);
        assert_eq!(paste_link("   ", "https://x.org"), None);
        assert_eq!(paste_link("docs", "plain words"), None);
        assert_eq!(paste_link("two\nlines", "https://x.org"), None);
        assert_eq!(paste_link("https://old.org", "https://x.org"), None);
        assert_eq!(paste_link("docs", "https://x.org and more"), None);
        // Brackets that would break the link.
        assert_eq!(paste_link("see [x", "https://x.org"), None);
        assert_eq!(paste_link("a] b", "https://x.org"), None);
        assert_eq!(paste_link("end\\", "https://x.org"), None);
        assert_eq!(
            paste_link("a [b] c", "https://x.org").as_deref(),
            Some("[a [b] c](https://x.org)")
        );
    }
}
```

In `crates/burrow-core/src/lib.rs`, add `pub mod edit;` after `pub mod doc;`.

Run `cargo test -q -p burrow-core --lib edit::tests`. Expect every `edit::tests` test to pass.

- [ ] **Step 2: An empty nested item is a list item (Ben, 2026-11-29)**

In `crates/burrow-core/src/markdown/parse.rs`:

```diff
@@ -261,6 +261,15 @@ fn visit<'a>(
             if last <= first {
                 return;
             }
+            // Ben, 2026-11-29: a lone `-` under a list item's text is an
+            // empty nested item, not an underline.
+            if h.level == 2
+                && let Some(col) = item_content_col(node, src)
+                && lone_marker(src, last, col).is_some()
+            {
+                empty_items(node, src, m, parent, first + 1, last, col);
+                return;
+            }
             let text_end = Pos::new(last - 1, src.len(last - 1));
             let start = Pos::new(first, tail(src, first, r.start.col).0 as i32);
             m.styles
@@ -637,6 +646,14 @@ fn visit<'a>(
                 });
             }
         }
+        NodeValue::Paragraph => {
+            // Ben, 2026-11-29: a lone marker line that CommonMark folds into
+            // a list item's text (an empty item can't interrupt a paragraph)
+            // is an empty nested item.
+            if let Some(col) = item_content_col(node, src) {
+                empty_items(node, src, m, parent, r.start.line + 1, r.end.line, col);
+            }
+        }
         NodeValue::ThematicBreak => {
             let l = r.start.line;
             m.decos.push(Deco::Rule { line: l });
@@ -690,6 +707,88 @@ fn tail<'a>(src: &Src<'a>, l: i32, col: i32) -> (usize, &'a str) {
     (from, &line[from..])
 }
 
+/// The display column after `s` (a line's start): a tab moves to the next
+/// multiple of four, as CommonMark counts indentation.
+fn columns(s: &str) -> i32 {
+    s.chars().fold(0, |col, c| match c {
+        '\t' => col + 4 - col % 4,
+        _ => col + 1,
+    })
+}
+
+/// For a block directly inside a list item: the item's content column (the
+/// column after its marker and the spaces after that, tabs expanded), on
+/// the item's line.
+fn item_content_col<'a>(node: &'a AstNode<'a>, src: &Src) -> Option<i32> {
+    let item = node.parent()?;
+    let d = item.data.borrow();
+    if !matches!(d.value, NodeValue::Item(_) | NodeValue::TaskItem(_)) {
+        return None;
+    }
+    let r = src.range(d.sourcepos);
+    let end = (r.start.col + marker_width(src, r.start.line, r.start.col)) as usize;
+    let line = src.line(r.start.line);
+    Some(columns(&line[..end.min(line.len())]))
+}
+
+/// Line `l` holds only a list marker (`-`, `*`, `+`, or one to nine digits
+/// and `.` or `)`; then nothing but spaces), at display column `min_col` or
+/// later (tabs expanded), after nothing but spaces, tabs and quote markers.
+/// Returns the marker's byte column and whether it is a bullet.
+fn lone_marker(src: &Src, l: i32, min_col: i32) -> Option<(i32, bool)> {
+    let line = src.line(l);
+    let lead = line
+        .bytes()
+        .take_while(|b| matches!(b, b' ' | b'\t' | b'>'))
+        .count();
+    let rest = line[lead..].trim_end_matches([' ', '\t']);
+    if columns(&line[..lead]) < min_col || rest.is_empty() {
+        return None;
+    }
+    let bullet = matches!(rest, "-" | "*" | "+");
+    let digits = rest.len() - 1;
+    let ordered = (1..=9).contains(&digits)
+        && rest[..digits].bytes().all(|b| b.is_ascii_digit())
+        && rest.ends_with(['.', ')']);
+    (bullet || ordered).then_some((lead as i32, bullet))
+}
+
+/// Ben's ruling of 2026-11-29 (spec §20): lines `first..=last` that are a
+/// lone list marker indented to the enclosing item's content column `col`
+/// show as empty nested list items (marker style, bullet, element), where
+/// CommonMark reads a setext underline or paragraph text. Display only:
+/// the text is unchanged.
+fn empty_items<'a>(
+    node: &'a AstNode<'a>,
+    src: &Src,
+    m: &mut Model,
+    parent: Option<usize>,
+    first: i32,
+    last: i32,
+    col: i32,
+) {
+    for l in first..=last {
+        let Some((at, bullet)) = lone_marker(src, l, col) else {
+            continue;
+        };
+        if bullet {
+            let mark = Range::new(Pos::new(l, at), Pos::new(l, at + 1));
+            m.styles.push((Style::ListMarker, mark));
+            m.decos.push(Deco::Bullet {
+                at: mark.start,
+                depth: list_depth(node).saturating_add(1),
+            });
+            let _ = element(src, m, parent, ElementKind::ListItem, mark, vec![mark]);
+        } else {
+            let end = at + marker_width(src, l, at);
+            m.styles.push((
+                Style::ListMarker,
+                Range::new(Pos::new(l, at), Pos::new(l, end)),
+            ));
+        }
+    }
+}
+
 /// Width of a list marker plus the spaces after it, starting at `col`.
 fn marker_width(src: &Src, line: i32, col: i32) -> i32 {
     let rest = &src.line(line)[(col as usize).min(src.len(line) as usize)..];
```

Append to `crates/burrow-core/tests/markdown.rs`:

```diff
@@ -1043,3 +1043,89 @@ fn is_code_block_covers_empty_blocks_too() {
         lang: "sh".into()
     }));
 }
+
+/// Where the list markers start, by line.
+fn list_markers(m: &Model) -> Vec<Pos> {
+    m.styles
+        .iter()
+        .filter(|(s, _)| *s == Style::ListMarker)
+        .map(|(_, r)| r.start)
+        .collect()
+}
+
+fn has_heading(m: &Model) -> bool {
+    m.elements.iter().any(|e| e.kind == ElementKind::Heading)
+}
+
+#[test]
+fn an_empty_nested_item_is_a_list_item_not_a_setext_underline() {
+    // Ben, 2026-11-29 (spec §20): Enter then Tab under `- a` gives `  - `,
+    // which CommonMark reads as an underline making `a` a heading.
+    for s in ["- a\n  - \n", "- a\n  -\n", "- a\n  -   \n"] {
+        let m = parse(s);
+        assert!(!has_heading(&m), "{s:?}");
+        assert_eq!(list_markers(&m), [Pos::new(0, 0), Pos::new(1, 2)], "{s:?}");
+        let bullets: Vec<(Pos, u8)> = m
+            .decos
+            .iter()
+            .filter_map(|d| match d {
+                Deco::Bullet { at, depth } => Some((*at, *depth)),
+                _ => None,
+            })
+            .collect();
+        assert_eq!(bullets, [(Pos::new(0, 0), 0), (Pos::new(1, 2), 1)], "{s:?}");
+        let items = m
+            .elements
+            .iter()
+            .filter(|e| e.kind == ElementKind::ListItem)
+            .count();
+        assert_eq!(items, 2, "{s:?}");
+    }
+    // Deeper: under a nested item.
+    let m = parse("- a\n  - b\n    - \n");
+    assert!(!has_heading(&m));
+    assert_eq!(
+        list_markers(&m),
+        [Pos::new(0, 0), Pos::new(1, 2), Pos::new(2, 4)]
+    );
+}
+
+#[test]
+fn an_empty_nested_item_folded_into_the_text_is_a_list_item() {
+    // An empty item can't interrupt a paragraph, so CommonMark reads these
+    // as the parent item's text.
+    let m = parse("- a\n  * \n");
+    assert_eq!(list_markers(&m), [Pos::new(0, 0), Pos::new(1, 2)]);
+    let m = parse("1. a\n   1. \n");
+    assert_eq!(list_markers(&m), [Pos::new(0, 0), Pos::new(1, 3)]);
+    let m = parse("- [ ] a\n  - \n");
+    assert!(!has_heading(&m));
+    assert!(list_markers(&m).contains(&Pos::new(1, 2)));
+    let m = parse("> - a\n>   - \n");
+    assert!(!has_heading(&m));
+    assert!(list_markers(&m).contains(&Pos::new(1, 4)));
+}
+
+#[test]
+fn setext_headings_outside_lists_are_unchanged() {
+    for s in ["a\n---\n", "a\n-\n", "a\n- \n", "> a\n> -\n"] {
+        let m = parse(s);
+        assert!(has_heading(&m), "{s:?}");
+        assert!(list_markers(&m).is_empty(), "{s:?}");
+    }
+    // In a list item, a longer underline is still an underline, and text
+    // after a marker is text.
+    assert!(has_heading(&parse("- a\n  ---\n")));
+    let m = parse("- a\n  -x\n");
+    assert_eq!(list_markers(&m), [Pos::new(0, 0)]);
+}
+
+#[test]
+fn an_empty_nested_item_in_a_tab_indented_list_is_a_list_item() {
+    // N2: a tab reaches the item's text column (columns, not bytes).
+    for s in ["- a\n\t-\n", "- a\n\t- \n", "1. a\n\t1.\n"] {
+        let m = parse(s);
+        assert!(!has_heading(&m), "{s:?}");
+        assert_eq!(list_markers(&m), [Pos::new(0, 0), Pos::new(1, 1)], "{s:?}");
+    }
+}
```

Run `cargo test -q -p burrow-core --test markdown`. Expect every test to pass. The real setext headings (`a` / `---`, `a` / `-`, `a` / `- `, `> a` / `> -`, and `- a` / `  ---`) still parse as headings.

- [ ] **Step 3: Open the helpers' doors in `attach.rs` and `complete.rs`**

`crates/burrow/src/editor/attach.rs`:

```diff
@@ -7,7 +7,7 @@
 //!   `LiveView::pos_at` (§6.1 G2), never `get_iter_at_location`.
 //! - **Paste:** Ctrl+V of file URIs acts as a drop at the cursor; image data
 //!   with no text beside it is saved as `Pasted image YYYYMMDDHHMMSS.png`.
-//!   Plain text pastes as before.
+//!   Text pastes as text (`writing`: a URL over a selection makes a link).
 //! - **Placement (§20):** images go on lines of their own (ED-11); links
 //!   to other files are inline Markdown and go in at the point, like typed
 //!   text. A dropped URI that isn't a local file goes in as text.
@@ -84,9 +84,9 @@ impl Pending {
 }
 
 /// Where the links go: the drop point, or the paste's selection (replaced).
-struct Spot {
-    start: gtk::TextMark,
-    end: gtk::TextMark,
+pub(super) struct Spot {
+    pub(super) start: gtk::TextMark,
+    pub(super) end: gtk::TextMark,
 }
 
 /// The name a file is called in messages.
@@ -134,7 +134,7 @@ impl LiveEditor {
 }
 
 impl Inner {
-    fn weak(&self) -> Weak<Inner> {
+    pub(super) fn weak(&self) -> Weak<Inner> {
         self.me.borrow().clone()
     }
 
@@ -160,7 +160,7 @@ impl Inner {
     }
 
     /// The cursor, or with `selection` the selection a paste replaces.
-    fn cursor_spot(&self, selection: bool) -> Spot {
+    pub(super) fn cursor_spot(&self, selection: bool) -> Spot {
         let b = &self.buffer;
         let (s, e) = match b.selection_bounds() {
             Some((s, e)) if selection => (s, e),
@@ -175,7 +175,7 @@ impl Inner {
         }
     }
 
-    fn drop_spot(&self, spot: &Spot) {
+    pub(super) fn drop_spot(&self, spot: &Spot) {
         self.buffer.delete_mark(&spot.start);
         self.buffer.delete_mark(&spot.end);
     }
@@ -211,8 +211,9 @@ impl Inner {
 
         let w = Rc::downgrade(self);
         self.view.connect_paste_clipboard(move |v| {
+            // ED-17: then a URL over selected text makes a link.
             if let Some(i) = w.upgrade()
-                && i.paste_attachment()
+                && (i.paste_attachment() || i.paste_over_selection())
             {
                 v.stop_signal_emission_by_name("paste-clipboard");
             }
@@ -246,12 +247,10 @@ impl Inner {
                     .map(|l| l.files())
                     .unwrap_or_default();
                 // URIs that aren't local files (a web address copied as a
-                // URI list): paste the text as GTK would have.
+                // URI list): paste the text, so a URL over selected text
+                // makes a link here too (ED-17).
                 if files.is_empty() || files.iter().any(|f| f.path().is_none()) {
-                    i.drop_spot(&spot);
-                    // Task 4: route this through its paste function, so a URL
-                    // over a selection and the line-ending rule apply here too.
-                    i.buffer.paste_clipboard(&cb, None, i.view.is_editable());
+                    i.paste_text_at(cb, spot);
                     return;
                 }
                 i.attach_files_at(&files, spot);
```

`crates/burrow/src/editor/complete.rs`:

```diff
@@ -587,6 +587,11 @@ impl Completion {
         self.shown.borrow_mut().key = None;
     }
 
+    /// An input method is composing: its keys are its own (ED-16, ED-17).
+    pub(super) fn composing(&self) -> bool {
+        self.preedit.get()
+    }
+
     /// The popover is on screen.
     fn is_open(&self) -> bool {
         self.popover.is_visible()
@@ -1143,7 +1148,7 @@ impl Inner {
 
     /// Is `p` inside inline code or a code block? (ED-16: no auto-brackets
     /// there.)
-    fn in_code(&self, p: Pos) -> bool {
+    pub(super) fn in_code(&self, p: Pos) -> bool {
         self.reparse_if_stale();
         self.state
             .borrow()
```

- [ ] **Step 4: The editor's writing keys and paste**

Create `crates/burrow/src/editor/writing.rs` with exactly:

```rust
//! Writing helpers (spec ED-17, §20 "Decided while planning milestone 7"):
//! the editor's side. The rules are `burrow_core::edit`.
//!
//! - **Keys** come from the editor's capture-phase key controller, after
//!   the link popup (ED-16) has had them, so they reach Burrow before
//!   GtkTextView's and GtkSourceView's own handling (§14's binding audit):
//!   Enter continues a list or quote, Tab and Shift+Tab indent and outdent
//!   list items, and Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K, Ctrl+Shift+X (over
//!   GtkSourceView's `change-number`) and Ctrl+Shift+H format. A key a
//!   helper doesn't use goes on to GTK unchanged: Shift+Enter is a plain
//!   line break, Ctrl+Shift+Tab still moves to the note header (§20), Tab
//!   off a list inserts a tab. Tables' keys go to `table_key` first, the
//!   seam for ED-14. An empty nested item's Enter outdents it (§20).
//! - **Paste:** a URL pasted over text selected on one line makes
//!   `[text](url)`; other text goes in as it is (its line breaks become the
//!   note's, FILE-01).
//! - Every helper's edit is one undo step, and only touches the text it is
//!   about (FILE-03).

use super::attach::Spot;
use super::{Inner, LiveEditor, to_pos};
use burrow_core::edit::{self, LineSplice, Marker, Splice};
use burrow_core::markdown::{ElementKind, Pos, Style};
use relm4::gtk::{self, gdk, glib, prelude::*};

/// How many lines around the cursor Tab and Shift+Tab look at to find the
/// item above and the sub-items below (a list longer than this still
/// indents; only the search is bounded).
const LIST_WINDOW: i32 = 400;

/// What the parser says about a line (ED-17: the text alone can't tell a
/// list item from a `- - -` rule or a line in a code block).
#[derive(Default)]
struct LineKind {
    /// In a code block or the front matter: Enter and Tab are plain.
    plain: bool,
    /// In a table (ED-14).
    table: bool,
    /// In a quote or callout.
    quote: bool,
    /// The columns where list items' markers start (bullets, numbers and
    /// tasks).
    markers: Vec<i32>,
}

impl Inner {
    /// The text of line `line`, without its line break.
    fn line_text(&self, line: i32) -> String {
        let start = self.iter(Pos::new(line, 0));
        if start.line() != line {
            return String::new();
        }
        let mut end = start;
        if !end.ends_line() {
            end.forward_to_line_end();
        }
        self.buffer.text(&start, &end, true).to_string()
    }

    /// What the model says about `line`. Re-parses first if an edit is
    /// waiting for one, so the model is the text's (docs/editor-notes.md).
    fn line_kind(&self, line: i32) -> LineKind {
        self.reparse_if_stale();
        let st = self.state.borrow();
        let m = &st.model;
        let mut k = LineKind::default();
        if let Some(fm) = m.front_matter {
            k.plain |= fm.start.line <= line
                && (line < fm.end.line || (line == fm.end.line && fm.end.col > 0));
        }
        for si in st.index.styles(m, line, line) {
            let (style, r) = &m.styles[si];
            match style {
                Style::CodeBlock => k.plain = true,
                Style::Quote | Style::Callout(_) => k.quote = true,
                Style::ListMarker if r.start.line == line => k.markers.push(r.start.col),
                _ => {}
            }
        }
        for ei in st.index.elements(m, line, line) {
            let el = &m.elements[ei];
            if el.range.start.line > line || el.range.end.line < line {
                continue;
            }
            match el.kind {
                k2 if k2.is_code_block() => k.plain = true,
                ElementKind::Table => k.table = true,
                // A task item's marker is its element's start (no
                // `ListMarker` style).
                ElementKind::Task if el.range.start.line == line => {
                    k.markers.push(el.range.start.col)
                }
                _ => {}
            }
        }
        k
    }

    /// ED-17's keys, from the editor's capture-phase key controller (`code`
    /// is the event's hardware keycode, 0 if unknown). True: the key was
    /// taken.
    pub(super) fn writing_key(&self, key: gdk::Key, code: u32, mods: gdk::ModifierType) -> bool {
        use gdk::Key;
        use gdk::ModifierType as M;
        let mods = mods & gtk::accelerator_get_default_mod_mask();
        // An input method's composition owns its keys until it commits.
        if !self.view.is_editable() || self.complete.composing() {
            return false;
        }
        // Tables (ED-14) take their keys first, ahead of the lists.
        if let Some(taken) = self.table_key(key, mods) {
            return taken;
        }
        let latin = self.latin_key(key, code);
        let format = if mods == M::CONTROL_MASK {
            match latin.to_lower() {
                Key::b => Some(Marker::Bold),
                Key::i => Some(Marker::Italic),
                Key::e => Some(Marker::Code),
                Key::k => Some(Marker::Link),
                _ => None,
            }
        } else if mods == M::CONTROL_MASK | M::SHIFT_MASK {
            match latin.to_lower() {
                Key::x => Some(Marker::Strike),
                Key::h => Some(Marker::Highlight),
                _ => None,
            }
        } else {
            None
        };
        if let Some(m) = format {
            self.format(m);
            // Taken even when nothing changes (a selection over several
            // lines): Ctrl+Shift+X would otherwise reach GtkSourceView's
            // `change-number`, which edits the text.
            return true;
        }
        let enter = matches!(key, Key::Return | Key::KP_Enter | Key::ISO_Enter) && mods.is_empty();
        let tab = matches!(key, Key::Tab | Key::KP_Tab | Key::ISO_Left_Tab)
            && (mods.is_empty() || mods == M::SHIFT_MASK);
        let back = key == Key::ISO_Left_Tab || mods == M::SHIFT_MASK;
        if enter {
            self.continue_block()
        } else if tab {
            self.indent_items(back)
        } else {
            false
        }
    }

    /// Enter (ED-17, §20): continue the list item or quote on the cursor's
    /// line, or end it when it's empty. False: a plain line break.
    fn continue_block(&self) -> bool {
        let b = &self.buffer;
        if b.has_selection() {
            return false;
        }
        let cur = b.iter_at_mark(&b.get_insert());
        let line = cur.line();
        let text = self.line_text(line);
        let col = cur.line_index() as usize;
        // The text alone first: a plain line costs nothing more.
        let Some(e) = edit::on_enter(&text, col) else {
            return false;
        };
        let kind = self.line_kind(line);
        if kind.plain || kind.table {
            return false;
        }
        let p = edit::prefix(&text);
        let ours = match p.item {
            Some(it) => kind.markers.contains(&(it.marker as i32)),
            None => kind.quote,
        };
        if !ours {
            return false;
        }
        // Ben, 2026-11-29: an empty nested item outdents one level, and an
        // empty `>` line in a nested quote drops one `>`. The item's case
        // needs the lines above, for its parent.
        let nested_empty = match p.item {
            Some(it) => text[it.content..].trim().is_empty() && it.marker > p.quote,
            None => p.depth > 1 && text[p.quote..].trim().is_empty(),
        };
        if !nested_empty {
            self.splice_line(line, &e);
            return true;
        }
        let (lo, owned) = self.lines_around(line, line);
        let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
        match edit::on_enter_in(&lines, (line - lo) as usize, col) {
            Some(splices) => {
                self.splice_lines(lo, &splices);
                true
            }
            None => false,
        }
    }

    /// The lines `first - LIST_WINDOW ..= last + LIST_WINDOW` (clamped to
    /// the note), and the first one's number.
    fn lines_around(&self, first: i32, last: i32) -> (i32, Vec<String>) {
        let lo = (first - LIST_WINDOW).max(0);
        let hi = (last + LIST_WINDOW).min(self.buffer.line_count() - 1);
        (lo, (lo..=hi).map(|l| self.line_text(l)).collect())
    }

    /// The seam for Task 2's table keys (ED-14, §14), called first for
    /// every key. `Some(taken)`: the key is the table's (Tab, Shift+Tab,
    /// Enter, Ctrl+Shift+Enter or Esc on a table line), and the list keys
    /// don't see it; `None`: not a table key. Until ED-14's helpers are
    /// built, a table's keys go on to GTK (`Some(false)`). A line without a
    /// `|` isn't a table's, so other lines don't re-parse here.
    fn table_key(&self, key: gdk::Key, _mods: gdk::ModifierType) -> Option<bool> {
        use gdk::Key;
        if !matches!(
            key,
            Key::Tab
                | Key::KP_Tab
                | Key::ISO_Left_Tab
                | Key::Return
                | Key::KP_Enter
                | Key::ISO_Enter
                | Key::Escape
        ) {
            return None;
        }
        let b = &self.buffer;
        let line = b.iter_at_mark(&b.get_insert()).line();
        if !self.line_text(line).contains('|') {
            return None;
        }
        self.line_kind(line).table.then_some(false)
    }

    /// The key a formatting shortcut means: on a layout whose letters
    /// aren't Latin (Cyrillic, Greek…), the key in the same place on the
    /// first layout, as GTK's own accelerators fall back to (ED-17).
    fn latin_key(&self, key: gdk::Key, code: u32) -> gdk::Key {
        if code == 0 || key.to_unicode().is_none_or(|c| c.is_ascii()) {
            return key;
        }
        self.view
            .display()
            .translate_key(code, gdk::ModifierType::empty(), 0)
            .map_or(key, |(k, ..)| k)
    }

    /// Replace `e.range` of `line` with `e.text` as one undo step, the
    /// cursor after it.
    fn splice_line(&self, line: i32, e: &Splice) {
        let b = &self.buffer;
        b.begin_user_action();
        let mut s = self.iter(Pos::new(line, e.range.start as i32));
        let mut end = self.iter(Pos::new(line, e.range.end as i32));
        if s != end {
            b.delete(&mut s, &mut end);
        }
        // A mark, because the line-ending handler re-inserts converted
        // text (FILE-01).
        let after = b.create_mark(None, &s, false);
        b.insert(&mut s, &e.text);
        b.place_cursor(&b.iter_at_mark(&after));
        b.delete_mark(&after);
        b.end_user_action();
        self.view.scroll_mark_onscreen(&b.get_insert());
    }

    /// Tab and Shift+Tab (ED-17, §20 "Decided at milestone 2's
    /// checklist"): indent or outdent the list items on the cursor's or the
    /// selection's lines. False: not a list item, so GTK's own Tab (a tab
    /// character) or Shift+Tab (unindent) runs.
    fn indent_items(&self, back: bool) -> bool {
        let b = &self.buffer;
        let (s, e) = b.selection_bounds().unwrap_or_else(|| {
            let i = b.iter_at_mark(&b.get_insert());
            (i, i)
        });
        let first = s.line();
        // A selection that ends at the start of a line (a triple click)
        // doesn't take that line.
        let last = if e.line() > first && e.line_index() == 0 {
            e.line() - 1
        } else {
            e.line()
        };
        let kind = self.line_kind(first);
        if kind.plain || kind.table {
            return false;
        }
        let text = self.line_text(first);
        match edit::prefix(&text).item {
            Some(it) if kind.markers.contains(&(it.marker as i32)) => {}
            _ => return false,
        }
        let (lo, owned) = self.lines_around(first, last);
        let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
        let (f, l) = ((first - lo) as usize, (last - lo) as usize);
        let splices = if back {
            edit::outdent(&lines, f, l)
        } else {
            edit::indent(&lines, f, l)
        };
        let Some(splices) = splices else {
            return false;
        };
        self.splice_lines(lo, &splices);
        true
    }

    /// Apply `splices` (lines counted from `base`) as one undo step. The
    /// cursor and selection move with the text they are in.
    fn splice_lines(&self, base: i32, splices: &[LineSplice]) {
        if splices.is_empty() {
            return;
        }
        let b = &self.buffer;
        b.begin_user_action();
        for sp in splices.iter().rev() {
            let line = base + sp.line as i32;
            let mut s = self.iter(Pos::new(line, sp.range.start as i32));
            let mut e = self.iter(Pos::new(line, sp.range.end as i32));
            if s != e {
                b.delete(&mut s, &mut e);
            }
            if !sp.text.is_empty() {
                b.insert(&mut s, &sp.text);
            }
        }
        b.end_user_action();
    }

    /// A formatting key (ED-17, §20): wrap the selection, or insert the
    /// markers at the cursor, or take them off again, as one undo step. A
    /// selection over several lines is left alone.
    fn format(&self, marker: Marker) {
        let b = &self.buffer;
        let (s, mut e) = b.selection_bounds().unwrap_or_else(|| {
            let i = b.iter_at_mark(&b.get_insert());
            (i, i)
        });
        // A triple-click selection ends at the next line's start.
        if e.line() == s.line() + 1 && e.line_index() == 0 {
            e = s;
            if !e.ends_line() {
                e.forward_to_line_end();
            }
        }
        if s.line() != e.line() {
            return;
        }
        let line = s.line();
        let text = self.line_text(line);
        let sel = s.line_index() as usize..e.line_index() as usize;
        let w = edit::wrap(&text, sel, marker);
        b.begin_user_action();
        for sp in w.splices.iter().rev() {
            let mut a = self.iter(Pos::new(line, sp.range.start as i32));
            let mut z = self.iter(Pos::new(line, sp.range.end as i32));
            if a != z {
                b.delete(&mut a, &mut z);
            }
            if !sp.text.is_empty() {
                b.insert(&mut a, &sp.text);
            }
        }
        b.select_range(
            &self.iter(Pos::new(line, w.selection.end as i32)),
            &self.iter(Pos::new(line, w.selection.start as i32)),
        );
        b.end_user_action();
        self.view.scroll_mark_onscreen(&b.get_insert());
    }

    /// Ctrl+V over text selected on one line (ED-17): read the clipboard's
    /// text, and make a link if it is a URL. False: GTK's paste (no
    /// selection, a selection over several lines, or no text offered).
    pub(super) fn paste_over_selection(&self) -> bool {
        if !self.view.is_editable() {
            return false;
        }
        let b = &self.buffer;
        let Some((s, e)) = b.selection_bounds() else {
            return false;
        };
        if s.line() != e.line() {
            return false;
        }
        let cb = self.view.clipboard();
        let formats = cb.formats();
        let text = formats.contains_type(glib::Type::STRING)
            || formats.contain_mime_type("text/plain")
            || formats.contain_mime_type("text/plain;charset=utf-8");
        if !text {
            return false;
        }
        let spot = self.cursor_spot(true);
        self.paste_text_at(cb, spot);
        true
    }

    /// Paste the clipboard's text at `spot` (replacing what it covers), as
    /// GTK would, except that a URL over selected text makes
    /// `[text](url)` (ED-17). Outside code only: in code a link is text.
    pub(super) fn paste_text_at(&self, cb: gdk::Clipboard, spot: Spot) {
        let w = self.weak();
        glib::spawn_future_local(async move {
            let text = cb.read_text_future().await;
            let Some(i) = w.upgrade() else { return };
            if let Ok(Some(text)) = text
                && i.view.is_editable()
            {
                i.put_pasted(&spot, &text);
            }
            i.drop_spot(&spot);
        });
    }

    fn put_pasted(&self, spot: &Spot, text: &str) {
        let b = &self.buffer;
        let (mut s, mut e) = (b.iter_at_mark(&spot.start), b.iter_at_mark(&spot.end));
        let selected = b.text(&s, &e, true);
        let link = (s.line() == e.line() && !self.in_code(to_pos(&s)))
            .then(|| edit::paste_link(&selected, text))
            .flatten();
        b.begin_user_action();
        if s != e {
            b.delete(&mut s, &mut e);
        }
        let after = b.create_mark(None, &s, false);
        b.insert(&mut s, link.as_deref().unwrap_or(text));
        b.place_cursor(&b.iter_at_mark(&after));
        b.delete_mark(&after);
        b.end_user_action();
        self.view.scroll_mark_onscreen(&b.get_insert());
    }
}

impl LiveEditor {
    /// For tests: what the editor's key controller does with a writing key
    /// (ED-17). True: the key was taken.
    pub fn writing_key(&self, key: gdk::Key, mods: gdk::ModifierType) -> bool {
        self.inner.writing_key(key, 0, mods)
    }

    /// For tests: as `writing_key`, with the event's hardware keycode.
    pub fn writing_key_code(&self, key: gdk::Key, code: u32, mods: gdk::ModifierType) -> bool {
        self.inner.writing_key(key, code, mods)
    }
}
```

In `crates/burrow/src/editor/mod.rs`:
- Declare the module.
- Pass the keycode through.
- Add one arm to the capture-phase key controller in `LiveEditor::new`, after Ctrl+Enter and Alt+Enter. The link popup's controller is added earlier, by `install_completion`, so it still sees keys first.

```diff
@@ -15,6 +15,7 @@ mod restyle;
 pub mod spell;
 pub mod tags;
 pub mod view;
+mod writing;
 
 use burrow_core::frontmatter::{self, Parsed};
 use burrow_core::fs::{LineEnding, normalize_line_endings};
@@ -318,11 +319,13 @@ impl LiveEditor {
             }
         });
         inner.view.add_controller(click);
-        // ED-23: Ctrl+Enter toggles the task on the cursor's line.
+        // ED-23: Ctrl+Enter toggles the task on the cursor's line. The link
+        // popup's controller (`install_completion`) was added first, so it
+        // sees keys before this one.
         let keys = gtk::EventControllerKey::new();
         keys.set_propagation_phase(gtk::PropagationPhase::Capture);
         let w = Rc::downgrade(&inner);
-        keys.connect_key_pressed(move |_, key, _, mods| {
+        keys.connect_key_pressed(move |_, key, code, mods| {
             let enter = matches!(key, gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter);
             let mods = mods & gtk::accelerator_get_default_mod_mask();
             let ctrl_enter = enter && mods == gtk::gdk::ModifierType::CONTROL_MASK;
@@ -345,6 +348,8 @@ impl LiveEditor {
                 Some(i) if follow.is_some_and(|nw| i.follow_at_cursor(nw)) => {
                     glib::Propagation::Stop
                 }
+                // ED-17: lists, quotes and the formatting keys.
+                Some(i) if i.writing_key(key, code, mods) => glib::Propagation::Stop,
                 _ => glib::Propagation::Proceed,
             }
         });
```

- [ ] **Step 5: Fidelity checks**

Create `crates/burrow/src/dev/writing.rs` with exactly:

```rust
//! The writing helpers' fidelity checks (spec ED-17, §20 "Decided while
//! planning milestone 7"), run by `--fidelity` after the others. Keys go
//! through `LiveEditor::writing_key`, what the editor's capture-phase key
//! controller calls; pastes through the real clipboard and `paste-clipboard`.
//!
//! - Enter continues bullets, numbers (`9.` → `10.`), tasks (as `- [ ] `),
//!   quotes and callouts (nesting kept), ends an empty item or `>` line, and
//!   is plain in code, front matter, on a rule, with Shift held, and while
//!   an input method composes. Line breaks take the note's ending. An empty
//!   nested item outdents one level and shows as an item (§20); a table
//!   line's Enter is the table's.
//! - Tab and Shift+Tab indent and outdent list items with their sub-items;
//!   off a list (and Ctrl+Shift+Tab) they go on to GTK.
//! - Each formatting key wraps a selection, inserts markers at a cursor
//!   (its own undo step even straight after typing), works by key position
//!   on a non-Latin layout, and toggles off; Ctrl+K makes `[text]()`; Ctrl+Shift+X never reaches
//!   GtkSourceView's `change-number`.
//! - A URL pasted over selected text makes `[text](url)`, from text or a
//!   URI list; other text pastes as it is, with the note's line endings.
//! - Every helper is one undo step back to the exact text.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use burrow_core::markdown::Pos;
use relm4::gtk::gdk::{Key, ModifierType as Mods};
use relm4::gtk::{gdk, gio, prelude::*};

/// Pump the main loop until `done` or `ms` pass.
fn wait_for(ms: u64, done: impl Fn() -> bool) -> bool {
    for _ in 0..ms / 20 {
        if done() {
            return true;
        }
        pump(20);
    }
    done()
}

/// Load `note` with the selection from `a` to `b` (a cursor when equal).
fn fresh(ed: &LiveEditor, note: &str, a: Pos, b: Pos) {
    ed.load(note);
    let v = ed.view();
    ed.buffer().select_range(&v.iter_at(b), &v.iter_at(a));
    ed.reparse_now();
}

/// The selection as (start, end) positions.
fn selection(ed: &LiveEditor) -> (Pos, Pos) {
    let b = ed.buffer();
    let (s, e) = b.selection_bounds().unwrap_or_else(|| {
        (
            b.iter_at_mark(&b.get_insert()),
            b.iter_at_mark(&b.get_insert()),
        )
    });
    (
        Pos::new(s.line(), s.line_index()),
        Pos::new(e.line(), e.line_index()),
    )
}

/// One undo, then whether the text is `note` again.
fn one_undo(ed: &LiveEditor, note: &str) -> bool {
    ed.buffer().undo();
    ed.reparse_now();
    ed.text() == note
}

/// A key's outcome: taken, the text after, the cursor after, and whether
/// one undo restores the note.
struct Outcome {
    taken: bool,
    text: String,
    cursor: Pos,
    undone: bool,
}

fn press(ed: &LiveEditor, note: &str, at: Pos, key: Key, mods: Mods) -> Outcome {
    fresh(ed, note, at, at);
    let taken = ed.writing_key(key, mods);
    let text = ed.text();
    let cursor = selection(ed).1;
    let undone = text == note || one_undo(ed, note);
    Outcome {
        taken,
        text,
        cursor,
        undone,
    }
}

pub fn run(ed: &LiveEditor, r: &mut Report) {
    enter(ed, r);
    tabs(ed, r);
    formatting(ed, r);
    paste(ed, r);
}

fn enter(ed: &LiveEditor, r: &mut Report) {
    let end = |l: i32| Pos::new(l, i32::MAX);
    let ret = |note: &str, at: Pos| press(ed, note, at, Key::Return, Mods::empty());

    // Every list form, at the end of its item.
    let cases = [
        ("- a\n", "- a\n- \n"),
        ("* a\n", "* a\n* \n"),
        ("9. a\n", "9. a\n10. \n"),
        ("1) a\n", "1) a\n2) \n"),
        ("- [x] a\n", "- [x] a\n- [ ] \n"),
        ("- a\n  - b\n", "- a\n  - b\n  - \n"),
    ];
    let mut bad = Vec::new();
    for (note, want) in cases {
        let last = note.lines().count() as i32 - 1;
        let o = ret(note, end(last));
        let at = Pos::new(
            last + 1,
            want.lines().nth(last as usize + 1).unwrap().len() as i32,
        );
        if !(o.taken && o.text == want && o.cursor == at && o.undone) {
            bad.push(format!("{note:?} gave {:?} at {:?}", o.text, o.cursor));
        }
    }
    r.check(
        "Enter continues a bullet, a number (9. → 10., 1) → 2)), a task as - [ ] and a nested item, one undo each (ED-17)",
        bad.is_empty(),
        || bad.join("; "),
    );

    // Quotes and callouts keep their markers and nesting (§20).
    let cases = [
        ("> a\n", "> a\n> \n"),
        ("> > a\n", "> > a\n> > \n"),
        ("> [!note] Title\n> body\n", "> [!note] Title\n> body\n> \n"),
        ("> - a\n", "> - a\n> - \n"),
    ];
    let mut bad = Vec::new();
    for (note, want) in cases {
        let last = note.lines().count() as i32 - 1;
        let o = ret(note, end(last));
        if !(o.taken && o.text == want && o.undone) {
            bad.push(format!("{note:?} gave {:?}", o.text));
        }
    }
    let callout_title = ret("> [!tip] Title\n> body\n", end(0));
    r.check(
        "Enter continues a quote and a callout with the same > markers, nesting kept (§20)",
        bad.is_empty() && callout_title.text == "> [!tip] Title\n> \n> body\n",
        || {
            format!(
                "{}; title line gave {:?}",
                bad.join("; "),
                callout_title.text
            )
        },
    );

    // An empty item or > line ends it: nothing is added.
    let item = ret("- a\n- \n", end(1));
    let nested = ret("> - a\n> - \n", end(1));
    let quote = ret("> a\n> \n", end(1));
    r.check(
        "Enter on an empty item ends the list, and on an empty > line ends the quote (ED-17, §20)",
        item.text == "- a\n\n"
            && item.cursor == Pos::new(1, 0)
            && nested.text == "> - a\n> \n"
            && quote.text == "> a\n\n"
            && item.undone
            && nested.undone
            && quote.undone,
        || format!("{:?}, {:?}, {:?}", item.text, nested.text, quote.text),
    );

    // Ben, 2026-11-29: an empty nested item outdents one level, made the
    // usual way (Enter, Tab), and shows as an item, not a heading.
    fresh(ed, "- a\n", end(0), end(0));
    let key = |k: Key, m: Mods| ed.writing_key(k, m);
    let steps = [
        key(Key::Return, Mods::empty()),
        key(Key::Tab, Mods::empty()),
    ];
    let tabbed = ed.text();
    ed.reparse_now();
    let heading = ed.with_model(|m| {
        m.elements
            .iter()
            .any(|e| e.kind == burrow_core::markdown::ElementKind::Heading)
    });
    let out = key(Key::Return, Mods::empty());
    let outdented = ed.text();
    let ended = key(Key::Return, Mods::empty());
    let done = ed.text();
    r.check(
        "Enter, Tab, Enter, Enter: the empty nested item shows as an item, outdents one level, then ends the list (§20)",
        steps == [true, true]
            && tabbed == "- a\n  - \n"
            && !heading
            && out
            && outdented == "- a\n- \n"
            && ended
            && done == "- a\n\n",
        || format!("{steps:?} {tabbed:?} heading {heading}, {outdented:?}, {done:?}"),
    );
    fresh(ed, "- a\n", end(0), end(0));
    let back = [
        key(Key::Return, Mods::empty()),
        key(Key::Tab, Mods::empty()),
        key(Key::ISO_Left_Tab, Mods::SHIFT_MASK),
    ];
    let shifted = ed.text();
    let deep = ret("> > a\n> > \n", end(1));
    let deeper = ret("- a\n  - b\n    - \n", end(2));
    r.check(
        "Enter, Tab, Shift+Tab gives back - ; an empty nested item and > > line drop one level, one undo each (§20)",
        back == [true, true, true]
            && shifted == "- a\n- \n"
            && deep.text == "> > a\n> \n"
            && deep.undone
            && deeper.text == "- a\n  - b\n  - \n"
            && deeper.undone,
        || format!("{back:?} {shifted:?}, {:?}, {:?}", deep.text, deeper.text),
    );

    // ISO_Enter is Enter too; a table line's Enter is the table's (ED-14).
    let iso = press(ed, "- a\n", end(0), Key::ISO_Enter, Mods::empty());
    let table = ret("| a | b |\n|---|---|\n| c | d |\n", end(2));
    r.check(
        "ISO_Enter continues a list; Enter on a table line goes on to GTK",
        iso.taken && iso.text == "- a\n- \n" && !table.taken,
        || format!("{:?}, table taken {}", iso.text, table.taken),
    );

    // Splitting an item moves the rest of the line to the new item.
    let split = ret("- foo bar\n", Pos::new(0, 5));
    r.check(
        "Enter in the middle of an item splits it into two items",
        split.text == "- foo\n- bar\n" && split.cursor == Pos::new(1, 2),
        || format!("{:?} at {:?}", split.text, split.cursor),
    );

    // Plain: code, front matter, a rule, Shift+Enter, the marker itself.
    let code = ret("```\n- a\n```\n", end(1));
    let indented = ret("Text\n\n    - a\n", end(2));
    let rule = ret("- - -\n", end(0));
    let shift = press(ed, "- a\n", end(0), Key::Return, Mods::SHIFT_MASK);
    let marker = ret("- a\n", Pos::new(0, 1));
    let paragraph = ret("plain\n", end(0));
    ed.set_raw(true);
    let front = ret("---\ntags:\n- a\n---\nBody\n", end(2));
    ed.set_raw(false);
    let plain = [&code, &indented, &rule, &shift, &marker, &paragraph, &front];
    r.check(
        "Enter is a plain line break in code, front matter, on a rule, with Shift, in the marker and on plain text",
        plain.iter().all(|o| !o.taken),
        || {
            plain
                .iter()
                .map(|o| format!("{}:{:?}", o.taken, o.text))
                .collect::<Vec<_>>()
                .join(", ")
        },
    );

    // An input method composing owns Enter.
    fresh(ed, "- a\n", end(0), end(0));
    ed.test_preedit("か");
    let composing = ed.writing_key(Key::Return, Mods::empty());
    ed.test_preedit("");
    r.check(
        "Enter is left to an input method that is composing",
        !composing && ed.text() == "- a\n",
        || format!("taken {composing}"),
    );

    // FILE-01: the new line break is the note's.
    fresh(ed, "- a\r\n- b\r\n", end(1), end(1));
    ed.set_newline("\r\n");
    let taken = ed.writing_key(Key::Return, Mods::empty());
    let crlf = ed.text();
    let undone = one_undo(ed, "- a\r\n- b\r\n");
    r.check(
        "Enter's new item takes a CRLF note's line ending (FILE-01)",
        taken && crlf == "- a\r\n- b\r\n- \r\n" && undone,
        || format!("{crlf:?}, undone {undone}"),
    );

    // Edits just before the key: the model is re-parsed first.
    fresh(ed, "plain\n", end(0), end(0));
    let b = ed.buffer();
    b.select_range(
        &ed.view().iter_at(Pos::new(0, 0)),
        &ed.view().iter_at(end(0)),
    );
    b.begin_user_action();
    b.delete_selection(true, true);
    b.insert_at_cursor("- typed");
    b.end_user_action();
    let pending = ed.restyle_pending();
    let taken = ed.writing_key(Key::Return, Mods::empty());
    r.check(
        "Enter right after typing a list marker continues it (the model is re-parsed first)",
        pending && taken && ed.text() == "- typed\n- \n",
        || format!("pending {pending}, taken {taken}, {:?}", ed.text()),
    );
}

fn tabs(ed: &LiveEditor, r: &mut Report) {
    let tab = |note: &str, at: Pos, mods: Mods| {
        let key = if mods.contains(Mods::SHIFT_MASK) {
            Key::ISO_Left_Tab
        } else {
            Key::Tab
        };
        press(ed, note, at, key, mods)
    };
    let a = tab("- a\n- b\n", Pos::new(1, 3), Mods::empty());
    let o = tab("1. a\n- b\n", Pos::new(1, 1), Mods::empty());
    // An ordered item that becomes the first at its level starts at 1, or
    // CommonMark reads it as the parent's text.
    let num = tab("1. a\n2. b\n", Pos::new(1, 4), Mods::empty());
    // The first item has nothing to nest under: taken, no change.
    let first = tab("1. a\n", Pos::new(0, 4), Mods::empty());
    let kids = tab("- a\n- b\n  - c\n- d\n", Pos::new(1, 0), Mods::empty());
    let task = tab("- [ ] a\n- [x] b\n", Pos::new(1, 7), Mods::empty());
    r.check(
        "Tab indents a list item under the one above, with its sub-items, renumbering a first ordered item to 1, as one undo step; the first item stays (ED-17)",
        a.taken
            && a.text == "- a\n  - b\n"
            && a.cursor == Pos::new(1, 5)
            && o.text == "1. a\n   - b\n"
            && kids.text == "- a\n  - b\n    - c\n- d\n"
            && task.text == "- [ ] a\n  - [x] b\n"
            && num.text == "1. a\n   1. b\n"
            && num.undone
            && first.taken
            && first.text == "1. a\n"
            && a.undone
            && kids.undone,
        || {
            format!(
                "{:?} at {:?}, {:?}, {:?}, {:?}, {:?}, first {}:{:?}",
                a.text, a.cursor, o.text, kids.text, task.text, num.text, first.taken, first.text
            )
        },
    );

    let out = tab("- a\n  - b\n    - c\n", Pos::new(1, 4), Mods::SHIFT_MASK);
    let top = tab("- a\n- b\n", Pos::new(1, 3), Mods::SHIFT_MASK);
    r.check(
        "Shift+Tab outdents a list item with its sub-items; at the top level it changes nothing (ED-17)",
        out.taken
            && out.text == "- a\n- b\n  - c\n"
            && out.cursor == Pos::new(1, 2)
            && out.undone
            && top.taken
            && top.text == "- a\n- b\n",
        || format!("{:?} at {:?}; top {}:{:?}", out.text, out.cursor, top.taken, top.text),
    );

    // A selection over two items moves both.
    fresh(ed, "- a\n- b\n- c\n", Pos::new(1, 2), Pos::new(2, 3));
    let taken = ed.writing_key(Key::Tab, Mods::empty());
    let both = ed.text();
    r.check(
        "Tab with a selection over several items indents them all",
        taken && both == "- a\n  - b\n  - c\n" && one_undo(ed, "- a\n- b\n- c\n"),
        || format!("{both:?}"),
    );

    // Off a list, and Ctrl+Shift+Tab (to the header, §20): GTK's.
    let plain = tab("plain\n", Pos::new(0, 2), Mods::empty());
    let plain_back = tab("  plain\n", Pos::new(0, 4), Mods::SHIFT_MASK);
    let header = tab(
        "- a\n  - b\n",
        Pos::new(1, 4),
        Mods::CONTROL_MASK | Mods::SHIFT_MASK,
    );
    let ctrl = tab("- a\n- b\n", Pos::new(1, 4), Mods::CONTROL_MASK);
    let code = tab("```\n- a\n- b\n```\n", Pos::new(2, 3), Mods::empty());
    let table = tab(
        "| a | b |\n|---|---|\n| c | d |\n",
        Pos::new(2, 2),
        Mods::empty(),
    );
    let all = [&plain, &plain_back, &header, &ctrl, &code, &table];
    r.check(
        "Tab and Shift+Tab off a list item, in code and in a table, Ctrl+Tab and Ctrl+Shift+Tab go on to GTK",
        all.iter().all(|o| !o.taken),
        || {
            all.iter()
                .map(|o| o.taken.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        },
    );
}

fn formatting(ed: &LiveEditor, r: &mut Report) {
    use gdk::Key as K;
    let ctrl = Mods::CONTROL_MASK;
    let cs = Mods::CONTROL_MASK | Mods::SHIFT_MASK;
    let keys = [
        (K::b, ctrl, "**", "**"),
        (K::i, ctrl, "*", "*"),
        (K::e, ctrl, "`", "`"),
        (K::X, cs, "~~", "~~"),
        (K::H, cs, "==", "=="),
    ];
    let note = "a word b\n";
    let mut bad = Vec::new();
    for (key, mods, open, close) in keys {
        // With a selection: wrapped, the word still selected.
        fresh(ed, note, Pos::new(0, 2), Pos::new(0, 6));
        let taken = ed.writing_key(key, mods);
        let wrapped = ed.text();
        let sel = selection(ed);
        let want_sel = (
            Pos::new(0, 2 + open.len() as i32),
            Pos::new(0, 6 + open.len() as i32),
        );
        // Again: toggled off, back to the note.
        ed.writing_key(key, mods);
        let toggled = ed.text() == note;
        ed.buffer().undo();
        ed.reparse_now();
        let undone = one_undo(ed, note);
        if !(taken
            && wrapped == format!("a {open}word{close} b\n")
            && sel == want_sel
            && toggled
            && undone)
        {
            bad.push(format!(
                "{key:?}: {wrapped:?} sel {sel:?}, toggled {toggled}, undone {undone}"
            ));
        }
        // With a cursor: the markers, the cursor between.
        let o = press(ed, "ab\n", Pos::new(0, 1), key, mods);
        if !(o.taken
            && o.text == format!("a{open}{close}b\n")
            && o.cursor == Pos::new(0, 1 + open.len() as i32)
            && o.undone)
        {
            bad.push(format!(
                "{key:?} at a cursor: {:?} at {:?}",
                o.text, o.cursor
            ));
        }
    }
    r.check(
        "Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+Shift+X and Ctrl+Shift+H wrap a selection, insert markers at a cursor, toggle off, one undo each (ED-17)",
        bad.is_empty(),
        || bad.join("; "),
    );

    fresh(ed, "see docs now\n", Pos::new(0, 4), Pos::new(0, 8));
    let taken = ed.writing_key(K::k, ctrl);
    let link = (ed.text(), selection(ed));
    let undone = one_undo(ed, "see docs now\n");
    let empty = press(ed, "see \n", Pos::new(0, 4), K::k, ctrl);
    r.check(
        "Ctrl+K wraps the selection as [text]() with the cursor in the parentheses, or inserts []() with it in the brackets (§20)",
        taken
            && link.0 == "see [docs]() now\n"
            && link.1 == (Pos::new(0, 11), Pos::new(0, 11))
            && undone
            && empty.text == "see []()\n"
            && empty.cursor == Pos::new(0, 5)
            && empty.undone,
        || format!("{link:?}, empty {:?} at {:?}", empty.text, empty.cursor),
    );

    // Each key is its own undo step even straight after typing: GTK's
    // history would merge one insert with the typed word.
    let mut bad = Vec::new();
    for (key, mods) in [(K::b, ctrl), (K::k, ctrl), (K::e, ctrl), (K::X, cs)] {
        fresh(ed, "see\n", Pos::new(0, 3), Pos::new(0, 3));
        let b = ed.buffer();
        b.begin_user_action();
        b.insert_at_cursor(" x");
        b.end_user_action();
        ed.writing_key(key, mods);
        let after = ed.text();
        let undone = one_undo(ed, "see x\n");
        if !undone {
            bad.push(format!("{key:?}: {after:?} → {:?}", ed.text()));
        }
    }
    r.check(
        "a format key at the cursor straight after typing is its own undo step",
        bad.is_empty(),
        || bad.join("; "),
    );

    // A non-Latin layout: Ctrl+B is the key in B's place (the X keycode
    // 56 under Xvfb), as GTK's accelerators do.
    fresh(ed, "a word b\n", Pos::new(0, 2), Pos::new(0, 6));
    let cyrillic = ed.writing_key_code(K::Cyrillic_i, 56, ctrl);
    let bold = ed.text();
    r.check(
        "Ctrl+B on a Cyrillic layout (the key in B's place) makes bold",
        cyrillic && bold == "a **word** b\n",
        || format!("taken {cyrillic}, {bold:?}"),
    );

    // Ctrl+Shift+X is GtkSourceView's change-number (−1): never reached.
    let num = press(ed, "n 5\n", Pos::new(0, 3), K::X, cs);
    // Over several lines: taken, nothing changes.
    fresh(ed, "a\nb\n", Pos::new(0, 0), Pos::new(1, 1));
    let multi = ed.writing_key(K::b, ctrl);
    r.check(
        "Ctrl+Shift+X never reaches GtkSourceView's change-number, and a selection over lines is left alone",
        num.text == "n 5~~~~\n" && multi && ed.text() == "a\nb\n",
        || format!("{:?}, multi {multi} {:?}", num.text, ed.text()),
    );
}

fn paste(ed: &LiveEditor, r: &mut Report) {
    let view = ed.view().clone();
    let cb = view.clipboard();
    let paste_over = |note: &str, a: Pos, b: Pos| {
        fresh(ed, note, a, b);
        view.emit_paste_clipboard();
        wait_for(2000, || ed.text() != note);
        let text = ed.text();
        let cursor = selection(ed).1;
        let undone = text == note || one_undo(ed, note);
        (text, cursor, undone)
    };
    let note = "see docs now\n";
    let (s, e) = (Pos::new(0, 4), Pos::new(0, 8));

    cb.set_text("https://example.com/a");
    let url = paste_over(note, s, e);
    r.check(
        "a URL pasted over selected text makes [text](url), as one undo step (ED-17)",
        url.0 == "see [docs](https://example.com/a) now\n" && url.1 == Pos::new(0, 33) && url.2,
        || format!("{url:?}"),
    );

    cb.set_text("plain words");
    let plain = paste_over(note, s, e);
    cb.set_text("https://example.com/a");
    let bare = paste_over(note, s, s);
    let code = paste_over("see `docs` now\n", Pos::new(0, 5), Pos::new(0, 9));
    r.check(
        "other text replaces the selection; a URL with nothing selected, or over code, goes in as it is",
        plain.0 == "see plain words now\n"
            && bare.0 == "see https://example.com/adocs now\n"
            && code.0 == "see `https://example.com/a` now\n"
            && plain.2
            && bare.2
            && code.2,
        || format!("{plain:?}, {bare:?}, {code:?}"),
    );

    // A web address copied as a URI list (Task 5's fallback).
    let web = gio::File::for_uri("https://example.com/b");
    let list = gdk::FileList::from_array(&[web]);
    cb.set_content(Some(&gdk::ContentProvider::for_value(&list.to_value())))
        .ok();
    let uri = paste_over(note, s, e);
    r.check(
        "a URL copied as a URI list, pasted over selected text, makes a link too",
        uri.0 == "see [docs](https://example.com/b) now\n" && uri.2,
        || format!("{uri:?}"),
    );

    // FILE-01: pasted line breaks become the note's.
    fresh(ed, "a b\r\n", Pos::new(0, 2), Pos::new(0, 3));
    ed.set_newline("\r\n");
    cb.set_text("x\ny");
    view.emit_paste_clipboard();
    wait_for(2000, || ed.text() != "a b\r\n");
    let crlf = ed.text();
    r.check(
        "text pasted over a selection takes a CRLF note's line endings (FILE-01)",
        crlf == "a x\r\ny\r\n" && one_undo(ed, "a b\r\n"),
        || format!("{crlf:?}"),
    );
    cb.set_text("");
}
```

In `crates/burrow/src/dev/mod.rs`, add `pub mod writing;` after `pub mod window;`. Then call it last in `dev/fidelity.rs`'s `run`:

```diff
@@ -153,6 +153,8 @@ pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -
     ed.load(original);
     super::spell::run(ed, original, &mut r);
     ed.load(original);
+    super::writing::run(ed, &mut r);
+    ed.load(original);
     r
 }
 
```

- [ ] **Step 6: The binding audit and §20**

`docs/editor-notes.md`:

```diff
@@ -15,11 +15,12 @@ GtkSourceView 5.22.0, is at the end of this file. Against Burrow's shortcuts:
 | Burrow shortcut (§14) | Built-in binding on the view | Resolution | Milestone |
 |---|---|---|---|
 | Ctrl+/ (insert menu) | `select-all` (also Ctrl+KP_Divide) | Override in the capture phase, as ED-13 says; Ctrl+A still selects all | 7 |
-| Ctrl+Shift+X (strikethrough) | GtkSourceView `change-number` (−1) | Override in the capture phase | 7 |
+| Ctrl+Shift+X (strikethrough) | GtkSourceView `change-number` (−1) | Overridden in the capture phase (`editor/writing.rs`); always taken, even when it changes nothing, so `change-number` never runs. Fidelity check "Ctrl+Shift+X never reaches GtkSourceView's change-number" | 7 |
 | Alt+Left / Alt+Right (back / forward, NAV-07) | GtkSourceView `move-words` (−1 / +1) | The view handles the key before a window shortcut sees it. Claim Alt+Left/Right in a capture-phase controller on the window | 3 |
 | Ctrl+Enter (toggle task) | none | Handled by the editor in the capture phase (Task 14) | 2 |
-| Tab / Shift+Tab (tables, list indent) | Tab inserts a tab; Ctrl+Tab and Ctrl+Shift+Tab move focus | Capture-phase handling in tables and list items (ED-14, ED-17) | 7 |
-| Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K, Ctrl+M, Ctrl+F, Ctrl+N, Ctrl+O, Ctrl+Shift+B, Ctrl+Shift+F, Ctrl+Shift+H, Alt+Enter, F2, F9 | none | No clash | — |
+| Tab / Shift+Tab (tables, list indent) | Tab inserts a tab; Shift+Tab is GtkSourceView's unindent; Ctrl+Tab and Ctrl+Shift+Tab move focus | Capture phase (`editor/writing.rs`): taken on a list item's line only (ED-17), so Tab elsewhere still inserts a tab, Shift+Tab still unindents, and Ctrl+Shift+Tab still moves to the header (§20). Table lines are left for ED-14 | 7 |
+| Enter, Shift+Enter (list and quote continuation) | none (the view commits a line break) | Capture phase: Enter on a list item or quote line only (ED-17, §20); Shift+Enter is always a plain line break | 7 |
+| Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K, Ctrl+M, Ctrl+F, Ctrl+N, Ctrl+O, Ctrl+Shift+B, Ctrl+Shift+F, Ctrl+Shift+H, Alt+Enter, F2, F9 | none | No clash (rechecked in milestone 7: no window accelerator uses Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K or Ctrl+Shift+H either) | — |
 | Ctrl+G / Ctrl+Shift+G (find next / previous, ED-21) | none on the view; every `GtkSearchEntry`'s own `next-match` / `previous-match` (the find bar's, and Move To…'s folder list steps with them) | A bubble-phase `GtkShortcutController` on the window, as F2: a focused search entry handles them first (§6.1 G16) | 6 |
 | Ctrl+F (find in note) while a dialog is open (quick switcher, Move To…, Unsaved Changes) | none | The window ignores `win.find`, `win.find-next` and `win.find-previous` while a dialog shows | 6 |
 | Ctrl+Z, Ctrl+Shift+Z | `text.undo`, `text.redo` (also Ctrl+Y) | The same meaning; keep them | — |
```

In `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`, add this at the end of "Decided while planning milestone 7", before "## 21":

```diff
@@ -2181,6 +2181,72 @@ with rabbit ears, in `design/icon/`).
     `@error_color`): libspelling's underline is a tag style, and GTK counts
     any underline as changing line sizes, so each result re-measured the
     lines it touched and kept GTK busy for ~90 ms after a long note opened.
+- **Enter on an empty nested item outdents it one level** (Ben, 2026-11-29,
+  ED-17). Nested means under a parent item, not merely indented: an item
+  written with a few leading spaces and no item above it is top-level. Only
+  an empty top-level item ends the list (its marker goes and no line is
+  added). An empty `>` line in a nested quote likewise drops one `>`
+  (`> > ` → `> `), and only an empty first-level `>` line ends the quote. An
+  empty top-level item inside a quote keeps the `>` (`> - ` → `> `).
+- **An empty nested item shows as an empty list item, not a setext
+  underline** (Ben, 2026-11-29). A line that is only a list marker (`-`,
+  `*`, `+`, `1.`, `1)`, with optional trailing spaces), indented to a list
+  item's text (columns counted with tabs expanded, as CommonMark does), is
+  an empty nested item: CommonMark reads `- a` / `  - ` as a
+  heading `a`, and `  * ` or `   1. ` as the item's text. Display only; the
+  file isn't changed. A setext heading outside a list (`a` / `---`, `a` /
+  `-`) is still a heading.
+- **List indent and outdent** (controller, Task 4 review, ED-17):
+  - **Tab** nests an item under the item above at its level: by a tab when
+    the list is indented with tabs, else by that item's marker and the space
+    after it (`- ` 2 columns, `1. ` 3, `10. ` 4). An ordered item that
+    becomes the first at its new level is renumbered to 1 (keeping its
+    delimiter, and its width when written with leading zeros), since
+    CommonMark only lets an ordered list start inside an item's text at 1.
+    The first item of a list has nothing to nest under: Tab is taken and
+    changes nothing.
+  - **Sub-items move with the item:** indent and outdent take the lines below
+    that are deeper than the shallowest selected line, continuation lines
+    included. A selection moves every item in it.
+  - **Shift+Tab** moves an item to its parent's indentation (or none). The
+    old sibling that ends up as the last moved item's first sub-item (one or
+    several items selected) is renumbered to 1 if it is ordered. On a top-level item Shift+Tab is taken
+    and changes nothing; off a list it is GtkSourceView's unindent, as
+    before.
+- **Enter continuing a list** (controller, Task 4 review, ED-17): Enter in
+  the middle of an item splits it (the spaces after the cursor go). Numbers
+  keep their delimiter (`9.` → `10.`, `1)` → `2)`) and, with leading zeros,
+  their width (`07.` → `08.`). Later items aren't renumbered. A done task
+  continues as an open one (`- [ ] `).
+- **Formatting keys** (controller, Task 4 review, ED-17): over text already
+  wrapped in its marker (just outside the selection, or as its first and
+  last characters), a key takes the markers off; at a cursor between an
+  empty pair (`**|**`) it removes the pair. Bold and italic go by run length
+  (`***x***` is both). The markers must open a span (runs of the marker
+  before them on the line pair up, counted after the line's list or quote
+  prefix, so a `*` bullet doesn't count), the text between them
+  mustn't hold the marker, and `_` doesn't count inside a word. Ctrl+K never
+  unwraps. Spaces at the selection's ends stay outside the markers, and code
+  around backticks gets a longer, padded fence. A selection over several
+  lines is left alone (the key is still taken, so Ctrl+Shift+X never reaches
+  GtkSourceView's `change-number`); emphasis across a soft line break is
+  valid Markdown, so this is a v1 limit.
+- **A pasted URL** (controller, Task 4 review, ED-17) is one word starting
+  `http://`, `https://` or `ftp://` (and more), or `mailto:` with an
+  address, with no spaces, control characters, `<` or `>`. Over selected
+  text it makes `[text](url)`, with `<…>` around a URL whose parentheses
+  don't balance. It pastes verbatim when the selection is itself a URL,
+  spans lines, is in code, has unbalanced brackets or ends in `\`, and when
+  nothing is selected. A web address copied as a URI list counts too.
+- **Where Enter and Tab stay plain** (controller, Task 4 review, ED-17): in
+  code blocks, front matter and tables (ED-14's keys come first there), on
+  lines the parser doesn't call list items (`- - -`), with Shift held (Shift+Enter
+  is a plain line break), with the cursor in a marker or the indentation,
+  for Enter with a selection, and while an input method composes. Ctrl+Tab
+  and Ctrl+Shift+Tab still move focus.
+- **Enter stays cheap** (controller, Task 4 review, PERF-01): Enter reads
+  the cursor's line first and re-parses only on a list, quote or table
+  candidate, so a plain Enter costs nothing more.
 
 ## 21. Revision history
 
```

- [ ] **Step 7: Verify**

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
export BURROW_XVFB_CONTAINER=burrow-m7-draft
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md      # expect 0 FAIL; 24 PASS lines from dev/writing.rs
tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md   # expect every line PASS
```

Real app, real keys: xdotool, through `tools/xvfb/app.sh`. The vaults are made under `target/`, which `app.sh` copies.

```sh
mkdir -p target/list-vault target/list-vault2
printf '# Groceries\n\nThings to pick up this week:\n\n- Oat milk\n- Coffee beans\n- [ ] Bread\n\n> Remember the bags\n' > target/list-vault/Groceries.md
printf '# Groceries\n\nThings to pick up this week:\n\n- Oat milk\n- Coffee beans\n- Tea\n- [ ] Bread\n' > target/list-vault2/Groceries.md
tools/xvfb/app.sh t4-list "wait 3; size 1000,700; wait 1; click 470,297; key End; key Return; type Tea; key Tab; key Return; type Green; wait 1; wshot t4-list-a; sh cat Groceries.md" target/list-vault
tools/xvfb/app.sh t4-format "wait 3; size 1000,700; wait 1; click 470,266; key End; key ctrl+shift+Left; key ctrl+b; key End; key ctrl+k; type link; key End; key Return; key ctrl+shift+x; type gone; key End; key Return; key Return; type > quoted; key Return; type more; key Return; key Return; type after; key ctrl+z; wait 2; wshot t4-format; sh cat Groceries.md" target/list-vault2
printf '# Groceries\n\nThings to pick up this week:\n\n- Oat milk\n- Coffee beans\n- [ ] Bread\n' > target/list-vault2/Groceries.md
tools/xvfb/app.sh t4-nest "wait 3; size 1000,700; wait 1; click 470,297; key End; key Return; key Tab; wait 1; wshot t4-nest-a; key Return; wait 1; wshot t4-nest-b; sh cat Groceries.md" target/list-vault2
```

Expect:
- `shots/t4-list-a.png`: “◦ Tea” and “◦ Green” nested under “• Coffee beans”.
- `t4-format`'s `cat`:
  - `- Oat **milk**[link]()`
  - `- ~~gone~~`
  - `> quoted` and `> more`
  - an empty line where the quote ended, and no `after`
- `shots/t4-nest-a.png`: “Coffee beans” is still a plain list item, not a heading, with the empty nested item under it.
- `shots/t4-nest-b.png` and the `cat`: the empty item is now `- `, outdented one level.

Faint dots can stay at an old bullet position after an indentation change. That redraw gap predates this task: typed spaces show it too, and a resize clears it. It is on Ben's checklist.

- [ ] **Step 8: Commit**

```sh
git add crates docs
git commit -m "feat: list continuation, formatting shortcuts and URL paste (ED-17)"
```

### Task 5: Pasted and dropped images and files

**Requirements:** ED-18 (pasted image data, dropped files, the attachments
folder rules, note-relative URL-encoded links, drop position by Burrow's own
hit-testing, G2), spec §20 "Decided while planning milestone 7" (files that
aren't images are linked as `[name](<path>)`, and the placement, naming and
encoding decisions recorded with this task), §20 "Decided while planning
milestone 3" (the attachments folder is left out of the sidebar tree while it
holds no `.md` files), FILE-01/02/03, VLT-02, VLT-07, §15.

**Files:**
- Create: `crates/burrow-core/src/attach.rs` (+ unit tests): the folder rules,
  names, links, where the links go on the line, all-or-nothing storing.
- Create: `crates/burrow/src/editor/attach.rs`: the drop target, the paste
  handler, storing off the main thread, inserting the links.
- Create: `crates/burrow/src/dev/attach.rs`: the fidelity checks and the
  `BURROW_DEV_HOOKS` window actions for the Xvfb runs.
- Modify: `crates/burrow-core/src/fs.rs` (`create_new`; `sync_parents`
  becomes `pub(crate)`), `crates/burrow-core/tests/fs.rs`,
  `crates/burrow-core/src/lib.rs`, `crates/burrow/src/editor/mod.rs` (one
  field, one install call), `crates/burrow/src/editor/view.rs`
  (`LiveView::pos_at`), `crates/burrow/src/app/window/pane.rs` (the target
  and the toast; `Pane::attach_files`), `crates/burrow/src/app/sidebar.rs`
  (the attachments rule in `TreeStore`), `crates/burrow/src/app/vault.rs`
  (applies it at open), `crates/burrow/src/app/window/mod.rs` (one line: the
  dev hooks), `crates/burrow/src/dev/mod.rs`, `crates/burrow/src/dev/fidelity.rs`
  (one call), `docs/editor-notes.md` (the drop audit),
  `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§20 entries),
  `po/POTFILES`, `po/burrow.pot`.
- Not touched: `style.css` (nothing new is styled: the toast is the window's).

**Interfaces:**
```rust
// burrow_core::fs
pub fn create_new(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()>;
// burrow_core::attach
pub fn folder_for(vault: &Path, note: &Path, setting: &str, obsidian_app_json: Option<&str>) -> PathBuf;
pub fn shared_folder(setting: &str, obsidian_app_json: Option<&str>) -> Option<PathBuf>;
pub fn obsidian_folder_setting(app_json: &str) -> Option<String>;
pub fn pasted_image_name(stamp: &str) -> String;      // "Pasted image {stamp}.png"
pub fn numbered(name: &str, n: u32) -> String;        // Obsidian's " 1", " 2" suffix
pub fn safe_file_name(name: &str) -> String;          // Windows-safe copy names
pub fn in_vault(vault: &Path, file: &Path) -> Option<PathBuf>;
pub fn link_text(note: &Path, target: &Path) -> String; // "![](<…>)" or "[name](<…>)"
pub fn insertion(prev: Option<&str>, line: &str, col: usize, links: &[String], nl: &str, inline: bool) -> (usize, String);
pub enum Source { Copy(PathBuf), Bytes(Vec<u8>) }
pub struct Job { pub source: Source, pub dir: PathBuf, pub name: String }
pub struct Stored { pub files: Vec<PathBuf>, /* folders made */ }
impl Stored { pub fn discard(&self); }
pub fn store_all(jobs: &[Job]) -> Result<Stored, (usize, io::Error)>;
// crate::editor::attach
pub struct AttachTarget { pub vault: PathBuf, pub note: PathBuf, pub folder: PathBuf }
pub type TargetFn = Box<dyn Fn() -> Option<AttachTarget>>;
pub fn takes_drop(formats: &gdk::ContentFormats, offered: &gdk::ContentFormats, actions: gdk::DragAction) -> bool;
impl LiveEditor {
    pub fn set_attach_target(&self, f: TargetFn);
    pub fn connect_attach_notice(&self, f: impl Fn(String) + 'static);
    /// Attach at the cursor (copy if outside the vault), one undo step.
    pub fn attach_files(&self, files: &[gio::File]);
}
impl Pane { pub fn attach_files(&self, files: &[gio::File]); }
// crate::editor::view
impl LiveView { pub fn pos_at(&self, x: f64, y: f64) -> Pos; }
// crate::app::sidebar
impl TreeStore { pub fn set_attachments(&self, rel: Option<PathBuf>); }
```
`folder_for` and `link_text` keep the brief's signatures. `attach_files` is on
both `LiveEditor` and `Pane`, as the brief has it. Task 1's Image… calls
`Pane::attach_files` (or `LiveEditor::attach_files`) with the chosen file,
after it has replaced the `/query`; it then drops the `#[allow(dead_code)]`
on `Pane::attach_files`. Task 4 routes the paste fallback marked `// Task 4:`
in `editor/attach.rs` through its paste function.

**Behaviour, as built:**
- **Folder:** `.obsidian/app.json`'s `attachmentFolderPath` when it has a
  usable one, else the vault preference, else `attachments`. `""` and `/` are
  the vault's top folder, `./` the note's folder, `./sub` a folder in it,
  anything else vault-relative. A value with `..`, a root or a hidden name
  (`.burrow/…`, `.trash`, VLT-02) is ignored. The folder is created on first
  use (fsynced in its parent); a failure removes the folders it made.
- **Names:** pasted image data is `Pasted image YYYYMMDDHHMMSS.png` (local
  time). A taken name gets Obsidian's suffix: `Pasted image … 1.png`,
  `Photo 1.jpg`. Files copied in from outside keep their names, made safe
  for Windows: `\ / : * ? " < > |` and control characters become `-`,
  leading dots and trailing dots and spaces go, a reserved stem (`CON`, `nul`,
  …) gets `_`. Only regular files are copied (a folder, a FIFO or a device is
  refused before anything is made).
- **Links:** relative to the note, encoded as LINK-06's `markdown_url`
  does (spaces, `%()<>[]#?\"|` and controls; non-ASCII stays readable):
  `![](<../attachments/Pasted%20image%20….png>)` for an image by extension
  (`vault::is_image_path`), `[Q3 report.pdf](<../attachments/Q3%20report.pdf>)`
  for anything else (`[`, `]` and `\` in the name escaped). An in-vault file
  whose name isn't UTF-8 is refused with the toast.
- **Where (§20):** several go one per line. Links to files that aren't
  images go in at the point, like typed text (a paste replaces the selection
  in place). A set with an image goes on lines of their own, so the image
  renders (ED-11): on a blank line in place, from column 0 unless the line
  before is a list item; at a line's start, before it; else on a new line
  after it (as the insert menu, ED-13). Never inside hidden front matter.
- **Drop:** a capture-phase `GtkDropTarget(GdkFileList)` whose `accept` keeps
  GTK's format and action check (`takes_drop`), so dragged text still goes to
  GtkTextView. Files from outside are copied (never moved), files inside the
  vault (lexically or through a symlink) linked in place. A URI that isn't a
  local file (a browser link) goes in as text. The point comes from
  `LiveView::pos_at`, which walks only the display line nearest the pointer.
  A read-only note refuses the drop.
- **Paste (Ctrl+V):** file URIs on the clipboard act as a drop at the
  cursor; URIs that aren't local files paste as text (`buffer.paste_clipboard`,
  the `// Task 4:` point). Image data pastes as an image only when the
  clipboard has no text. Plain text is untouched (Task 4 owns URL paste).
- **Storing** runs on `gio::spawn_blocking` (a pasted texture is encoded to
  PNG there too); the links go in when it is done, at marks that followed any
  edit made meanwhile, as one undo step (`begin_user_action`), `\n` converted
  to the note's ending by the insert handler (FILE-01). If the editor went
  meanwhile, what was stored is removed.
- **Failures** (unreadable or missing source, not a regular file, a full
  disk): a toast, `Couldn't attach “{name}”` or `Couldn't save the pasted
  image`, nothing inserted, nothing left on disk.
- **Sidebar:** `TreeStore` parks the attachments folder's row (out of its
  store, still in the index) while no note is at or under it, and puts it
  back when one appears, through `insert`, `remove` and `rename` (the
  watcher's paths). Only changes at, in or above that folder (or the parked
  row's current place) re-check it. Only a fixed vault folder is hidden
  (`shared_folder`), not `./` or the top folder. The rule is read at vault
  open.

**Verification:** container-verified. Fidelity r1 0 FAIL (220 PASS, 17
ED-18 checks). Real app (`tools/xvfb/app.sh` with `BURROW_DEV_HOOKS=1`):
screenshots `t5-b1-paste` (Ctrl+V of image data, rendered), `t5-b2-drop`
(an image and a PDF dropped together onto a line: on lines of their own),
`t5-b4-note-in-attachments`, `t5-b5-note-gone` (sidebar rule both ways),
`t5-c1-toast` (failed drop), `t5-d1-inline-and-block` (a PDF dropped
mid-line goes in inline; an image with a PDF go below the line); the file on
disk read back after autosave each time.

- [ ] **Step 1: `fs::create_new`, test first**

Append to `crates/burrow-core/tests/fs.rs`:
```rust
#[test]
fn create_new_writes_a_new_file_and_never_replaces_one() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("Pasted image 1.png");
    create_new(&p, |f| f.write_all(b"one")).unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), b"one");
    let err = create_new(&p, |f| f.write_all(b"two")).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&p).unwrap(), b"one");
    // Only the file: no temporary file is left beside it.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn create_new_leaves_nothing_when_filling_fails() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.bin");
    let err = create_new(&p, |_| Err(std::io::Error::other("disk full"))).unwrap_err();
    assert_eq!(err.to_string(), "disk full");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
```
Run `cargo test -q -p burrow-core --test fs create_new`: it fails to
compile (`create_new` not found).

Add to `crates/burrow-core/src/fs.rs`, after `write_atomic_bytes`, and make
`sync_parents` `pub(crate)`:
```rust
/// Make a new file at `path` holding what `fill` writes (ED-18): a temporary
/// file beside it, fsync, then a rename that never replaces anything
/// (`ErrorKind::AlreadyExists` if `path` is taken). On any error nothing is
/// left behind, so a full disk never leaves half a file.
pub fn create_new(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let tmp = temp_path_for(path);
    let result = (|| {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        fill(&mut f)?;
        f.sync_all()?;
        rename_no_replace(&tmp, path)
    })();
    match result {
        Ok(()) => {
            sync_parent(path);
            Ok(())
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}
```
Run it again: 2 passed.

- [ ] **Step 2: `burrow_core::attach`, test first**

Add `pub mod attach;` to `crates/burrow-core/src/lib.rs` (first, before
`pub mod doc;`). Create `crates/burrow-core/src/attach.rs` with the tests
module below first and the functions as `todo!()`; `cargo test -q -p
burrow-core --lib attach` fails. Then the whole file, as committed:
```rust
//! Pasted and dropped attachments (spec ED-18, §20 "Decided while planning
//! milestone 7"): where they go, what they are called, the link that points
//! at them, and storing them without ever leaving half a file.

use crate::fs::{create_new, sync_parents};
use crate::links::markdown_url;
use crate::vault::{is_hidden_name, is_image_path};
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};

/// Where a vault keeps its attachments (ED-18).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Rule {
    /// The vault's top folder (Obsidian's `/`).
    VaultRoot,
    /// A vault-relative folder, the same for every note.
    Vault(PathBuf),
    /// The note's own folder (`./`), or a folder in it (`./sub`).
    NoteDir(PathBuf),
}

/// A path made only of plain names that the vault shows: no `..`, no root,
/// no `.`, and no hidden name (`.burrow`, `.trash`, `.obsidian`: the vault
/// never shows what is in them, and deleting `.burrow/` must never lose user
/// content, VLT-02). A setting that isn't one is ignored.
fn plain(p: &str) -> Option<PathBuf> {
    let path = PathBuf::from(p);
    path.components()
        .all(|c| matches!(c, Component::Normal(n) if !is_hidden_name(n)))
        .then_some(path)
}

/// What a folder setting says, or None if it isn't usable.
fn parse_rule(s: &str) -> Option<Rule> {
    let s = s.trim();
    if s.is_empty() || s == "/" {
        return Some(Rule::VaultRoot);
    }
    if s == "." || s == "./" {
        return Some(Rule::NoteDir(PathBuf::new()));
    }
    if let Some(sub) = s.strip_prefix("./") {
        return plain(sub.trim_end_matches('/')).map(Rule::NoteDir);
    }
    plain(s.trim_matches('/')).map(Rule::Vault)
}

/// `.obsidian/app.json`'s `attachmentFolderPath`, if it sets one.
pub fn obsidian_folder_setting(app_json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(app_json).ok()?;
    v.get("attachmentFolderPath")?.as_str().map(str::to_string)
}

/// The rule in force: Obsidian's setting when `.obsidian/app.json` has a
/// usable one, else the vault preference, else the default `attachments`.
fn rule(setting: &str, obsidian_app_json: Option<&str>) -> Rule {
    obsidian_app_json
        .and_then(obsidian_folder_setting)
        .and_then(|s| parse_rule(&s))
        .or_else(|| parse_rule(setting))
        .unwrap_or_else(|| Rule::Vault(PathBuf::from("attachments")))
}

/// The folder an attachment for `note` goes in (ED-18). `vault` is the
/// vault's folder; `note` is the note's path, absolute or vault-relative;
/// `setting` is the vault preference (`attachment-folder`); and
/// `obsidian_app_json` is the text of `.obsidian/app.json`, if there is one.
/// The folder may not exist yet: storing creates it.
pub fn folder_for(
    vault: &Path,
    note: &Path,
    setting: &str,
    obsidian_app_json: Option<&str>,
) -> PathBuf {
    match rule(setting, obsidian_app_json) {
        Rule::VaultRoot => vault.to_path_buf(),
        Rule::Vault(p) => vault.join(p),
        Rule::NoteDir(sub) => {
            let note = vault.join(note);
            note.parent().unwrap_or(vault).join(sub)
        }
    }
}

/// The vault-relative folder every note's attachments go in, when there is
/// one (not the vault's top folder, not a note's own folder): the folder the
/// sidebar leaves out while it holds no notes (§20, milestone 3).
pub fn shared_folder(setting: &str, obsidian_app_json: Option<&str>) -> Option<PathBuf> {
    match rule(setting, obsidian_app_json) {
        Rule::Vault(p) => Some(p),
        _ => None,
    }
}

/// The name pasted image data is saved under: `Pasted image
/// YYYYMMDDHHMMSS.png`, from a local-time stamp in that form.
pub fn pasted_image_name(stamp: &str) -> String {
    format!("Pasted image {stamp}.png")
}

/// `name` with Obsidian's clash suffix: `n` 0 is the name itself, then
/// `Pasted image 20261128093000 1.png`, `… 2.png`, and so on.
pub fn numbered(name: &str, n: u32) -> String {
    if n == 0 {
        return name.to_string();
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} {n}.{ext}"),
        _ => format!("{name} {n}"),
    }
}

/// Characters Windows (and so a synced copy of the vault) can't store.
fn hostile(c: char) -> bool {
    c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
}

/// Windows' reserved device names, which no file there can have as its stem.
const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// The name a file copied in from outside the vault gets: its own, with
/// what Windows can't store made safe. `\ / : * ? " < > |` and control
/// characters become `-`; leading dots go (a dot-file is hidden from the
/// vault); trailing dots and spaces go; a reserved stem (`CON`, `nul`, …)
/// gets `_`. Never empty.
pub fn safe_file_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if hostile(c) { '-' } else { c })
        .collect();
    s = s
        .trim_start_matches(['.', ' '])
        .trim_end_matches(['.', ' '])
        .to_string();
    if s.is_empty() {
        return "file".into();
    }
    let stem_len = s.find('.').unwrap_or(s.len());
    if RESERVED
        .iter()
        .any(|r| r.eq_ignore_ascii_case(&s[..stem_len]))
    {
        s.insert(stem_len, '_');
    }
    s
}

/// `p` with `.` and `..` worked out, without touching the disk.
fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            c => out.push(c.as_os_str()),
        }
    }
    out
}

/// Where `file` is inside `vault` (both absolute), as `vault` joined with
/// its vault-relative path; None if it is outside. A path that reaches the
/// vault through a symlink, or a vault opened through one, counts as inside.
pub fn in_vault(vault: &Path, file: &Path) -> Option<PathBuf> {
    let (v, f) = (lexical(vault), lexical(file));
    if let Ok(rel) = f.strip_prefix(&v) {
        return Some(v.join(rel));
    }
    let (cv, cf) = (fs::canonicalize(vault).ok()?, fs::canonicalize(file).ok()?);
    cf.strip_prefix(&cv).ok().map(|rel| v.join(rel))
}

/// The Markdown that links `note` to `target` (both absolute, or both
/// vault-relative): `![](<…>)` for an image, by extension, `[name](<…>)`
/// for any other file (§20). The path is relative to the note and
/// URL-encoded as LINK-06 encodes it (`markdown_url`): `../attachments/
/// Pasted%20image%20….png`. Burrow never writes `![[…]]`.
pub fn link_text(note: &Path, target: &Path) -> String {
    let (note, target) = (lexical(note), lexical(target));
    let url = markdown_url(&note, &target);
    if is_image_path(&target) {
        return format!("![](<{url}>)");
    }
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut text = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '[' | ']' | '\\') {
            text.push('\\');
        }
        text.push(c);
    }
    format!("[{text}](<{url}>)")
}

/// Whether `line` is a list item (`- `, `* `, `+ `, `1. `, `1) `, any
/// indent), whose continuation lines may be indented.
fn is_list_item(line: &str) -> bool {
    let t = line.trim_start();
    let rest = match t.strip_prefix(['-', '*', '+']) {
        Some(r) => r,
        None => {
            let digits = t.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 || digits > 9 {
                return false;
            }
            match t[digits..].strip_prefix(['.', ')']) {
                Some(r) => r,
                None => return false,
            }
        }
    };
    rest.is_empty() || rest.starts_with([' ', '\t'])
}

/// Where on `line` (its text, without the line break) the links go for a
/// paste or drop at byte `col`, and the text to insert there. `prev` is the
/// line before, if any; `nl` is the note's line ending (FILE-01). Several
/// links go one per line.
///
/// - `inline` (no image among them: `[name](<…>)` links are inline
///   Markdown, §20): at `col`, like typed text.
/// - Otherwise on lines of their own, so an image renders (ED-11): on a
///   blank line, in place, from column 0 unless `prev` is a list item (4
///   spaces of indent would make the link a code block); at the start of a
///   line with text, before it; else on a new line after it, as the insert
///   menu does (ED-13).
pub fn insertion(
    prev: Option<&str>,
    line: &str,
    col: usize,
    links: &[String],
    nl: &str,
    inline: bool,
) -> (usize, String) {
    let block = links.join(nl);
    let col = col.min(line.len());
    if inline {
        (col, block)
    } else if line.trim().is_empty() {
        if prev.is_some_and(is_list_item) {
            (col, block)
        } else {
            (0, block)
        }
    } else if col == 0 {
        (0, format!("{block}{nl}"))
    } else {
        (line.len(), format!("{nl}{block}"))
    }
}

/// What an attachment is made from.
#[derive(Clone, Debug)]
pub enum Source {
    /// A file outside the vault, copied (never moved).
    Copy(PathBuf),
    /// Pasted image data, already encoded.
    Bytes(Vec<u8>),
}

/// One attachment to store: its source, and the folder and name it goes
/// under (the name gets a clash suffix if it is taken).
#[derive(Clone, Debug)]
pub struct Job {
    pub source: Source,
    pub dir: PathBuf,
    pub name: String,
}

/// What `store_all` made, so it can be taken back.
#[derive(Debug, Default)]
pub struct Stored {
    /// The files, in job order.
    pub files: Vec<PathBuf>,
    /// The folders it had to create, outermost first.
    folders: Vec<PathBuf>,
}

impl Stored {
    /// Remove what was stored: the files, then the folders made for them,
    /// if they are still empty.
    pub fn discard(&self) {
        for f in &self.files {
            let _ = fs::remove_file(f);
        }
        for d in self.folders.iter().rev() {
            let _ = fs::remove_dir(d);
        }
    }
}

/// How many clash suffixes to try before giving up.
const MAX_SUFFIX: u32 = 10_000;

/// Create `dir` and its missing parents; returns the ones it made,
/// outermost first.
fn make_folders(dir: &Path, made: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut missing: Vec<&Path> = dir.ancestors().take_while(|a| !a.exists()).collect();
    missing.reverse();
    for d in missing {
        match fs::create_dir(d) {
            Ok(()) => made.push(d.to_path_buf()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && d.is_dir() => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Store one job into `stored`.
fn store_one(job: &Job, stored: &mut Stored) -> io::Result<()> {
    // An unreadable source, or one that isn't a regular file (a folder, a
    // FIFO that would block, `/dev/zero` that would fill the disk), fails
    // before any folder is made. Checked before opening (opening a FIFO
    // blocks) and again on what was opened.
    let not_a_file = || io::Error::new(io::ErrorKind::InvalidInput, "not a regular file");
    let src = match &job.source {
        Source::Copy(p) => {
            if !fs::metadata(p)?.is_file() {
                return Err(not_a_file());
            }
            let f = File::open(p)?;
            if !f.metadata()?.is_file() {
                return Err(not_a_file());
            }
            Some(f)
        }
        Source::Bytes(_) => None,
    };
    make_folders(&job.dir, &mut stored.folders)?;
    let mut src = src;
    for n in 0..MAX_SUFFIX {
        let path = job.dir.join(numbered(&job.name, n));
        // A name seen taken is skipped without copying; the rename below
        // still refuses one taken in the meantime.
        if fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        let result = create_new(&path, |f| match (&job.source, src.as_mut()) {
            (Source::Bytes(b), _) => io::Write::write_all(f, b),
            (Source::Copy(_), Some(s)) => io::copy(s, f).map(|_| ()),
            (Source::Copy(_), None) => Err(io::Error::other("no source")),
        });
        match result {
            Ok(()) => {
                stored.files.push(path);
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                // Taken in the meantime: the copy read the source to its
                // end before the rename refused, so start it again.
                if let Some(s) = src.as_mut() {
                    io::Seek::rewind(s)?;
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Store every job, all or nothing (ED-18): if one fails, what the others
/// stored is removed again and the error says which job it was. Blocking:
/// run it off the main thread.
pub fn store_all(jobs: &[Job]) -> Result<Stored, (usize, io::Error)> {
    let mut stored = Stored::default();
    for (i, job) in jobs.iter().enumerate() {
        if let Err(e) = store_one(job, &mut stored) {
            stored.discard();
            return Err((i, e));
        }
    }
    // The folders it made are durable in their parents too.
    sync_parents(stored.folders.iter().map(PathBuf::as_path));
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: &str = "/v";

    fn folder(note: &str, setting: &str, json: Option<&str>) -> PathBuf {
        folder_for(Path::new(V), Path::new(note), setting, json)
    }

    #[test]
    fn the_default_is_the_vault_attachments_folder() {
        assert_eq!(
            folder("/v/Projects/Plan.md", "attachments", None),
            PathBuf::from("/v/attachments")
        );
        // A vault-relative note works the same.
        assert_eq!(
            folder("Projects/Plan.md", "attachments/", None),
            PathBuf::from("/v/attachments")
        );
        assert_eq!(
            folder("a.md", "media/img", None),
            PathBuf::from("/v/media/img")
        );
    }

    #[test]
    fn dot_slash_is_the_notes_own_folder() {
        assert_eq!(
            folder("/v/Projects/Plan.md", "./", None),
            PathBuf::from("/v/Projects")
        );
        assert_eq!(
            folder("/v/Projects/Plan.md", "./assets", None),
            PathBuf::from("/v/Projects/assets")
        );
        assert_eq!(
            folder("/v/Top.md", "./assets/", None),
            PathBuf::from("/v/assets")
        );
    }

    #[test]
    fn obsidians_setting_wins_when_it_has_one() {
        let json = r#"{"attachmentFolderPath": "Files", "alwaysUpdateLinks": true}"#;
        assert_eq!(
            folder("/v/A/n.md", "attachments", Some(json)),
            PathBuf::from("/v/Files")
        );
        let json = r#"{"attachmentFolderPath": "./"}"#;
        assert_eq!(
            folder("/v/A/n.md", "attachments", Some(json)),
            PathBuf::from("/v/A")
        );
        // "/" is Obsidian's "vault folder".
        let json = r#"{"attachmentFolderPath": "/"}"#;
        assert_eq!(
            folder("/v/A/n.md", "attachments", Some(json)),
            PathBuf::from("/v")
        );
        // No key, invalid JSON, or a non-string: the vault preference.
        for json in [r#"{}"#, "{not json", r#"{"attachmentFolderPath": 3}"#] {
            assert_eq!(
                folder("/v/A/n.md", "attachments", Some(json)),
                PathBuf::from("/v/attachments"),
                "{json}"
            );
        }
    }

    #[test]
    fn a_hidden_folder_setting_is_ignored() {
        for hidden in [".burrow/att", ".trash", "media/.obsidian", "./.hidden"] {
            assert_eq!(
                folder("/v/A/n.md", hidden, None),
                PathBuf::from("/v/attachments"),
                "{hidden}"
            );
        }
        let json = r#"{"attachmentFolderPath": ".obsidian/x"}"#;
        assert_eq!(
            folder("/v/A/n.md", "img", Some(json)),
            PathBuf::from("/v/img")
        );
    }

    #[test]
    fn a_setting_that_leaves_the_vault_is_ignored() {
        let json = r#"{"attachmentFolderPath": "../outside"}"#;
        assert_eq!(
            folder("/v/A/n.md", "img", Some(json)),
            PathBuf::from("/v/img")
        );
        assert_eq!(
            folder("/v/A/n.md", "./../up", None),
            PathBuf::from("/v/attachments")
        );
        assert_eq!(
            folder("/v/A/n.md", "a/../../b", None),
            PathBuf::from("/v/attachments")
        );
    }

    #[test]
    fn only_a_fixed_vault_folder_is_shared() {
        assert_eq!(
            shared_folder("attachments", None),
            Some(PathBuf::from("attachments"))
        );
        assert_eq!(shared_folder("./", None), None);
        assert_eq!(shared_folder("/", None), None);
        let json = r#"{"attachmentFolderPath": "./img"}"#;
        assert_eq!(shared_folder("attachments", Some(json)), None);
        let json = r#"{"attachmentFolderPath": "Media/Files"}"#;
        assert_eq!(
            shared_folder("attachments", Some(json)),
            Some(PathBuf::from("Media/Files"))
        );
    }

    #[test]
    fn pasted_names_and_obsidians_clash_suffix() {
        let name = pasted_image_name("20261128093000");
        assert_eq!(name, "Pasted image 20261128093000.png");
        assert_eq!(numbered(&name, 0), name);
        assert_eq!(numbered(&name, 1), "Pasted image 20261128093000 1.png");
        assert_eq!(numbered("report.tar.gz", 2), "report.tar 2.gz");
        assert_eq!(numbered("README", 1), "README 1");
        assert_eq!(numbered(".hidden", 1), ".hidden 1");
    }

    #[test]
    fn windows_hostile_names_are_made_safe() {
        assert_eq!(safe_file_name("a:b*c?.png"), "a-b-c-.png");
        assert_eq!(safe_file_name("q\"<x>|y\\z.pdf"), "q--x--y-z.pdf");
        assert_eq!(safe_file_name("tab\there.txt"), "tab-here.txt");
        assert_eq!(safe_file_name("trailing. . "), "trailing");
        assert_eq!(safe_file_name(".env"), "env");
        assert_eq!(safe_file_name("..."), "file");
        assert_eq!(safe_file_name("con.png"), "con_.png");
        assert_eq!(safe_file_name("NUL"), "NUL_");
        assert_eq!(safe_file_name("console.png"), "console.png");
        // Spaces, #, %, ( and non-ASCII are fine in a name.
        assert_eq!(
            safe_file_name("My café #2 (100%).png"),
            "My café #2 (100%).png"
        );
    }

    #[test]
    fn image_links_are_relative_to_the_note_and_encoded() {
        let link = |note: &str, target: &str| link_text(Path::new(note), Path::new(target));
        assert_eq!(
            link(
                "/v/Projects/Plan.md",
                "/v/attachments/Pasted image 20261128093000.png"
            ),
            "![](<../attachments/Pasted%20image%2020261128093000.png>)"
        );
        assert_eq!(
            link("/v/n.md", "/v/attachments/a.PNG"),
            "![](<attachments/a.PNG>)"
        );
        assert_eq!(link("/v/A/B/n.md", "/v/A/B/x.jpg"), "![](<x.jpg>)");
        assert_eq!(link("/v/A/B/n.md", "/v/C/x.webp"), "![](<../../C/x.webp>)");
        // `#`, `%` and `(` are encoded; non-ASCII stays readable (LINK-06).
        assert_eq!(
            link("/v/n.md", "/v/img/café #2 (100%).png"),
            "![](<img/café%20%232%20%28100%25%29.png>)"
        );
        // A path given with `..` is worked out first.
        assert_eq!(link("/v/A/../A/n.md", "/v/A/sub/../x.png"), "![](<x.png>)");
    }

    #[test]
    fn other_files_are_named_links() {
        let link = |note: &str, target: &str| link_text(Path::new(note), Path::new(target));
        assert_eq!(
            link("/v/A/n.md", "/v/attachments/Q3 report.pdf"),
            "[Q3 report.pdf](<../attachments/Q3%20report.pdf>)"
        );
        assert_eq!(
            link("/v/n.md", "/v/files/[draft] notes.txt"),
            r"[\[draft\] notes.txt](<files/%5Bdraft%5D%20notes.txt>)"
        );
        assert_eq!(
            link("/v/n.md", "/v/Other note.md"),
            "[Other note.md](<Other%20note.md>)"
        );
    }

    #[test]
    fn images_go_on_lines_of_their_own() {
        let links = vec!["![](<a.png>)".to_string(), "![](<b.png>)".to_string()];
        let one = &links[..1];
        let at = |line, col, links: &[String]| insertion(None, line, col, links, "\n", false);
        assert_eq!(at("", 0, one), (0, "![](<a.png>)".into()));
        assert_eq!(
            insertion(None, "", 0, &links, "\r\n", false),
            (0, "![](<a.png>)\r\n![](<b.png>)".into())
        );
        assert_eq!(at("text", 0, one), (0, "![](<a.png>)\n".into()));
        assert_eq!(at("text", 2, one), (4, "\n![](<a.png>)".into()));
        assert_eq!(at("text", 4, one), (4, "\n![](<a.png>)".into()));
    }

    #[test]
    fn a_blank_line_is_filled_from_column_0_unless_in_a_list() {
        let one = ["![](<a.png>)".to_string()];
        // Four spaces or a tab of indent would make the link a code block.
        assert_eq!(
            insertion(Some("Text."), "    ", 4, &one, "\n", false),
            (0, "![](<a.png>)".into())
        );
        assert_eq!(
            insertion(None, "\t", 1, &one, "\n", false),
            (0, "![](<a.png>)".into())
        );
        // Under a list item the indent keeps it in the item.
        for prev in [
            "- item",
            "  * item",
            "+ x",
            "1. one",
            "12) twelve",
            "- [ ] task",
            "-",
        ] {
            assert_eq!(
                insertion(Some(prev), "    ", 4, &one, "\n", false),
                (4, "![](<a.png>)".into()),
                "{prev}"
            );
        }
        for prev in ["-item", "1.5 litres", "**bold**", ""] {
            assert_eq!(
                insertion(Some(prev), "  ", 2, &one, "\n", false),
                (0, "![](<a.png>)".into()),
                "{prev}"
            );
        }
    }

    #[test]
    fn other_files_go_in_at_the_point_like_typed_text() {
        let links = vec![
            "[a.pdf](<a.pdf>)".to_string(),
            "[b.txt](<b.txt>)".to_string(),
        ];
        assert_eq!(
            insertion(None, "See the quote.", 8, &links[..1], "\n", true),
            (8, "[a.pdf](<a.pdf>)".into())
        );
        assert_eq!(
            insertion(None, "ab", 9, &links, "\r\n", true),
            (2, "[a.pdf](<a.pdf>)\r\n[b.txt](<b.txt>)".into())
        );
    }

    #[test]
    fn inside_the_vault_lexically_or_through_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        fs::create_dir_all(vault.join("img")).unwrap();
        fs::write(vault.join("img/a.png"), b"x").unwrap();
        assert_eq!(
            in_vault(&vault, &vault.join("img/../img/a.png")),
            Some(vault.join("img/a.png"))
        );
        let outside = dir.path().join("out.png");
        fs::write(&outside, b"x").unwrap();
        assert_eq!(in_vault(&vault, &outside), None);
        // The same vault, reached through a link to it.
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&vault, &link).unwrap();
        assert_eq!(
            in_vault(&vault, &link.join("img/a.png")),
            Some(vault.join("img/a.png"))
        );
        assert_eq!(
            in_vault(&link, &vault.join("img/a.png")),
            Some(link.join("img/a.png"))
        );
    }

    #[test]
    fn storing_creates_the_folder_and_never_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let att = dir.path().join("vault/attachments");
        let src = dir.path().join("Photo.jpg");
        fs::write(&src, b"jpeg bytes").unwrap();
        let jobs = vec![
            Job {
                source: Source::Bytes(b"png".to_vec()),
                dir: att.clone(),
                name: "Pasted image 1.png".into(),
            },
            Job {
                source: Source::Bytes(b"png 2".to_vec()),
                dir: att.clone(),
                name: "Pasted image 1.png".into(),
            },
            Job {
                source: Source::Copy(src.clone()),
                dir: att.clone(),
                name: "Photo.jpg".into(),
            },
        ];
        let stored = store_all(&jobs).unwrap();
        assert_eq!(
            stored.files,
            vec![
                att.join("Pasted image 1.png"),
                att.join("Pasted image 1 1.png"),
                att.join("Photo.jpg"),
            ]
        );
        assert_eq!(
            fs::read(att.join("Pasted image 1 1.png")).unwrap(),
            b"png 2"
        );
        assert_eq!(fs::read(att.join("Photo.jpg")).unwrap(), b"jpeg bytes");
        // Copied, never moved.
        assert!(src.exists());
        // Again: the copy gets a suffix and the first is untouched.
        let again = store_all(&jobs[2..]).unwrap();
        assert_eq!(again.files, vec![att.join("Photo 1.jpg")]);
        assert_eq!(fs::read(att.join("Photo 1.jpg")).unwrap(), b"jpeg bytes");
    }

    #[test]
    fn a_failure_takes_back_everything() {
        let dir = tempfile::tempdir().unwrap();
        let att = dir.path().join("vault/new/attachments");
        let jobs = vec![
            Job {
                source: Source::Bytes(b"png".to_vec()),
                dir: att.clone(),
                name: "a.png".into(),
            },
            Job {
                source: Source::Copy(dir.path().join("missing.pdf")),
                dir: att.clone(),
                name: "missing.pdf".into(),
            },
        ];
        let (i, e) = store_all(&jobs).unwrap_err();
        assert_eq!(i, 1);
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        // The first file and the folders made for it are gone again.
        assert!(!dir.path().join("vault").exists());
    }

    #[test]
    fn a_folder_cannot_be_copied() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("folder");
        fs::create_dir(&src).unwrap();
        let att = dir.path().join("attachments");
        let jobs = vec![Job {
            source: Source::Copy(src),
            dir: att.clone(),
            name: "folder".into(),
        }];
        let (_, e) = store_all(&jobs).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
        assert!(!att.exists());
    }

    #[test]
    fn a_fifo_or_device_is_refused_without_reading() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("pipe");
        let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        // SAFETY: a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let att = dir.path().join("attachments");
        for src in [fifo, PathBuf::from("/dev/zero")] {
            let jobs = vec![Job {
                source: Source::Copy(src.clone()),
                dir: att.clone(),
                name: "x".into(),
            }];
            // Returns at once: a FIFO is never opened, /dev/zero never read.
            let (_, e) = store_all(&jobs).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{src:?}");
            assert!(!att.exists());
        }
    }
}
```
Run `cargo test -q -p burrow-core --lib attach`: 18 passed.

- [ ] **Step 3: `LiveView::pos_at` (G1/G2-safe hit-testing)**

In `crates/burrow/src/editor/view.rs`, after `pos_rect`:
```rust
    /// The position a pointer at (x, y), in the view's widget coordinates,
    /// points at (ED-18's drop position), found with Burrow's own
    /// hit-testing (§6.1 G1, G2): `line_at_y` takes no x position, display
    /// lines are stepped with `forward_display_line`, and each character's
    /// place comes from `cursor_locations`. GTK's `get_iter_at_location` is
    /// never called. The display line of the buffer line nearest in y is
    /// found first, so a long wrapped paragraph costs one walk of one display
    /// line; of its places (each visible character's start, and its end) the
    /// nearest in x wins. Places inside hidden text don't count, so a drop
    /// never lands in hidden syntax.
    pub fn pos_at(&self, x: f64, y: f64) -> Pos {
        let (bx, by) =
            self.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
        let (mut it, _) = self.line_at_y(by);
        it.set_line_offset(0);
        let line = it.line();
        let dy = |r: gdk::Rectangle| {
            if by < r.y() {
                r.y() - by
            } else {
                (by - (r.y() + r.height())).max(0)
            }
        };
        // The display line nearest in y: its start.
        let mut row = it;
        let mut best_dy = dy(self.pos_rect(&it));
        loop {
            let mut next = it;
            if !self.forward_display_line(&mut next) || next.line() != line || next <= it {
                break;
            }
            it = next;
            let d = dy(self.pos_rect(&it));
            if d < best_dy {
                (best_dy, row) = (d, it);
            }
            if d > best_dy {
                break; // past the pointer: rows only get further away
            }
        }
        let mut row_end = row;
        if !row_end.ends_line() {
            self.forward_display_line_end(&mut row_end);
        }
        let hidden = |it: &gtk::TextIter| {
            it.tags()
                .iter()
                .any(|t| t.is_invisible_set() && t.is_invisible())
        };
        let mut best: Option<(i32, Pos)> = None;
        let mut it = row;
        loop {
            let at_end = it >= row_end || it.ends_line();
            if at_end || !hidden(&it) {
                let d = (bx - self.pos_rect(&it).x()).abs();
                if best.is_none_or(|(k, _)| d < k) {
                    best = Some((d, Pos::new(line, it.line_index())));
                }
            }
            if at_end || !it.forward_char() || it.line() != line {
                break;
            }
        }
        best.map_or(Pos::new(line, 0), |(_, p)| p)
    }
```

- [ ] **Step 4: the editor side**

Create `crates/burrow/src/editor/attach.rs`:
```rust
//! Pasted and dropped images and files (spec ED-18, §20 "Decided while
//! planning milestone 7"): the editor's side. The rules (where, what name,
//! which link) are `burrow_core::attach`.
//!
//! - **Drop:** a capture-phase `GtkDropTarget` for file lists, ahead of
//!   GtkTextView's own text drop target, maps the drop point with
//!   `LiveView::pos_at` (§6.1 G2), never `get_iter_at_location`.
//! - **Paste:** Ctrl+V of file URIs acts as a drop at the cursor; image data
//!   with no text beside it is saved as `Pasted image YYYYMMDDHHMMSS.png`.
//!   Plain text pastes as before.
//! - **Placement (§20):** images go on lines of their own (ED-11); links
//!   to other files are inline Markdown and go in at the point, like typed
//!   text. A dropped URI that isn't a local file goes in as text.
//! - **Storing** runs off the main thread, all or nothing; then the links go
//!   in as one undo step where the drop or paste was (marks follow edits
//!   made meanwhile). A failure is a toast, and nothing is inserted.

use super::{Inner, LiveEditor, to_pos};
use crate::i18n::{gettext, gettext_f};
use burrow_core::attach::{self, Job, Source, Stored};
use burrow_core::markdown::Pos;
use relm4::gtk::{self, gdk, gio, glib, prelude::*};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

/// Where a note's attachments go and what links are relative to (the pane
/// knows the vault; the developer modes make one up).
#[derive(Clone, Debug)]
pub struct AttachTarget {
    /// The vault's folder.
    pub vault: PathBuf,
    /// The note's file, absolute.
    pub note: PathBuf,
    /// The attachments folder for the note (`attach::folder_for`).
    pub folder: PathBuf,
}

/// Asked at each paste or drop, and again when the links go in (the note
/// may have moved meanwhile).
pub type TargetFn = Box<dyn Fn() -> Option<AttachTarget>>;
type NoticeFn = Rc<dyn Fn(String)>;

/// The editor's attachment hooks.
#[derive(Default)]
pub(super) struct Attach {
    target: RefCell<Option<TargetFn>>,
    notice: RefCell<Option<NoticeFn>>,
}

/// One thing to put in, in order.
enum Item {
    /// A file already in the vault: linked in place.
    InVault(PathBuf),
    /// The next stored file.
    Stored,
    /// A dropped URI that isn't a local file (a web link dragged from a
    /// browser): inserted as text, as GTK's text drop would have.
    Text(String),
}

/// What the worker stores: a job, or pasted image data, encoded there as
/// PNG (a 4K screenshot takes about 100 ms to encode).
enum Pending {
    Job(Job),
    Png {
        texture: gdk::Texture,
        dir: PathBuf,
        name: String,
    },
}

impl Pending {
    fn into_job(self) -> Job {
        match self {
            Pending::Job(j) => j,
            Pending::Png { texture, dir, name } => Job {
                source: Source::Bytes(texture.save_to_png_bytes().to_vec()),
                dir,
                name,
            },
        }
    }
}

/// Where the links go: the drop point, or the paste's selection (replaced).
struct Spot {
    start: gtk::TextMark,
    end: gtk::TextMark,
}

/// The name a file is called in messages.
fn display_name(f: &gio::File) -> String {
    f.basename()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| f.uri().to_string())
}

/// Whether a file-list drop target with `formats` takes a drag offering
/// `offered` with `actions` (ED-18): GTK's own check, kept when `accept` is
/// overridden, so dragged text still reaches GtkTextView's string target.
/// `offered` gets the types its MIME types deserialize to, as a `GdkDrop`'s
/// formats already have (`text/uri-list` gives `GdkFileList`; `text/plain`
/// doesn't).
pub fn takes_drop(
    formats: &gdk::ContentFormats,
    offered: &gdk::ContentFormats,
    actions: gdk::DragAction,
) -> bool {
    formats.match_(&offered.clone().union_deserialize_types())
        && actions.contains(gdk::DragAction::COPY)
}

impl LiveEditor {
    /// ED-18: where attachments go, asked at each paste or drop. Without
    /// one, nothing is attached.
    pub fn set_attach_target(&self, f: TargetFn) {
        *self.inner.attach.target.borrow_mut() = Some(f);
    }

    /// ED-18: `f` shows a message (a toast) when an attachment fails.
    pub fn connect_attach_notice(&self, f: impl Fn(String) + 'static) {
        *self.inner.attach.notice.borrow_mut() = Some(Rc::new(f));
    }

    /// ED-18: attach `files` at the cursor, as a drop there would: files
    /// outside the vault are copied into the attachments folder, files
    /// inside it are linked in place, one link per line, as one undo step.
    /// The insert menu's Image… (ED-13) calls this with the chosen file.
    pub fn attach_files(&self, files: &[gio::File]) {
        let spot = self.inner.cursor_spot(false);
        self.inner.attach_files_at(files, spot);
    }
}

impl Inner {
    fn weak(&self) -> Weak<Inner> {
        self.me.borrow().clone()
    }

    fn attach_target(&self) -> Option<AttachTarget> {
        self.attach.target.borrow().as_ref().and_then(|f| f())
    }

    fn attach_notice(&self, text: String) {
        eprintln!("burrow: {text}");
        let f = self.attach.notice.borrow().clone();
        if let Some(f) = f {
            f(text);
        }
    }

    /// Marks at `at` that stay put while the store runs.
    fn spot_at(&self, at: Pos) -> Spot {
        let it = self.iter(at);
        Spot {
            start: self.buffer.create_mark(None, &it, true),
            end: self.buffer.create_mark(None, &it, false),
        }
    }

    /// The cursor, or with `selection` the selection a paste replaces.
    fn cursor_spot(&self, selection: bool) -> Spot {
        let b = &self.buffer;
        let (s, e) = match b.selection_bounds() {
            Some((s, e)) if selection => (s, e),
            _ => {
                let i = b.iter_at_mark(&b.get_insert());
                (i, i)
            }
        };
        Spot {
            start: b.create_mark(None, &s, true),
            end: b.create_mark(None, &e, false),
        }
    }

    fn drop_spot(&self, spot: &Spot) {
        self.buffer.delete_mark(&spot.start);
        self.buffer.delete_mark(&spot.end);
    }

    /// The capture-phase drop target for file lists (ED-18), and the paste
    /// handler. Called once from `LiveEditor::new`.
    pub(super) fn install_attach(self: &Rc<Self>) {
        // §6.1 G2: GtkTextView's own drop target takes strings (dragged
        // text) and maps the point with `gtk_text_layout_get_iter_at_pixel`,
        // safe only while G11 holds. This one comes first, in the capture
        // phase, so a file drop never reaches it, and maps the point itself.
        let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        target.set_propagation_phase(gtk::PropagationPhase::Capture);
        let w = Rc::downgrade(self);
        // Overriding `accept` replaces GTK's format and action check: keep
        // it, or this target would take dragged text too and drop nothing.
        target.connect_accept(move |t, drop| {
            w.upgrade().is_some_and(|i| i.view.is_editable())
                && t.formats()
                    .is_some_and(|f| takes_drop(&f, &drop.formats(), drop.actions()))
        });
        let w = Rc::downgrade(self);
        target.connect_drop(move |_, value, x, y| {
            let (Some(i), Ok(list)) = (w.upgrade(), value.get::<gdk::FileList>()) else {
                return false;
            };
            let at = i.view.pos_at(x, y);
            let spot = i.spot_at(at);
            i.attach_files_at(&list.files(), spot);
            true
        });
        self.view.add_controller(target);

        let w = Rc::downgrade(self);
        self.view.connect_paste_clipboard(move |v| {
            if let Some(i) = w.upgrade()
                && i.paste_attachment()
            {
                v.stop_signal_emission_by_name("paste-clipboard");
            }
        });
    }

    /// Ctrl+V (ED-18): file URIs on the clipboard attach at the cursor;
    /// image data with no text beside it is saved as a pasted image. False
    /// leaves the paste to GTK (plain text, and anything else).
    fn paste_attachment(&self) -> bool {
        if !self.view.is_editable() {
            return false;
        }
        let cb = self.view.clipboard();
        let formats = cb.formats();
        let has_text = formats.contains_type(glib::Type::STRING)
            || formats.contain_mime_type("text/plain")
            || formats.contain_mime_type("text/plain;charset=utf-8");
        let can = formats.union_deserialize_types();
        let w = self.weak();
        if can.contains_type(gdk::FileList::static_type()) {
            let spot = self.cursor_spot(true);
            glib::spawn_future_local(async move {
                let value = cb
                    .read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT)
                    .await;
                let Some(i) = w.upgrade() else { return };
                let files = value
                    .ok()
                    .and_then(|v| v.get::<gdk::FileList>().ok())
                    .map(|l| l.files())
                    .unwrap_or_default();
                // URIs that aren't local files (a web address copied as a
                // URI list): paste the text as GTK would have.
                if files.is_empty() || files.iter().any(|f| f.path().is_none()) {
                    i.drop_spot(&spot);
                    // Task 4: route this through its paste function, so a URL
                    // over a selection and the line-ending rule apply here too.
                    i.buffer.paste_clipboard(&cb, None, i.view.is_editable());
                    return;
                }
                i.attach_files_at(&files, spot);
            });
            return true;
        }
        if !has_text && can.contains_type(gdk::Texture::static_type()) {
            let spot = self.cursor_spot(true);
            glib::spawn_future_local(async move {
                let texture = cb.read_texture_future().await;
                let Some(i) = w.upgrade() else { return };
                match texture {
                    Ok(Some(t)) => i.attach_texture(t, spot),
                    _ => {
                        i.drop_spot(&spot);
                        i.attach_notice(gettext("Couldn't paste the image"));
                    }
                }
            });
            return true;
        }
        false
    }

    /// Pasted image data (ED-18): saved as PNG under
    /// `Pasted image YYYYMMDDHHMMSS.png`, encoded off the main thread.
    fn attach_texture(&self, texture: gdk::Texture, spot: Spot) {
        let Some(t) = self.attach_target() else {
            self.drop_spot(&spot);
            return;
        };
        let stamp = glib::DateTime::now_local()
            .and_then(|d| d.format("%Y%m%d%H%M%S"))
            .map(|s| s.to_string())
            .unwrap_or_default();
        let job = Pending::Png {
            texture,
            dir: t.folder,
            name: attach::pasted_image_name(&stamp),
        };
        self.store_and_link(vec![Item::Stored], vec![job], vec![String::new()], spot);
    }

    /// Attach `files` at `spot` (ED-18, §20): outside the vault, copied into
    /// the attachments folder under a Windows-safe name; inside, linked in
    /// place. A URI that isn't a local file goes in as text.
    fn attach_files_at(&self, files: &[gio::File], spot: Spot) {
        if files.is_empty() || !self.view.is_editable() {
            self.drop_spot(&spot);
            return;
        }
        let Some(t) = self.attach_target() else {
            self.drop_spot(&spot);
            return;
        };
        let mut items = Vec::with_capacity(files.len());
        let (mut jobs, mut names) = (Vec::new(), Vec::new());
        for f in files {
            let Some(path) = f.path() else {
                items.push(Item::Text(f.uri().to_string()));
                continue;
            };
            let name = display_name(f);
            match attach::in_vault(&t.vault, &path) {
                // A name that isn't UTF-8 can't be written in a link that
                // finds it again.
                Some(inside) if inside.to_str().is_none() => {
                    self.drop_spot(&spot);
                    self.attach_notice(gettext_f("Couldn't attach “{name}”", &[("name", &name)]));
                    return;
                }
                Some(inside) => items.push(Item::InVault(inside)),
                None => {
                    items.push(Item::Stored);
                    jobs.push(Pending::Job(Job {
                        source: Source::Copy(path),
                        dir: t.folder.clone(),
                        name: attach::safe_file_name(&name),
                    }));
                    names.push(name);
                }
            }
        }
        self.store_and_link(items, jobs, names, spot);
    }

    /// Store `jobs` off the main thread, then put `items` in. `names` are
    /// the jobs' names for messages (empty: a pasted image).
    fn store_and_link(&self, items: Vec<Item>, jobs: Vec<Pending>, names: Vec<String>, spot: Spot) {
        let w = self.weak();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let jobs: Vec<Job> = jobs.into_iter().map(Pending::into_job).collect();
                attach::store_all(&jobs)
            })
            .await
            .unwrap_or_else(|_| Err((0, std::io::Error::other("the copy stopped"))));
            let Some(i) = w.upgrade() else {
                // The note went meanwhile: nothing links to the files.
                if let Ok(stored) = result {
                    stored.discard();
                }
                return;
            };
            match result {
                Ok(stored) => i.link_stored(items, stored, spot),
                Err((n, e)) => {
                    i.drop_spot(&spot);
                    let name = names.get(n).cloned().unwrap_or_default();
                    eprintln!("burrow: can't attach {name:?}: {e}");
                    i.attach_notice(if name.is_empty() {
                        gettext("Couldn't save the pasted image")
                    } else {
                        gettext_f("Couldn't attach “{name}”", &[("name", &name)])
                    });
                }
            }
        });
    }

    /// The files are stored: put one link (or text) per item at `spot`.
    fn link_stored(&self, items: Vec<Item>, stored: Stored, spot: Spot) {
        let target = self.attach_target().filter(|_| self.view.is_editable());
        let Some(t) = target else {
            stored.discard();
            self.drop_spot(&spot);
            return;
        };
        let mut files = stored.files.iter();
        let mut image = false;
        let mut lines = Vec::with_capacity(items.len());
        for it in &items {
            let path = match it {
                Item::InVault(p) => Some(p),
                Item::Stored => files.next(),
                Item::Text(uri) => {
                    lines.push(uri.clone());
                    None
                }
            };
            if let Some(p) = path {
                image |= burrow_core::vault::is_image_path(p);
                lines.push(attach::link_text(&t.note, p));
            }
        }
        self.insert_links(&spot, &lines, !image);
        self.drop_spot(&spot);
    }

    /// Put `links` at `spot` (`attach::insertion`: at the point when
    /// `inline`, else on lines of their own), as one undo step, and the
    /// cursor after them.
    fn insert_links(&self, spot: &Spot, links: &[String], inline: bool) {
        let b = &self.buffer;
        b.begin_user_action();
        let (mut s, mut e) = (b.iter_at_mark(&spot.start), b.iter_at_mark(&spot.end));
        if s != e {
            b.delete(&mut s, &mut e);
        }
        let mut at = to_pos(&b.iter_at_mark(&spot.start));
        // ED-05: never into hidden front matter.
        if let Some(fm) = self.hidden_front_matter()
            && at < fm.end
        {
            at = fm.end;
        }
        let line_text = |line: i32| {
            let start = self.iter(Pos::new(line, 0));
            let mut end = start;
            if !end.ends_line() {
                end.forward_to_line_end();
            }
            b.text(&start, &end, true).to_string()
        };
        let line = line_text(at.line);
        let prev = (at.line > 0).then(|| line_text(at.line - 1));
        // "\n": the insert handler converts it to the note's ending (FILE-01).
        let (col, text) = attach::insertion(
            prev.as_deref(),
            &line,
            at.col.max(0) as usize,
            links,
            "\n",
            inline,
        );
        let mut it = self.iter(Pos::new(at.line, col as i32));
        let after = b.create_mark(None, &it, false);
        b.insert(&mut it, &text);
        b.end_user_action();
        b.place_cursor(&b.iter_at_mark(&after));
        b.delete_mark(&after);
        self.view.scroll_mark_onscreen(&b.get_insert());
        self.view.grab_focus();
    }
}
```
In `crates/burrow/src/editor/mod.rs`:
```diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index 4b66dfd..328e73e 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -3,6 +3,7 @@
 //! The buffer always holds exactly the file's text (ED-01). Styling is tags;
 //! syntax hides with an invisible tag unless its element is active (ED-03).
 
+pub mod attach;
 pub mod complete;
 pub mod find;
 pub mod images;
@@ -172,6 +173,8 @@ struct Inner {
     /// ED-21: find in note owns the matches drawn: it moves them with the
     /// edits and finds them again, so an edit doesn't clear them.
     find_active: Cell<bool>,
+    /// ED-18: pasted and dropped attachments.
+    attach: attach::Attach,
 }
 
 impl Inner {
@@ -262,9 +265,11 @@ impl LiveEditor {
             front_warning,
             front_warning_at: Cell::new(None),
             find_active: Cell::new(false),
+            attach: attach::Attach::default(),
         });
         *inner.me.borrow_mut() = Rc::downgrade(&inner);
         inner.install_completion();
+        inner.install_attach();
         inner.apply_palette();
 
         // §6.1 G5: overlays never get clicks, so hit-test them here, before
```
`cargo build -p burrow` warns that `attach_files` and the setters are unused
until Step 5.

- [ ] **Step 5: the pane: target, toast, `Pane::attach_files`**

```diff
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index b72b1fe..090f698 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -15,12 +15,14 @@ use crate::app::probe;
 use crate::app::vault::{Vault, WeakVault};
 use crate::app::{follow, suggest};
 use crate::editor::LiveEditor;
+use crate::editor::attach::AttachTarget;
 use crate::editor::complete::Source;
 use crate::editor::images::Located;
 use crate::editor::links::{Follow, LinkState};
 use crate::i18n::gettext;
 use crate::note_header::{NoteHeader, TitleEvent};
 use crate::properties::{self, Lookup, PropEdit, PropertiesBlock, Refusal};
+use burrow_core::attach;
 use burrow_core::doc::{DiskStep, NoteDoc, Opened, ReadOnly, SaveStep, open_note};
 use burrow_core::frontmatter::edit::EditError;
 use burrow_core::frontmatter::types::TypesError;
@@ -31,7 +33,7 @@ use burrow_core::markdown::{Pos, Range};
 use burrow_core::search::{self, Query};
 use burrow_core::title::is_empty_note;
 use relm4::adw;
-use relm4::gtk::{self, gdk, glib, prelude::*};
+use relm4::gtk::{self, gdk, gio, glib, prelude::*};
 use std::cell::{Cell, RefCell};
 use std::io;
 use std::path::{Path, PathBuf};
@@ -422,6 +424,34 @@ fn install_resolvers(editor: &LiveEditor, vault: &Vault, from: &Rc<RefCell<PathB
     }));
 }
 
+/// ED-18: the editor asks where a pasted or dropped attachment goes, at
+/// each paste or drop: the vault preference, or `.obsidian/app.json`'s
+/// setting, read then so a change made in Obsidian counts. The vault is
+/// held weakly (see `install_resolvers`); failures go to the window's toast.
+fn install_attach(
+    editor: &LiveEditor,
+    vault: &Vault,
+    from: &Rc<RefCell<PathBuf>>,
+    on_toast: &Rc<dyn Fn(String)>,
+) {
+    let (weak, note) = (vault.downgrade(), from.clone());
+    editor.set_attach_target(Box::new(move || {
+        let vault = weak.upgrade()?;
+        let root = vault.root();
+        let note = root.join(&*note.borrow());
+        let app_json = std::fs::read_to_string(root.join(".obsidian").join("app.json")).ok();
+        let setting = vault.settings().attachment_folder;
+        let folder = attach::folder_for(&root, &note, &setting, app_json.as_deref());
+        Some(AttachTarget {
+            vault: root,
+            note,
+            folder,
+        })
+    }));
+    let toast = on_toast.clone();
+    editor.connect_attach_notice(move |text| toast(text));
+}
+
 /// NOTE-02: asks the window where a new note goes. Set after the pane is
 /// made; until then (and if the window is gone) the vault root.
 type NoteFolder = Rc<RefCell<Option<Box<dyn Fn() -> PathBuf>>>>;
@@ -688,6 +718,7 @@ impl Pane {
                 margin.sync_top_margin_for(parsed);
             });
             let on_toast: Rc<dyn Fn(String)> = Rc::new(on_toast);
+            install_attach(editor, vault, &link_from, &on_toast);
             install_property_lookup(&properties, vault, &link_from, &follow, &tag, &note_folder);
             properties.set_title_widget(header.title());
             // Weak: the header holds this handler, and the block lives in it.
@@ -995,6 +1026,15 @@ impl Pane {
         }
     }
 
+    /// ED-18: attach `files` to the note at the cursor (the insert menu's
+    /// Image…). A plain, too-large note takes none.
+    #[allow(dead_code, reason = "the insert menu's Image… (Task 1) calls it")]
+    pub fn attach_files(&self, files: &[gio::File]) {
+        if let Body::Live(e) = &self.body {
+            e.attach_files(files);
+        }
+    }
+
     /// The note was renamed or moved (Task 10, Task 11).
     pub fn set_rel(&mut self, vault: &Vault, rel: &Path) {
         self.rel = rel.to_path_buf();
```

- [ ] **Step 6: the sidebar rule, test first**

Add the two tests (in `sidebar.rs`'s `mod tests`, before
`remove_takes_a_folders_subtree`); they fail to compile (`set_attachments`).
Then the `TreeStore` changes, and the call at vault open:
```diff
diff --git a/crates/burrow/src/app/sidebar.rs b/crates/burrow/src/app/sidebar.rs
index c2d02f1..5c94187 100644
--- a/crates/burrow/src/app/sidebar.rs
+++ b/crates/burrow/src/app/sidebar.rs
@@ -147,6 +147,12 @@ struct TreeInner {
     root: gio::ListStore,
     /// Every row by its path, so lookups don't walk the tree.
     index: RefCell<HashMap<PathBuf, SidebarItem>>,
+    /// ED-18, §20: the vault's attachments folder, left out of the tree
+    /// while it holds no notes.
+    attachments: RefCell<Option<PathBuf>>,
+    /// The attachments folder's row while it is left out: in `index` (what
+    /// is made in it still finds its store) but in no store.
+    parked: RefCell<Option<SidebarItem>>,
 }
 
 /// The vault's tree, shared by every window of the vault (main thread only).
@@ -160,6 +166,8 @@ impl TreeStore {
         let tree = TreeStore(Rc::new(TreeInner {
             root: gio::ListStore::new::<SidebarItem>(),
             index: RefCell::new(HashMap::new()),
+            attachments: RefCell::new(None),
+            parked: RefCell::new(None),
         }));
         // The scan lists a folder before what is in it.
         for e in entries {
@@ -176,6 +184,70 @@ impl TreeStore {
         };
     }
 
+    /// ED-18, §20 (milestone 3): `rel` is the vault's attachments folder
+    /// (`attach::shared_folder`; None when attachments go beside each
+    /// note). It is left out of the tree while it holds no notes, and shows
+    /// again when one appears, as the watcher reports.
+    pub fn set_attachments(&self, rel: Option<PathBuf>) {
+        *self.0.attachments.borrow_mut() = rel;
+        self.sync_attachments();
+    }
+
+    /// Whether a change at `rel` can change what the attachments rule
+    /// shows: it is at, in or above the attachments folder, or the parked
+    /// row's place now (moved with its parent). Only those changes scan the
+    /// index, so a bulk watcher batch elsewhere costs nothing here.
+    fn touches_attachments(&self, rel: &Path) -> bool {
+        let related = |a: &Path| a.starts_with(rel) || rel.starts_with(a);
+        self.0.attachments.borrow().as_deref().is_some_and(related)
+            || self
+                .0
+                .parked
+                .borrow()
+                .as_ref()
+                .is_some_and(|i| related(&i.rel()))
+    }
+
+    /// Park or unpark the attachments folder's row, as the rule says now.
+    fn sync_attachments(&self) {
+        let att = self.0.attachments.borrow().clone();
+        let has_notes = |a: &Path| {
+            self.0
+                .index
+                .borrow()
+                .iter()
+                .any(|(p, i)| p.starts_with(a) && !i.is_folder())
+        };
+        // A parked row that is no longer the empty attachments folder (it
+        // moved, or a note appeared in it) goes back into its folder.
+        let parked = self.0.parked.borrow().clone();
+        if let Some(item) = parked {
+            let rel = item.rel();
+            let gone = self.item(&rel).is_none_or(|i| i != item);
+            if gone || att.as_deref() != Some(rel.as_path()) || has_notes(&rel) {
+                *self.0.parked.borrow_mut() = None;
+                if !gone && let Some(store) = self.store_for(&rel) {
+                    store.insert_sorted(&item, item_cmp);
+                }
+            } else {
+                return;
+            }
+        }
+        let Some(att) = att else { return };
+        let Some(item) = self.item(&att).filter(SidebarItem::is_folder) else {
+            return;
+        };
+        if has_notes(&att) {
+            return;
+        }
+        if let Some(store) = self.store_for(&att)
+            && let Some(pos) = store.find(&item)
+        {
+            store.remove(pos);
+        }
+        *self.0.parked.borrow_mut() = Some(item);
+    }
+
     /// The root folder's children.
     pub fn root(&self) -> &gio::ListStore {
         &self.0.root
@@ -266,6 +338,9 @@ impl TreeStore {
                 self.add_entry(e);
             }
         }
+        if self.touches_attachments(rel) {
+            self.sync_attachments();
+        }
     }
 
     /// Forget `rel` and, for a folder, everything in it.
@@ -277,6 +352,9 @@ impl TreeStore {
             store.remove(pos);
         }
         self.0.index.borrow_mut().retain(|p, _| !p.starts_with(rel));
+        if self.touches_attachments(rel) {
+            self.sync_attachments();
+        }
     }
 
     /// `from` is now `to` (a rename or a move). The row keeps its object, and
@@ -318,7 +396,15 @@ impl TreeStore {
             i.set_rel(&new);
             self.0.index.borrow_mut().insert(new, i);
         }
-        store.insert_sorted(&item, item_cmp);
+        // A parked attachments folder moved with its parent stays out of
+        // every store until `sync_attachments` puts it back.
+        let parked = self.0.parked.borrow().as_ref() == Some(&item);
+        if !parked {
+            store.insert_sorted(&item, item_cmp);
+        }
+        if self.touches_attachments(from) || self.touches_attachments(to) {
+            self.sync_attachments();
+        }
     }
 }
 
@@ -1960,6 +2046,54 @@ mod tests {
         assert!(!t.contains(Path::new("Nowhere/x.md")));
     }
 
+    #[test]
+    fn the_attachments_folder_shows_only_while_it_holds_notes() {
+        let tmp = tempfile::tempdir().unwrap();
+        let root = tmp.path();
+        let t = TreeStore::new(&[dir("attachments"), dir("attachments/old"), note("a.md")]);
+        t.set_attachments(Some(PathBuf::from("attachments")));
+        assert_eq!(names(t.root()), ["a"]);
+        // Still known: what the watcher reports in it finds its folder.
+        assert!(t.contains(Path::new("attachments")));
+        t.insert(root, Path::new("attachments/pic.png"), false);
+        assert_eq!(names(t.root()), ["a"]);
+        // A note in it, at any depth, shows it again; it goes once more
+        // when the note does.
+        t.insert(root, Path::new("attachments/old/Kept.md"), false);
+        assert_eq!(names(t.root()), ["attachments", "a"]);
+        assert_eq!(names(&children_of(&t, "attachments/old")), ["Kept"]);
+        t.remove(Path::new("attachments/old/Kept.md"));
+        assert_eq!(names(t.root()), ["a"]);
+        // Without the rule it shows.
+        t.set_attachments(None);
+        assert_eq!(names(t.root()), ["attachments", "a"]);
+    }
+
+    #[test]
+    fn the_attachments_rule_follows_renames_and_new_folders() {
+        let tmp = tempfile::tempdir().unwrap();
+        let root = tmp.path();
+        let t = TreeStore::new(&[dir("Media"), dir("Media/img"), note("a.md")]);
+        t.set_attachments(Some(PathBuf::from("Media/img")));
+        assert_eq!(names(&children_of(&t, "Media")), Vec::<String>::new());
+        // Its parent moves: it is no longer the attachments folder, so it shows.
+        t.rename(Path::new("Media"), Path::new("Pics"));
+        assert_eq!(names(&children_of(&t, "Pics")), ["img"]);
+        // A folder made where the rule points is left out at once.
+        std::fs::create_dir_all(root.join("Media/img")).unwrap();
+        t.insert(root, Path::new("Media"), true);
+        assert_eq!(names(t.root()), ["Media", "Pics", "a"]);
+        assert_eq!(names(&children_of(&t, "Media")), Vec::<String>::new());
+        // Renaming the hidden folder itself shows it under its new name.
+        t.rename(Path::new("Media/img"), Path::new("Media/photos"));
+        assert_eq!(names(&children_of(&t, "Media")), ["photos"]);
+        // And a folder renamed to the attachments folder is left out.
+        t.rename(Path::new("Media/photos"), Path::new("Media/img"));
+        assert_eq!(names(&children_of(&t, "Media")), Vec::<String>::new());
+        t.remove(Path::new("Media/img"));
+        assert!(!t.contains(Path::new("Media/img")));
+    }
+
     #[test]
     fn remove_takes_a_folders_subtree() {
         let t = sample();
```
```diff
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index 9cb72a7..a726af4 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -362,9 +362,17 @@ impl Vault {
     pub fn open(root: PathBuf, settings: gio::Settings) -> io::Result<Vault> {
         let entries = vault::scan(&root)?;
         let tree = TreeStore::new(&entries);
+        let vault_settings = state::load_settings(&root);
+        // ED-18, §20: the attachments folder stays out of the tree while it
+        // holds no notes.
+        let app_json = std::fs::read_to_string(root.join(".obsidian").join("app.json")).ok();
+        tree.set_attachments(burrow_core::attach::shared_folder(
+            &vault_settings.attachment_folder,
+            app_json.as_deref(),
+        ));
         let types = properties::read_types(&root);
         Ok(Vault(Rc::new(RefCell::new(Inner {
-            settings: state::load_settings(&root),
+            settings: vault_settings,
             state: state::load_state(&root),
             root,
             app_settings: settings,
```
`cargo test -q -p burrow --bin burrow attachments`: 2 passed.

- [ ] **Step 7: fidelity checks and dev hooks**

Create `crates/burrow/src/dev/attach.rs`:
```rust
//! ED-18 developer tools: the fidelity checks for pasted and dropped
//! attachments, and the hooks `tools/xvfb/app.sh` drives the real app with
//! (`BURROW_DEV_HOOKS=1`). Xvfb has no file manager to drag from and no
//! `wl-copy`, so the hooks fill the clipboard from inside the app and emit
//! the editor's own drop target's `drop` signal, as a real drop would.

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use crate::editor::attach::{AttachTarget, takes_drop};
use crate::editor::view::LiveView;
use burrow_core::attach;
use burrow_core::markdown::Pos;
use relm4::adw;
use relm4::gtk::{self, gdk, gio, glib, graphene, prelude::*};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The editor's capture-phase file-list drop target (ED-18).
pub fn file_drop_target(view: &impl IsA<gtk::Widget>) -> Option<gtk::DropTarget> {
    let controllers = view.observe_controllers();
    (0..controllers.n_items())
        .filter_map(|i| controllers.item(i).and_downcast::<gtk::DropTarget>())
        .find(|d| {
            d.formats()
                .is_some_and(|f| f.contains_type(gdk::FileList::static_type()))
        })
}

/// Emit `drop` on the view's file drop target with `files` at (x, y), in
/// the view's widget coordinates.
pub fn emit_drop(view: &impl IsA<gtk::Widget>, files: &[PathBuf], x: f64, y: f64) -> bool {
    let files: Vec<gio::File> = files.iter().map(gio::File::for_path).collect();
    emit_drop_files(view, &files, x, y)
}

/// `emit_drop` for any `GFile`s (a web URI, as a browser drag offers).
fn emit_drop_files(view: &impl IsA<gtk::Widget>, files: &[gio::File], x: f64, y: f64) -> bool {
    let Some(target) = file_drop_target(view) else {
        return false;
    };
    let list = gdk::FileList::from_array(files);
    // The signal takes a boxed GValue holding the list.
    let value = glib::BoxedValue(list.to_value());
    target.emit_by_name::<bool>("drop", &[&value, &x, &y])
}

fn file_list(files: &[PathBuf]) -> gdk::FileList {
    let files: Vec<gio::File> = files.iter().map(gio::File::for_path).collect();
    gdk::FileList::from_array(&files)
}

/// A small PNG texture for the checks.
fn test_texture() -> gdk::Texture {
    let (w, h) = (48, 32);
    let pixels: Vec<u8> = (0..w * h)
        .flat_map(|i| [(i % 251) as u8, 120, 200, 255])
        .collect();
    gdk::MemoryTexture::new(
        w,
        h,
        gdk::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(pixels),
        (w * 4) as usize,
    )
    .upcast()
}

/// Pump the main loop until `done` or `ms` pass.
fn wait_for(ms: u64, done: impl Fn() -> bool) -> bool {
    for _ in 0..ms / 20 {
        if done() {
            return true;
        }
        pump(20);
    }
    done()
}

/// The files in `dir`, by name.
fn names_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// The first body line of `original` that starts with a letter (a plain
/// paragraph line), and the first empty one.
fn plain_and_empty_lines(ed: &LiveEditor, original: &str) -> (Option<i32>, Option<i32>) {
    let first = ed.first_body_pos().line as usize;
    let lines: Vec<&str> = original.split('\n').collect();
    let plain = (first..lines.len())
        .find(|&i| lines[i].len() > 8 && lines[i].starts_with(|c: char| c.is_ascii_alphabetic()))
        .map(|i| i as i32);
    let empty = (first..lines.len().saturating_sub(1))
        .find(|&i| lines[i].is_empty())
        .map(|i| i as i32);
    (plain, empty)
}

/// Whether the character at `p` is hidden.
fn hidden_at(view: &LiveView, p: Pos) -> bool {
    view.iter_at(p)
        .tags()
        .iter()
        .any(|t| t.is_invisible_set() && t.is_invisible())
}

/// The widget point just left of the character at `p`, mid-line.
fn point_before(view: &LiveView, p: Pos) -> (f64, f64) {
    let rect = view.pos_rect(&view.iter_at(p));
    let (x, y) = view.buffer_to_window_coords(
        gtk::TextWindowType::Widget,
        rect.x() - 1,
        rect.y() + rect.height() / 2,
    );
    (x as f64, y as f64)
}

/// The line of `original` at `line`.
fn line_of(text: &str, line: i32) -> String {
    text.split('\n')
        .nth(line as usize)
        .unwrap_or("")
        .to_string()
}

/// Undo until the text is `original` again (at most a few steps).
fn undo_to(ed: &LiveEditor, original: &str) -> usize {
    let b = ed.buffer();
    let mut n = 0;
    while ed.text() != original && b.can_undo() && n < 10 {
        b.undo();
        n += 1;
    }
    ed.reparse_now();
    n
}

/// ED-18 under Xvfb: a drop maps its point with Burrow's own hit-testing,
/// copies a file from outside and links one inside in place, one link per
/// line, as one undo step; a pasted image is saved as `Pasted image ….png`;
/// pasted file URIs act as a drop (a clash gets Obsidian's suffix); a
/// failure inserts nothing and says so; a CRLF note gets CRLF. Works in a
/// throwaway vault in the temporary folder. Leaves the editor holding
/// `original`, with no attach target.
pub fn fidelity(ed: &LiveEditor, original: &str, r: &mut Report) {
    let view = ed.view().clone();
    let target = file_drop_target(&view);
    r.check(
        "the editor takes file drops in the capture phase (ED-18, G2)",
        target
            .as_ref()
            .is_some_and(|t| t.propagation_phase() == gtk::PropagationPhase::Capture),
        || format!("{:?}", target.as_ref().map(|t| t.propagation_phase())),
    );
    // Finding 1 of the review: GTK's format check is kept in `accept`, so
    // dragged text still reaches GtkTextView's own string target.
    let copy_move = gdk::DragAction::COPY | gdk::DragAction::MOVE;
    let takes = |mimes: &[&str]| {
        target
            .as_ref()
            .and_then(|t| t.formats())
            .is_some_and(|f| takes_drop(&f, &gdk::ContentFormats::new(mimes), copy_move))
    };
    let (text, uris) = (
        takes(&["text/plain", "text/plain;charset=utf-8"]),
        takes(&["text/uri-list"]),
    );
    r.check(
        "the file drop target refuses dragged text and takes a URI list (ED-18)",
        !text && uris,
        || format!("text accepted {text}, uri-list accepted {uris}"),
    );
    let (Some(plain), Some(empty)) = plain_and_empty_lines(ed, original) else {
        r.skip("attachments", "no plain or empty body line");
        return;
    };
    let tmp = std::env::temp_dir().join(format!("burrow-attach-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let vault = tmp.join("vault");
    let outside = tmp.join("outside");
    std::fs::create_dir_all(vault.join("Notes")).unwrap();
    std::fs::create_dir_all(vault.join("docs")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let photo = outside.join("My photo #1.png");
    let png = test_texture().save_to_png_bytes();
    std::fs::write(&photo, &png).unwrap();
    let spec = vault.join("docs/Spec v2.pdf");
    std::fs::write(&spec, b"%PDF-1.4").unwrap();
    let note = vault.join("Notes/n.md");
    let folder = attach::folder_for(&vault, &note, "attachments", None);
    let t = AttachTarget {
        vault: vault.clone(),
        note: note.clone(),
        folder: folder.clone(),
    };
    ed.set_attach_target(Box::new(move || Some(t.clone())));
    let notices = Rc::new(RefCell::new(Vec::<String>::new()));
    let n = notices.clone();
    ed.connect_attach_notice(move |s| n.borrow_mut().push(s));
    ed.buffer().set_enable_undo(true);

    // A drop two characters into a plain line: Burrow's hit-test finds the
    // character, and the links go on new lines after the line.
    ed.view().scroll_to_pos(Pos::new(plain, 0), 0.3);
    pump(300);
    let at = view.iter_at(Pos::new(plain, 2));
    let rect = view.pos_rect(&at);
    let (wx, wy) = view.buffer_to_window_coords(
        gtk::TextWindowType::Widget,
        rect.x() + 1,
        rect.y() + rect.height() / 2,
    );
    let hit = view.pos_at(wx as f64, wy as f64);
    r.check(
        "a drop point maps to its character with Burrow's hit-test (ED-18, G2)",
        hit == Pos::new(plain, 2),
        || format!("({wx}, {wy}) mapped to {hit:?}, wanted line {plain} col 2"),
    );
    let dropped = emit_drop(&view, &[photo.clone(), spec.clone()], wx as f64, wy as f64);
    let changed = wait_for(3000, || ed.text() != original);
    let line_end = original
        .split('\n')
        .take(plain as usize + 1)
        .map(|l| l.len() + 1)
        .sum::<usize>()
        - 1;
    let want = format!(
        "{}\n![](<../attachments/My%20photo%20%231.png>)\n[Spec v2.pdf](<../docs/Spec%20v2.pdf>){}",
        &original[..line_end],
        &original[line_end..]
    );
    r.check(
        "a drop copies an outside file and links an inside one, one per line (ED-18)",
        dropped && changed && ed.text() == want,
        || {
            format!(
                "dropped {dropped}, changed {changed}, text {:?}",
                ed.text().get(line_end.saturating_sub(20)..line_end + 120)
            )
        },
    );
    let copied = std::fs::read(folder.join("My photo #1.png")).ok();
    r.check(
        "the dropped file is copied, never moved, and the inside one isn't copied",
        copied.as_deref() == Some(&png[..])
            && photo.exists()
            && names_in(&folder) == ["My photo #1.png"],
        || {
            format!(
                "attachments {:?}, source exists {}",
                names_in(&folder),
                photo.exists()
            )
        },
    );
    let undos = undo_to(ed, original);
    r.check(
        "one undo takes the dropped links back",
        undos == 1 && ed.text() == original,
        || format!("{undos} undos"),
    );

    // A file that isn't an image is an inline link: at the drop point.
    let dropped = emit_drop(&view, std::slice::from_ref(&spec), wx as f64, wy as f64);
    let changed = wait_for(3000, || ed.text() != original);
    let line = line_of(&ed.text(), plain);
    let src = line_of(original, plain);
    let want = format!(
        "{}[Spec v2.pdf](<../docs/Spec%20v2.pdf>){}",
        &src[..2],
        &src[2..]
    );
    r.check(
        "a file that isn't an image is linked at the drop point, inline (§20)",
        dropped && changed && line == want,
        || format!("line {line:?}"),
    );
    undo_to(ed, original);

    // A web URI dropped (a browser link): its text goes in, no toast.
    notices.borrow_mut().clear();
    let web = gio::File::for_uri("https://example.com/a%20b.png");
    emit_drop_files(&view, std::slice::from_ref(&web), wx as f64, wy as f64);
    let changed = wait_for(3000, || ed.text() != original);
    let line = line_of(&ed.text(), plain);
    let want = format!("{}https://example.com/a%20b.png{}", &src[..2], &src[2..]);
    r.check(
        "a dropped web URI goes in as text, with no toast (ED-18)",
        changed && line == want && notices.borrow().is_empty(),
        || format!("line {line:?}, notices {:?}", notices.borrow()),
    );
    let undos = undo_to(ed, original);
    r.check(
        "one undo takes the dropped URI back",
        undos == 1 && ed.text() == original,
        || format!("{undos} undos"),
    );

    // A pasted image, on an empty line: in place.
    let b = ed.buffer().clone();
    b.place_cursor(&view.iter_at(Pos::new(empty, 0)));
    view.clipboard().set_texture(&test_texture());
    view.emit_paste_clipboard();
    let changed = wait_for(3000, || ed.text() != original);
    let pasted: Vec<String> = names_in(&folder)
        .into_iter()
        .filter(|n| n.starts_with("Pasted image "))
        .collect();
    let name_ok = pasted.len() == 1 && {
        let stamp = &pasted[0]["Pasted image ".len()..pasted[0].len() - 4];
        stamp.len() == 14 && stamp.bytes().all(|c| c.is_ascii_digit())
    };
    let line = ed
        .text()
        .split('\n')
        .nth(empty as usize)
        .unwrap_or("")
        .to_string();
    let want = pasted
        .first()
        .map(|n| attach::link_text(&note, &folder.join(n)))
        .unwrap_or_default();
    r.check(
        "a pasted image is saved as “Pasted image YYYYMMDDHHMMSS.png” and linked in place (ED-18)",
        changed
            && name_ok
            && line == want
            && line.starts_with("![](<../attachments/Pasted%20image%20"),
        || format!("files {pasted:?}, line {line:?}"),
    );
    let undos = undo_to(ed, original);
    r.check(
        "one undo takes the pasted image's link back",
        undos == 1 && ed.text() == original,
        || format!("{undos} undos"),
    );

    // Pasted file URIs act as a drop at the cursor; the name is taken now.
    b.place_cursor(&view.iter_at(Pos::new(empty, 0)));
    let list = file_list(std::slice::from_ref(&photo));
    view.clipboard()
        .set_content(Some(&gdk::ContentProvider::for_value(&list.to_value())))
        .ok();
    view.emit_paste_clipboard();
    let changed = wait_for(3000, || ed.text() != original);
    let line = ed
        .text()
        .split('\n')
        .nth(empty as usize)
        .unwrap_or("")
        .to_string();
    r.check(
        "pasted file URIs are attached, and a taken name gets Obsidian's suffix (ED-18)",
        changed
            && line == "![](<../attachments/My%20photo%20%231%201.png>)"
            && folder.join("My photo #1 1.png").exists(),
        || format!("line {line:?}, attachments {:?}", names_in(&folder)),
    );
    undo_to(ed, original);

    // Plain text still pastes as text.
    b.place_cursor(&view.iter_at(Pos::new(empty, 0)));
    view.clipboard().set_text("plain words");
    view.emit_paste_clipboard();
    let changed = wait_for(2000, || ed.text() != original);
    let line = ed
        .text()
        .split('\n')
        .nth(empty as usize)
        .unwrap_or("")
        .to_string();
    r.check(
        "plain text pastes as text",
        changed && line == "plain words",
        || format!("line {line:?}"),
    );
    undo_to(ed, original);

    // A file that can't be read: a notice, nothing inserted, nothing left.
    let before = names_in(&folder);
    notices.borrow_mut().clear();
    let gone = outside.join("Gone.pdf");
    emit_drop(&view, &[photo.clone(), gone], wx as f64, wy as f64);
    let told = wait_for(3000, || !notices.borrow().is_empty());
    pump(200);
    r.check(
        "a failed attachment inserts nothing, leaves nothing and says so (ED-18)",
        told && ed.text() == original && names_in(&folder) == before,
        || {
            format!(
                "notices {:?}, attachments {:?}",
                notices.borrow(),
                names_in(&folder)
            )
        },
    );

    // FILE-01: a CRLF note's links are joined with CRLF.
    let crlf = LiveEditor::new(PathBuf::new());
    crlf.load("one\r\ntwo\r\n");
    crlf.set_newline("\r\n");
    let t = AttachTarget {
        vault: vault.clone(),
        note: vault.join("c.md"),
        folder: vault.join("attachments"),
    };
    crlf.set_attach_target(Box::new(move || Some(t.clone())));
    crlf.buffer()
        .place_cursor(&crlf.view().iter_at(Pos::new(0, 3)));
    crlf.attach_files(&[gio::File::for_path(&spec), gio::File::for_path(&spec)]);
    let changed = wait_for(3000, || crlf.text() != "one\r\ntwo\r\n");
    r.check(
        "links in a CRLF note use CRLF (FILE-01)",
        changed
            && crlf.text()
                == "one[Spec v2.pdf](<docs/Spec%20v2.pdf>)\r\n[Spec v2.pdf](<docs/Spec%20v2.pdf>)\r\ntwo\r\n",
        || format!("{:?}", crlf.text()),
    );

    ed.set_attach_target(Box::new(|| None));
    let _ = std::fs::remove_dir_all(&tmp);
    pos_at_over_hidden_syntax(ed, original, empty, r);
}

/// Finding 12 of the review: a point just left of the first visible
/// character after hidden syntax (a heading's `#`s, `==`) maps to a visible
/// place on that line, never into the hidden markers.
fn pos_at_over_hidden_syntax(ed: &LiveEditor, original: &str, away: i32, r: &mut Report) {
    let view = ed.view().clone();
    let first = ed.first_body_pos().line as usize;
    let lines: Vec<&str> = original.split('\n').collect();
    let heading = (first..lines.len()).find(|&i| lines[i].starts_with("## "));
    let highlight =
        (first..lines.len()).find(|&i| lines[i].contains("==") && !lines[i].starts_with('|'));
    let mut cases = Vec::new();
    if let Some(h) = heading {
        let col = lines[h].find(|c: char| c != '#' && c != ' ').unwrap_or(0);
        cases.push(("heading", h as i32, col));
    }
    if let Some(h) = highlight {
        cases.push(("highlight", h as i32, lines[h].find("==").unwrap_or(0) + 2));
    }
    if cases.is_empty() {
        r.skip("pos_at over hidden syntax", "no heading or highlight");
        return;
    }
    for (what, line, col) in cases {
        // The cursor elsewhere, so the markers are hidden.
        ed.place_cursor(Pos::new(away, 0));
        ed.reparse_now();
        view.scroll_to_pos(Pos::new(line, 0), 0.3);
        pump(300);
        let marker_hidden = hidden_at(&view, Pos::new(line, col as i32 - 1));
        let (x, y) = point_before(&view, Pos::new(line, col as i32));
        let hit = view.pos_at(x, y);
        let line_len = lines[line as usize].len() as i32;
        r.check(
            &format!("a point over a {what}'s hidden markers maps to a visible place (ED-18, G2)"),
            marker_hidden
                && hit.line == line
                && (hit.col == line_len || !hidden_at(&view, hit))
                && hit.col >= col as i32,
            || format!("markers hidden {marker_hidden}, ({x}, {y}) mapped to {hit:?}, first visible col {col}"),
        );
    }
}

/// The window's mapped `LiveView`, if a note shows.
fn live_view(root: &gtk::Widget) -> Option<LiveView> {
    if let Some(v) = root.downcast_ref::<LiveView>()
        && v.is_mapped()
    {
        return Some(v.clone());
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(v) = live_view(&c) {
            return Some(v);
        }
        child = c.next_sibling();
    }
    None
}

/// The paths listed one per line in `file`.
fn read_list(file: &str) -> Vec<PathBuf> {
    std::fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// What a hook does with its window and its parameter.
type Hook = Box<dyn Fn(&adw::ApplicationWindow, String)>;

/// `BURROW_DEV_HOOKS=1`: window actions for `tools/xvfb/app.sh`'s `act`.
/// - `dev-drop "X,Y,LIST"` drops the files listed in the file LIST (one
///   path per line) at window point (X, Y), through the editor's own drop
///   target.
/// - `dev-clip-image PATH` puts the image at PATH on the clipboard as image
///   data (a texture, as a screenshot tool does).
/// - `dev-clip-files LIST` puts the listed files on the clipboard as file
///   URIs (as Files' Copy does).
/// - `dev-paste ANY` pastes (`paste-clipboard`, Ctrl+V's signal); its
///   parameter is ignored.
pub fn install_hooks(window: &adw::ApplicationWindow) {
    if std::env::var_os("BURROW_DEV_HOOKS").is_none() {
        return;
    }
    let action = |name: &str, f: Hook| {
        let a = gio::SimpleAction::new(name, Some(glib::VariantTy::STRING));
        let w = window.downgrade();
        a.connect_activate(move |_, p| {
            let param = p.and_then(|p| p.get::<String>()).unwrap_or_default();
            if let Some(win) = w.upgrade() {
                f(&win, param);
            }
        });
        window.add_action(&a);
    };
    action(
        "dev-drop",
        Box::new(|win, p| {
            let mut parts = p.splitn(3, ',');
            let (Some(x), Some(y), Some(list)) = (parts.next(), parts.next(), parts.next()) else {
                eprintln!("dev-drop: want X,Y,LIST");
                return;
            };
            let (x, y) = (x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0));
            let Some(view) = live_view(win.upcast_ref()) else {
                eprintln!("dev-drop: no note shows");
                return;
            };
            let at = win
                .compute_point(&view, &graphene::Point::new(x, y))
                .unwrap_or(graphene::Point::new(x, y));
            let ok = emit_drop(&view, &read_list(list), at.x() as f64, at.y() as f64);
            eprintln!("dev-drop: at ({}, {}) in the view: {ok}", at.x(), at.y());
        }),
    );
    action(
        "dev-clip-image",
        Box::new(|win, path| match gdk::Texture::from_filename(&path) {
            Ok(t) => win.clipboard().set_texture(&t),
            Err(e) => eprintln!("dev-clip-image: {e}"),
        }),
    );
    action(
        "dev-clip-files",
        Box::new(|win, list| {
            let list = file_list(&read_list(&list));
            win.clipboard()
                .set_content(Some(&gdk::ContentProvider::for_value(&list.to_value())))
                .ok();
        }),
    );
    action(
        "dev-paste",
        Box::new(|win, _| {
            if let Some(view) = live_view(win.upcast_ref()) {
                view.emit_paste_clipboard();
            }
        }),
    );
}
```
```diff
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index b952a49..b6f65f6 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -872,6 +872,8 @@ impl Component for NoteWindow {
         // Ctrl+Shift+B (LINK-03): an application accelerator, like the other
         // window actions: no widget in the window uses the key (§6.1 G16).
         action("backlinks", || WinMsg::ShowBacklinks);
+        // ED-18: the Xvfb runs' paste and drop hooks (BURROW_DEV_HOOKS=1).
+        crate::dev::attach::install_hooks(&root);
         let new_window = gio::SimpleAction::new("new-window", None);
         let v = init.vault.clone();
         new_window.connect_activate(move |_, _| {
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index 5dade3e..def4b44 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -146,6 +146,8 @@ pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -
     ed.load(original);
     find_in_note(ed, header, original, &mut r);
     ed.load(original);
+    super::attach::fidelity(ed, original, &mut r);
+    ed.load(original);
     r
 }
 
diff --git a/crates/burrow/src/dev/mod.rs b/crates/burrow/src/dev/mod.rs
index d518fa9..edd1750 100644
--- a/crates/burrow/src/dev/mod.rs
+++ b/crates/burrow/src/dev/mod.rs
@@ -2,6 +2,7 @@
 //! replaces `--dev-open` with the vault UI; the others stay as test tools.
 
 pub mod args;
+pub mod attach;
 pub mod bench;
 pub mod bindings;
 pub mod fidelity;
```

- [ ] **Step 8: spec §20, G2 audit note, POTFILES, pot**

```diff
diff --git a/docs/editor-notes.md b/docs/editor-notes.md
index 9a4cb4e..0f82fd2 100644
--- a/docs/editor-notes.md
+++ b/docs/editor-notes.md
@@ -53,7 +53,7 @@ Built-in bindings to keep, but know about:
 | Hover providers, gutters, space drawing | Not used | Never enabled |
 | `GtkSourceSearchContext` | **Not used** since 2026-11-27 (find matches with Burrow's matcher, §20). **Safe** (2026-11-26): it walks buffer iterators only; the view's search hooks use `gtk_text_view_get_line_at_y` | Source read and Xvfb run, below (milestone 6, ED-21) |
 | libspelling menu and word-at-pointer | **To audit** before ED-22 | Milestone 7 |
-| Drop positions (drag and drop) | **To audit**; use Burrow's own hit-testing (ED-18) | Milestone 7 |
+| Drop positions (drag and drop) | **Files: Burrow's own** (ED-18, 2026-11-28): a capture-phase `GtkDropTarget` for `GdkFileList` maps the point with `LiveView::pos_at` (`line_at_y`, then `cursor_locations` per character), so a file drop never reaches GTK's target. **Text: safe while G11 holds**: GtkTextView's own `G_TYPE_STRING` drop target and its drop-scroll timeout map the pointer with `gtk_text_layout_get_iter_at_pixel`, the click path | Source read and fidelity checks, below (milestone 7) |
 | GtkSourceView's colour drop (`gtk_source_view_rgba_drop`) | **Removed** (2026-11-26): it maps the drop point with `get_iter_at_location`. `LiveView::new` removes the view's `GdkRGBA` drop target | Source read (`gtksourceview.c:1578`, `4733`); fidelity check "the view has no colour drop target (G2)" (milestone 6) |
 
 Probe run, in the container (`tools/xvfb/drive.sh g2 "rclick 300,366; wait 1;
@@ -68,6 +68,44 @@ portal backend. The screenshots show the context menu (Cut, Copy, Paste,
 Delete, Undo, Redo, Select All, Insert Emoji, Change Case) and the emoji
 chooser with the cursor inside `==highlighted==`.
 
+## Drop audit (ED-18, 2026-11-28)
+
+**Source (GTK 4.24, `gtktextview.c`).**
+- `gtk_text_view_init` adds one drop target, `gtk_drop_target_new
+  (G_TYPE_STRING, COPY | MOVE)`: dragged text. Its `enter` and `motion`
+  handler (`gtk_text_view_drag_motion`) converts the point to buffer
+  coordinates and calls `gtk_text_layout_get_iter_at_pixel` to move its
+  `dnd_mark`; `drop` inserts at that mark. A `GtkDropControllerMotion`
+  (`gtk_text_view_drop_scroll_motion`) starts a 100 ms timeout,
+  `gtk_text_view_drop_motion_scroll_timeout`, which calls the same function
+  for any drag over the view, files included, to scroll near the edges.
+- `gtk_text_layout_get_iter_at_pixel` is what `get_iter_at_location` calls:
+  it ends in `gtk_text_layout_get_iter_at_position`, so it is safe exactly
+  while G11 holds (no bottom margin on a line with hidden text), like a
+  click or a drag selection. The fidelity runner's pointer sweep maps every
+  pixel of the visible lines through it in every reveal state, so these two
+  are covered by the same check. They stay: dragging text within a note
+  is worth keeping.
+- File drops are Burrow's: `editor/attach.rs` adds a `GtkDropTarget` for
+  `GdkFileList` in the **capture** phase. Its `accept` handler keeps GTK's
+  format and action check (`takes_drop`): overriding `accept` replaces it, and
+  without it this target took dragged text too and dropped nothing. So a
+  drag offering `text/uri-list` (files, or a browser's link) is Burrow's, and
+  dragged text goes on to the text view's bubble-phase string target. It maps
+  the point with
+  `LiveView::pos_at`: `gtk_text_view_get_line_at_y` (no x position) picks
+  the line, and `get_cursor_locations` of each visible character and the
+  line's end picks the column (§6.1 G1). Places inside hidden text don't
+  count, so a drop never lands in hidden syntax.
+
+**Run.** The fidelity checks (`tools/xvfb/run.sh --fidelity
+target/fixtures/r1.md`) assert the file drop target is in the capture phase
+and refuses `text/plain` while taking `text/uri-list`, that a point two
+characters into a plain line maps to that character, that a point over a
+heading's or a highlight's hidden markers maps to a visible place, and
+emit drops, pastes of image data and of file URIs, and a failed drop
+(`dev/attach.rs`). The process survived; every check passed.
+
 ## `GtkSourceSearchContext` audit (ED-21, 2026-11-26)
 
 **Update (2026-11-27): find in note no longer uses `GtkSourceSearchContext`.**
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index e61a247..1bdaf0b 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -2128,6 +2128,34 @@ with rabbit ears, in `design/icon/`).
   the editor's right-click menu (libspelling's) switches it, and the choice is
   remembered app-wide. The `spell-check` setting works now; its switch in
   Preferences comes with milestone 8.
+- **Where attachment links go** (controller, Task 5 review). Images go on
+  lines of their own, so they render (ED-11): on a blank line in place (from
+  column 0, unless the line before is a list item), at the start of a line
+  with text before it, anywhere else on a new line after it, as the insert
+  menu does (ED-13). Links to other files are inline Markdown, so they go in
+  at the drop point or the cursor like typed text, and a paste over a
+  selection replaces it in place. Several files go one per line; a set with
+  an image in it is placed as images are. A dropped URI that isn't a local
+  file (a link dragged from a browser) goes in as text.
+- **Copies get Windows-safe names** (controller, Task 5 review). A file copied
+  in from outside keeps its name with `\ / : * ? " < > |` and control
+  characters made `-`, leading dots and trailing dots and spaces removed, and
+  `_` after a reserved stem (`CON`, `nul`, …). Files linked in place are never
+  renamed.
+- **A taken name gets Obsidian's suffix** (controller, Task 5 review):
+  `Pasted image 20261128093000 1.png`, `Photo 1.jpg`.
+- **Image data pastes as an image only when no text is offered**
+  (controller, Task 5 review). A spreadsheet's cells offer both and paste as
+  text; a screenshot pastes as an image. File URIs on the clipboard win over
+  text.
+- **"URL-encoded" in ED-18 is LINK-06's encoding** (controller, Task 5
+  review): spaces, `%()<>[]#?\"|` and control characters are encoded inside
+  `<…>`; other non-ASCII text stays readable.
+- **The sidebar hides only the vault's fixed attachments folder**
+  (controller, Task 5 review): the one the vault preference or Obsidian's
+  setting names, not per-note `./` folders or the vault's top folder. The rule
+  is read when the vault opens. A folder setting naming a hidden folder
+  (`.burrow/…`, `.trash`) is ignored (VLT-02).
 
 ## 21. Revision history
 
diff --git a/po/POTFILES b/po/POTFILES
index e163ce6..cfdf52a 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -29,3 +29,4 @@ crates/burrow/src/properties/chips.rs
 crates/burrow/src/properties/date.rs
 crates/burrow/src/properties/suggest.rs
 crates/burrow/src/app/window/find_bar.rs
+crates/burrow/src/editor/attach.rs
```
Run `tools/i18n/update-pot.sh`; the pot gains `Couldn't attach “{name}”`,
`Couldn't save the pasted image` and `Couldn't paste the image`.

- [ ] **Step 9: verify**

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                       # 1050 passed, 0 failed
cargo run -q -p burrow-core --example fixtures -- target/fixtures
export BURROW_XVFB_CONTAINER=burrow-m7-t5
tools/xvfb/run.sh --fidelity target/fixtures/r1.md   # exit 0, 0 FAIL
```
Expect these lines, all `PASS`:
```
PASS the editor takes file drops in the capture phase (ED-18, G2)
PASS the file drop target refuses dragged text and takes a URI list (ED-18)
PASS a drop point maps to its character with Burrow's hit-test (ED-18, G2)
PASS a drop copies an outside file and links an inside one, one per line (ED-18)
PASS the dropped file is copied, never moved, and the inside one isn't copied
PASS one undo takes the dropped links back
PASS a file that isn't an image is linked at the drop point, inline (§20)
PASS a dropped web URI goes in as text, with no toast (ED-18)
PASS one undo takes the dropped URI back
PASS a pasted image is saved as “Pasted image YYYYMMDDHHMMSS.png” and linked in place (ED-18)
PASS one undo takes the pasted image's link back
PASS pasted file URIs are attached, and a taken name gets Obsidian's suffix (ED-18)
PASS plain text pastes as text
PASS a failed attachment inserts nothing, leaves nothing and says so (ED-18)
PASS links in a CRLF note use CRLF (FILE-01)
PASS a point over a heading's hidden markers maps to a visible place (ED-18, G2)
PASS a point over a highlight's hidden markers maps to a visible place (ED-18, G2)
```

Real app. Make a throwaway vault and outside files (`target/` is ignored):
```sh
V=target/attach-vault; O=target/attach-outside
rm -rf $V $O; mkdir -p $V/Projects $V/.burrow $O
printf '# Plan\n\nThe garden layout needs a photo of the north bed and the quote from the supplier.\n\nNotes from the visit go below.\n\nLast line of the plan.\n' > $V/Projects/Plan.md
printf '# Welcome\n\nA test vault for attachments.\n' > $V/Welcome.md
printf '{\n  "windows": [{"note": "Projects/Plan.md", "width": 1000, "height": 760, "sidebar-shown": true}],\n  "expanded": ["Projects"]\n}\n' > $V/.burrow/state.json
podman exec burrow-m7-t5 sh -c 'cd /src/target/attach-outside && magick -size 360x200 gradient:"#3584e4-#33d17a" shot.png && magick -size 300x160 plasma:fractal "Screenshot 1.png" && printf "%%PDF-1.4 quote\n" > "Q3 report.pdf" && printf "/src/target/attach-outside/Screenshot 1.png\n/src/target/attach-outside/Q3 report.pdf\n" > list1 && printf "/src/target/attach-outside/Gone.pdf\n" > list2 && printf "/src/target/attach-outside/Q3 report.pdf\n" > list3'
export BURROW_APP_ENV="BURROW_DEV_HOOKS=1"
tools/xvfb/app.sh t5-b "wait 2; click 490,330; key End Return; act dev-clip-image /src/target/attach-outside/shot.png; key ctrl+v; wait 2; wshot t5-b1-paste; act dev-drop 450,292,/src/target/attach-outside/list1; wait 2; wshot t5-b2-drop; wait 3; sh cat Projects/Plan.md; sh ls -la attachments; sh ls -la /src/target/attach-outside; key ctrl+z; wait 3; wshot t5-b3-undo; sh cat Projects/Plan.md; sh touch attachments/Kept.md; wait 2; wshot t5-b4-note-in-attachments; sh rm attachments/Kept.md; wait 2; wshot t5-b5-note-gone" target/attach-vault
tools/xvfb/app.sh t5-c "wait 2; act dev-drop 450,292,/src/target/attach-outside/list2; wait 1; wshot t5-c1-toast" target/attach-vault
tools/xvfb/app.sh t5-d "wait 2; act dev-drop 450,292,/src/target/attach-outside/list3; wait 2; act dev-drop 450,228,/src/target/attach-outside/list1; wait 2; wshot t5-d1-inline-and-block; wait 3; sh cat Projects/Plan.md; sh ls attachments" target/attach-vault
```
Expect (look at each screenshot, next to board R1 for the image block):
- `t5-b`'s first `cat` shows, after "Notes from the visit go below.",
  `![](<../attachments/Screenshot%201.png>)` and
  `[Q3 report.pdf](<../attachments/Q3%20report.pdf>)` on lines of their own
  (the set has an image), and
  `![](<../attachments/Pasted%20image%20YYYYMMDDHHMMSS.png>)` after the last
  line; `attachments/` holds the three files; the outside folder still holds
  its files (copied, not moved).
- `t5-b1-paste`: the pasted gradient renders below "Last line of the plan."
  with its source revealed (the cursor is on it). `t5-b2-drop`: the plasma
  image renders under "Notes from the visit go below.", the PDF link below
  it, the cursor at its end. The sidebar shows no `attachments` folder.
- After Ctrl+Z the second `cat` has no dropped links (the paste stays);
  `t5-b3-undo` shows it.
- `t5-b4-note-in-attachments`: `attachments` shows at the top of the tree;
  `t5-b5-note-gone`: it is gone again.
- `t5-c1-toast`: the toast “Couldn't attach “Gone.pdf””, the note unchanged.
- `t5-d`: `Notes from the v[Q3 report.pdf](<../attachments/Q3%20report.pdf>)isit
  go below.` (a lone PDF goes in at the point, inline), and under the first
  paragraph the image and `[Q3 report 1.pdf](<../attachments/Q3%20report%201.pdf>)`
  on lines of their own (a taken name gets ` 1`). `t5-d1-inline-and-block`
  shows the image rendered and both PDF links.

For Ben's checklist: drag a file from Files onto a note; drag a word within
a note (it moves, as before); drag a link from a browser (its URL goes in as
text); copy an image in Firefox and in Chromium, then Ctrl+V (it pastes as an
image, unless the browser also offers text); PrtSc, then Ctrl+V.

Remove the container at the end: `tools/xvfb/down.sh`.

- [ ] **Step 10: commit**

```sh
git add -A
git commit -m "feat: pasted and dropped images and files (ED-18)"
```

### Task 6: Spell check

**Requirements:** ED-22, spec §20 "Decided while planning milestone 7" (spell check starts in the system language; the right-click menu's language list switches it, remembered app-wide; the `spell-check` setting works now, its Preferences switch is M8; and the rulings on what is checked and on the menu), §6.1 G1/G2, THEME-01, PERF-01.

**Files:**
- Create: `crates/burrow/src/editor/spell.rs` (the adapter, the shared checker, the menu, what is skipped), `crates/burrow/src/dev/spell.rs` (the spell check fidelity checks)
- Modify: `crates/burrow/Cargo.toml` (`libspelling = "=0.5.0"`), `Cargo.lock`, `tools/xvfb/Containerfile` (libspelling, hunspell, en_US and de_DE dictionaries), `tools/xvfb/app.sh` (`BURROW_APP_SETTINGS`), `data/tech.benpaulsen.Burrow.gschema.xml` (`spell-language`), `crates/burrow/src/settings.rs`, `crates/burrow/src/editor/palette.rs` (`misspelled`), `crates/burrow/src/editor/tags.rs` (`no_spell`), `crates/burrow/src/editor/view.rs` (`iter_at_point`, the drawn wavy underline), `crates/burrow/src/editor/mod.rs` (wiring, right-click, the no-spell-check tag in the restyle), `crates/burrow/src/app/window/pane.rs` (one line), `crates/burrow/src/dev/window.rs` (one line), `crates/burrow/src/dev/mod.rs`, `crates/burrow/src/dev/fidelity.rs` (one call), `crates/burrow/src/dev/bench.rs` (a keystroke judged during the first check after a load), `docs/editor-notes.md` (the libspelling audit), `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§20)
- Not changed: `po/POTFILES`, `po/burrow.pot`: no new Burrow strings (the menu's labels are libspelling's own, in its own gettext domain).

**Interfaces:**
- `LiveEditor::enable_spell_check(&self, settings: &gio::Settings)`: the app calls it once per live editor (`pane.rs`), the developer window with `settings::in_memory()`.
- `LiveEditor::spell_adapter(&self) -> Option<libspelling::TextBufferAdapter>`, `LiveEditor::spell_right_click(&self, x: f64, y: f64)`: for tests.
- `LiveView::iter_at_point(&self, x: i32, y: i32) -> Option<gtk::TextIter>`: buffer coordinates; G1/G2-safe; never a hidden character.
- `LiveView::set_spell_tag(Option<gtk::TextTag>)` (the view draws that tag's wavy underline, one cached stroke node), `LiveView::spell_changed()` (the editor calls it on any tag change or edit, so the node is rebuilt) and `LiveView::misspellings_shown() -> Vec<Range>` (for tests and the bench).
- `editor::spell::{NO_SPELL_CHECK, Spell, unchecked_style, embeds, start_language, keeps_item}`; `Spell::plain_tag()` strips libspelling's tag style.
- `settings::{spell_language, remember_spell_language}`; `settings::in_memory()` is no longer `#[cfg(test)]`.
- `Palette::misspelled: RGBA`; `Tags::no_spell: gtk::TextTag`.
- GSettings key `spell-language` (`s`, default `''`).
- The crate is `libspelling = "=0.5.0"` (its 0.5 bindings are the ones on gtk4-rs 0.11 / sourceview5 0.11; the 0.4.x crates need gtk4-rs 0.10). It links the system libspelling-1, here 0.4.11. libspelling is a new system dependency: the milestone 9 Flatpak needs the libspelling module and dictionaries.

**Verification:** container-verified on 2026-11-28 (the shared image `localhost/burrow-spike-run`, rebuilt from this `Containerfile` with `--from`). Fidelity r1: 245 PASS, 0 FAIL (42 of them spell checks). Release bench on long-5000, five runs: every line passes; "PERF-01 keystroke" p95 5.26 to 14.87 ms; "PERF-01 keystroke during the first spell check after a load" p95 6.82 to 8.44 ms; 3 to 11 misspellings on screen during the keystrokes. Screenshots: `sp2-light`, `sp2-dark`, `sp3` (drawn wavy underlines only in prose, bold, link text and a wikilink alias), `sp-menu3` / `spapp-menu` (suggestions, Add to Dictionary, Ignore, Languages; no Check Spelling), `spapp-langs`, `spapp-german`, `spswitch-de` (German chosen; keyfile holds `spell-language='de_DE'`), `spstart-de` (starts in a saved German), `spoff-menu` (the key off live), `g2spell2`, `g2table3` (right-clicks over hidden text survive). A chosen suggestion is one undo step (`spfix`).

- [ ] **Step 1: The Xvfb image gets libspelling and two dictionaries**

The container image is shared by name (`localhost/burrow-spike-run`, the default in `tools/xvfb/common.sh`). Rebuilding it from the old base would move GTK on; `--from` adds this file's packages to the existing image instead. Replace `tools/xvfb/Containerfile` with:

```dockerfile
# Throwaway image for running Burrow under Xvfb, isolated from the desktop
# (AGENTS.md, spec TEST-04). Derived from Ben's GTK build image. The scripts
# use the local image `localhost/burrow-spike-run` (BURROW_XVFB_IMAGE picks
# another). To add this file's packages to it without moving GTK on:
#   podman build --from localhost/burrow-spike-run -t localhost/burrow-spike-run tools/xvfb
# Spell check (ED-22) needs libspelling, enchant's hunspell backend and two
# dictionaries, so switching language can be tried (en_US and de_DE).
FROM localhost/punchcard-build
RUN pacman -Sy --noconfirm --needed gtksourceview5 xdotool imagemagick xorg-server-xvfb \
    libspelling hunspell hunspell-en_us hunspell-de \
    && pacman -Scc --noconfirm
```

`tools/xvfb/app.sh` learns `BURROW_APP_SETTINGS`, extra lines for the app's GSettings keyfile (to start the app with a saved language):

```diff
diff --git a/tools/xvfb/app.sh b/tools/xvfb/app.sh
index 4fb5a21..faac9ad 100755
--- a/tools/xvfb/app.sh
+++ b/tools/xvfb/app.sh
@@ -31,6 +31,8 @@
 #   alive         print how many burrow processes are running
 # BURROW_APP_UID=65534 runs the app as that user instead of root, which the
 # failed-save checks need: root writes into a chmod 0555 folder regardless.
+# BURROW_APP_SETTINGS="spell-language='de_DE'" adds lines to the app's
+# GSettings keyfile (one key=value per line; give a vault too).
 # BURROW_APP_ENV="A=1 B=2" adds environment variables for the app
 # (BURROW_TRACE_OPEN=1 prints open timings, BURROW_LEAK_PROBE=N the leak probe).
 # The app's own output goes to shots/NAME.log. The app keeps running unless
@@ -41,7 +43,7 @@ up
 build
 podman exec "$C" sh -c 'pkill -x burrow || true'
 H=/tmp/app-$NAME
-podman exec -e H="$H" -e SRC="$SRC" -e OTHERS="$OTHERS" -e U="${BURROW_APP_UID:-}" "$C" sh -c '
+podman exec -e H="$H" -e SRC="$SRC" -e OTHERS="$OTHERS" -e U="${BURROW_APP_UID:-}" -e KF="${BURROW_APP_SETTINGS:-}" "$C" sh -c '
 set -e
 rm -rf "$H"; mkdir -p "$H/config/glib-2.0/settings" "$H/config/gtk-4.0"
 printf "[Settings]\ngtk-decoration-layout=:close\n" > "$H/config/gtk-4.0/settings.ini"
@@ -52,6 +54,7 @@ if [ -n "$SRC" ]; then
   RECENT="'"'"'$V'"'"'"
   for o in $OTHERS; do cp -r "/src/$o" "$H/$(basename "$o")"; RECENT="$RECENT, '"'"'$H/$(basename "$o")'"'"'"; done
   printf "[tech/benpaulsen/Burrow]\nlast-vault=%s\nrecent-vaults=[%s]\n" "'"'"'$V'"'"'" "$RECENT" > "$H/config/glib-2.0/settings/keyfile"
+  [ -z "$KF" ] || printf "%s\n" "$KF" >> "$H/config/glib-2.0/settings/keyfile"
 fi
 [ -z "$U" ] || chown -R "$U:$U" "$H"'
 RUNAS=""; [ -z "${BURROW_APP_UID:-}" ] || RUNAS="setpriv --reuid=$BURROW_APP_UID --regid=$BURROW_APP_UID --clear-groups"
```

```sh
podman build --from localhost/burrow-spike-run -t localhost/burrow-spike-run tools/xvfb
podman run --rm localhost/burrow-spike-run pacman -Q gtk4 libspelling enchant
```

Expected: `gtk4 1:4.24.1-1`, `libspelling 0.4.11-1`, `enchant 2.8.21-1`. A container made before the rebuild keeps the old image: `tools/xvfb/down.sh` it first.

- [ ] **Step 2: The crate, the `spell-language` key and its helpers**

`crates/burrow/Cargo.toml`, after `sourceview5`:

```toml
libspelling = "=0.5.0"
```

`data/tech.benpaulsen.Burrow.gschema.xml`, after the `spell-check` key:

```diff
diff --git a/data/tech.benpaulsen.Burrow.gschema.xml b/data/tech.benpaulsen.Burrow.gschema.xml
index 42e70c6..3384b9f 100644
--- a/data/tech.benpaulsen.Burrow.gschema.xml
+++ b/data/tech.benpaulsen.Burrow.gschema.xml
@@ -34,6 +34,11 @@
       <default>true</default>
       <summary>Spell check</summary>
     </key>
+    <key name="spell-language" type="s">
+      <default>''</default>
+      <summary>Spell check language</summary>
+      <description>A dictionary code such as en_US, chosen from the editor’s right-click menu. Empty for the system language (ED-22).</description>
+    </key>
     <key name="show-markdown-syntax" type="b">
       <default>false</default>
       <summary>Show Markdown syntax in new windows</summary>
```

`crates/burrow/src/settings.rs` (the tests first: `spell_language_is_remembered` and the extra assert in `defaults` fail to compile until the two functions exist):

```diff
diff --git a/crates/burrow/src/settings.rs b/crates/burrow/src/settings.rs
index 370d4a9..f56aacb 100644
--- a/crates/burrow/src/settings.rs
+++ b/crates/burrow/src/settings.rs
@@ -31,8 +31,8 @@ pub fn settings() -> gio::Settings {
     gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None)
 }
 
-/// Settings in memory, for tests: nothing reaches the user's dconf.
-#[cfg(test)]
+/// Settings in memory, for tests and the developer modes: nothing reaches
+/// the user's dconf.
 pub fn in_memory() -> gio::Settings {
     let schema = schema().expect("schema");
     gio::Settings::new_full(&schema, Some(&gio::memory_settings_backend_new()), None)
@@ -69,6 +69,20 @@ pub fn remember_vault(s: &gio::Settings, root: &Path) {
     s.set_string("last-vault", &root).ok();
 }
 
+/// The spell check language chosen from the editor's menu; `None` means
+/// the system language (ED-22, §20).
+pub fn spell_language(s: &gio::Settings) -> Option<String> {
+    let v = s.string("spell-language");
+    (!v.is_empty()).then(|| v.to_string())
+}
+
+/// Remember `code` as the spell check language, app-wide (ED-22).
+pub fn remember_spell_language(s: &gio::Settings, code: &str) {
+    if s.string("spell-language") != code {
+        s.set_string("spell-language", code).ok();
+    }
+}
+
 #[cfg(test)]
 mod tests {
     use super::*;
@@ -81,6 +95,7 @@ mod tests {
         assert!(s.boolean("use-system-font"));
         assert_eq!(s.string("editor-font"), "");
         assert!(s.boolean("spell-check"));
+        assert_eq!(spell_language(&s), None);
         assert!(!s.boolean("show-markdown-syntax"));
         assert_eq!(s.string("line-width"), "medium");
         // A value the enum doesn't have is refused, not stored.
@@ -114,6 +129,15 @@ mod tests {
         assert_eq!(r[9], PathBuf::from("/v2"));
     }
 
+    #[test]
+    fn spell_language_is_remembered() {
+        let s = in_memory();
+        remember_spell_language(&s, "de_DE");
+        assert_eq!(spell_language(&s).as_deref(), Some("de_DE"));
+        remember_spell_language(&s, "");
+        assert_eq!(spell_language(&s), None);
+    }
+
     #[test]
     fn two_in_memory_settings_dont_share() {
         let (a, b) = (in_memory(), in_memory());
```

Run: `cargo test -q -p burrow settings::` — expected: all pass.

- [ ] **Step 3: The misspelling colour and the no-spell-check tag**

`crates/burrow/src/editor/palette.rs`: libadwaita's `@error_color` in each style (THEME-01: colour values live only here):

```diff
diff --git a/crates/burrow/src/editor/palette.rs b/crates/burrow/src/editor/palette.rs
index faa322d..f5313a9 100644
--- a/crates/burrow/src/editor/palette.rs
+++ b/crates/burrow/src/editor/palette.rs
@@ -68,6 +68,8 @@ pub struct Palette {
     /// Find in note's current match (ED-21): GNOME's orange, stronger than
     /// the other matches' yellow.
     pub hit_current_bg: RGBA,
+    /// A misspelled word's underline (ED-22): libadwaita's `@error_color`.
+    pub misspelled: RGBA,
     callouts: [CalloutColors; 4],
 }
 
@@ -106,6 +108,8 @@ impl Palette {
                 hit_bg: rgba(0xf6d32d, 0.45),
                 // GNOME's orange 3 (`@orange_3`) at 55%.
                 hit_current_bg: rgba(0xff7800, 0.55),
+                // `@error_color` in the dark style.
+                misspelled: rgb(0xff7b63),
                 callouts: [
                     CalloutColors {
                         bg: rgba(0x3584e4, 0.17),
@@ -145,6 +149,8 @@ impl Palette {
                 hit_bg: rgba(0xf8e45c, 0.75),
                 // GNOME's orange 2 (`@orange_2`) at 85%.
                 hit_current_bg: rgba(0xffa348, 0.85),
+                // `@error_color` in the light style.
+                misspelled: rgb(0xc01c28),
                 callouts: [
                     CalloutColors {
                         bg: rgb(0xe6effb),
@@ -216,6 +222,7 @@ mod tests {
         // C2's search match (`--hit`).
         assert_eq!(p.hit_bg, rgba(0xf8e45c, 0.75));
         assert_eq!(p.hit_current_bg, rgba(0xffa348, 0.85));
+        assert_eq!(p.misspelled, rgb(0xc01c28));
     }
 
     #[test]
@@ -228,6 +235,7 @@ mod tests {
         assert_eq!(p.highlight_bg, rgb(0x625723));
         assert_eq!(p.hit_bg, rgba(0xf6d32d, 0.45));
         assert_eq!(p.hit_current_bg, rgba(0xff7800, 0.55));
+        assert_eq!(p.misspelled, rgb(0xff7b63));
     }
 
     #[test]
```

`crates/burrow/src/editor/tags.rs`: the tag libspelling skips, found by its name, created last (no style of its own):

```diff
diff --git a/crates/burrow/src/editor/tags.rs b/crates/burrow/src/editor/tags.rs
index 056826e..bbd217e 100644
--- a/crates/burrow/src/editor/tags.rs
+++ b/crates/burrow/src/editor/tags.rs
@@ -110,6 +110,9 @@ pub struct Tags {
     pub collapse: gtk::TextTag,
     /// Hidden syntax (ED-01).
     pub hidden: gtk::TextTag,
+    /// Text spell check skips (ED-22): libspelling looks this tag up by
+    /// its name. No style of its own.
+    pub no_spell: gtk::TextTag,
     all: Vec<gtk::TextTag>,
 }
 
@@ -180,6 +183,7 @@ impl Tags {
             .build());
         let collapse = add(t().size_points(1.0).line_height(0.1).build());
         let hidden = add(t().invisible(true).build());
+        let no_spell = add(t().name(super::spell::NO_SPELL_CHECK).build());
         Self {
             body,
             blank,
@@ -210,6 +214,7 @@ impl Tags {
             ghost,
             collapse,
             hidden,
+            no_spell,
             all,
         }
     }
```

- [ ] **Step 4: `editor/spell.rs`**

Create `crates/burrow/src/editor/spell.rs`:

```rust
//! Spell check (spec ED-22), with libspelling's `TextBufferAdapter`.
//!
//! - **G2 audit** (libspelling 0.4.11, 2026-11-28, `docs/editor-notes.md`):
//!   the adapter, its engine and its menu work on buffer iterators and a
//!   `GMenuModel`; the library calls no `gtk_text_view_*` function. The
//!   menu corrects the word at the *cursor*. libspelling's own sample moves
//!   the cursor to a right-click with `gtk_text_view_get_iter_at_location`,
//!   the aborting API (§6.1 G2), so Burrow moves it with its own hit-test
//!   instead (`LiveView::iter_at_point`).
//! - **What is checked:** prose, including a wikilink's alias. Code,
//!   URLs, wikilink targets, `![[…]]` embeds, tags, front matter and every
//!   syntax marker, hidden or shown, carry the tag libspelling skips
//!   (`Tags::no_spell`, applied by the restyle; §20).
//! - **The underline** is drawn by `LiveView`: libspelling's tag is left
//!   without a style, because an underline would make GTK re-measure every
//!   line a result touches (PERF-01).
//! - **Language** (§20, "Decided while planning milestone 7"): one checker
//!   for the whole app, so the language chosen in any note's menu is used by
//!   every note and window. It starts in the system language and the choice
//!   is remembered in the `spell-language` setting.
//! - **On and off:** the `spell-check` setting, followed live. Its
//!   Preferences switch is milestone 8, so libspelling's own "Check
//!   Spelling" item is left out of the menu.

use crate::settings;
use burrow_core::markdown::Style;
use libspelling::prelude::*;
use relm4::gtk::{self, gio, glib};
use std::cell::RefCell;

/// The tag name libspelling skips (`NO_SPELL_CHECK_TAG` in its adapter).
pub const NO_SPELL_CHECK: &str = "gtksourceview:context-classes:no-spell-check";

/// The action group name libspelling's menu items use.
const GROUP: &str = "spelling";

/// The action behind libspelling's "Check Spelling" item, which Burrow
/// leaves out: checking follows the `spell-check` setting (M8 adds its
/// switch).
const ENABLED_ACTION: &str = "spelling.enabled";

thread_local! {
    /// The app's one checker, made on first use (main thread only).
    static CHECKER: RefCell<Option<libspelling::Checker>> = const { RefCell::new(None) };
}

/// The saved language to start in: `saved` if its dictionary is installed.
/// `None` leaves libspelling's default, the system language.
pub fn start_language(saved: Option<&str>, installed: impl Fn(&str) -> bool) -> Option<&str> {
    saved.filter(|code| installed(code))
}

/// Whether a libspelling menu item with this action stays in Burrow's menu.
pub fn keeps_item(action: Option<&str>) -> bool {
    action != Some(ENABLED_ACTION)
}

/// Whether text in `style` is skipped (ED-22): code, front matter and tags.
/// The restyle also skips syntax markers, bare URLs, a plain `[[Note]]`'s
/// target and `![[…]]` embeds; a wikilink's alias is checked (§20).
pub fn unchecked_style(style: Style) -> bool {
    matches!(
        style,
        Style::InlineCode | Style::CodeBlock | Style::FrontMatter | Style::Tag
    )
}

/// The `![[…]]` embeds on one line, as byte ranges (ED-22): their targets
/// are file and note names. An unclosed `![[` is not an embed.
pub fn embeds(line: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = line[from..].find("![[") {
        let start = from + i;
        let Some(j) = line[start + 3..].find("]]") else {
            break;
        };
        let end = start + 3 + j + 2;
        out.push((start, end));
        from = end;
    }
    out
}

/// The shared checker. The first call sets its language from `settings`,
/// and from then on a language chosen from a menu is saved there.
fn checker(settings: &gio::Settings) -> libspelling::Checker {
    CHECKER.with(|c| {
        c.borrow_mut()
            .get_or_insert_with(|| {
                libspelling::init();
                let checker = libspelling::Checker::default();
                let provider = checker.provider();
                let saved = settings::spell_language(settings);
                if let Some(code) =
                    start_language(saved.as_deref(), |code| provider.supports_language(code))
                {
                    checker.set_language(code);
                }
                let s = settings.clone();
                checker.connect_language_notify(move |c| {
                    if let Some(code) = c.language() {
                        settings::remember_spell_language(&s, &code);
                    }
                });
                checker
            })
            .clone()
    })
}

/// libspelling's menu without its "Check Spelling" item. Its model is one
/// section holding the menu; the items are copied with their links, so the
/// suggestions section and the language list stay libspelling's live ones.
fn burrow_menu(spelling: &gio::MenuModel) -> gio::Menu {
    let items = gio::Menu::new();
    if let Some(inner) = spelling.item_link(0, gio::MENU_LINK_SECTION) {
        for i in 0..inner.n_items() {
            let action = inner
                .item_attribute_value(i, gio::MENU_ATTRIBUTE_ACTION, Some(glib::VariantTy::STRING))
                .and_then(|v| v.str().map(String::from));
            if keeps_item(action.as_deref()) {
                items.append_item(&gio::MenuItem::from_model(&inner, i));
            }
        }
    }
    let top = gio::Menu::new();
    top.append_section(None, &items);
    top
}

/// One note's spell check.
pub struct Spell {
    adapter: libspelling::TextBufferAdapter,
    checker: libspelling::Checker,
    language: Option<glib::SignalHandlerId>,
}

impl Spell {
    /// Check `buffer`, shown in `view`, while the `spell-check` setting is
    /// on. The menu is in `view`'s right-click menu while checking is on and
    /// the note can be edited (a correction is an edit).
    pub fn new(
        buffer: &sourceview5::Buffer,
        view: &gtk::TextView,
        settings: &gio::Settings,
    ) -> Self {
        let checker = checker(settings);
        let adapter = libspelling::TextBufferAdapter::new(buffer, &checker);
        view.insert_action_group(GROUP, Some(&adapter));
        settings
            .bind("spell-check", &adapter, "enabled")
            .flags(gio::SettingsBindFlags::GET)
            .build();
        // libspelling re-checks only the note whose menu chose a language;
        // the checker is shared, so every other note re-checks too.
        let a = adapter.downgrade();
        let language = checker.connect_language_notify(move |_| {
            if let Some(a) = a.upgrade() {
                a.invalidate_all();
            }
        });
        let menu = burrow_menu(&adapter.menu_model());
        let sync = {
            let (a, v) = (adapter.downgrade(), view.downgrade());
            move || {
                if let (Some(a), Some(v)) = (a.upgrade(), v.upgrade()) {
                    let on = a.is_enabled() && v.is_editable();
                    v.set_extra_menu(on.then_some(&menu));
                }
            }
        };
        sync();
        let s = sync.clone();
        adapter.connect_enabled_notify(move |_| s());
        view.connect_editable_notify(move |_| sync());
        Self {
            adapter,
            checker,
            language: Some(language),
        }
    }

    /// Whether checking is on (the `spell-check` setting).
    pub fn enabled(&self) -> bool {
        self.adapter.is_enabled()
    }

    /// The adapter, for a caller that mustn't hold this across GTK calls.
    pub fn adapter(&self) -> libspelling::TextBufferAdapter {
        self.adapter.clone()
    }

    /// libspelling's misspelling tag, stripped of its style (ED-22): its
    /// underline would make GTK re-measure every line a result touches, so
    /// `LiveView` draws the underline instead, in the theme's error colour
    /// (THEME-01). libspelling sets the style at creation and again on a
    /// style scheme change, which the editor (no scheme) never has.
    pub fn plain_tag(&self) -> Option<gtk::TextTag> {
        let tag = self.adapter.tag()?;
        // Stays stripped only because the buffer never has a style scheme
        // (THEME-01, §20): libspelling restyles the tag on a scheme change.
        tag.set_property("underline-set", false);
        tag.set_property("underline-rgba-set", false);
        Some(tag)
    }
}

impl Drop for Spell {
    fn drop(&mut self) {
        if let Some(h) = self.language.take() {
            self.checker.disconnect(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_in_the_saved_language_only_if_installed() {
        let installed = |c: &str| c == "en_US" || c == "de_DE";
        assert_eq!(start_language(Some("de_DE"), installed), Some("de_DE"));
        assert_eq!(start_language(Some("fr_FR"), installed), None);
        assert_eq!(start_language(None, installed), None);
    }

    #[test]
    fn code_tags_and_front_matter_are_unchecked() {
        for s in [
            Style::InlineCode,
            Style::CodeBlock,
            Style::FrontMatter,
            Style::Tag,
        ] {
            assert!(unchecked_style(s), "{s:?}");
        }
        for s in [
            // An alias is prose; the restyle skips a plain link's target.
            Style::WikiLink,
            Style::Heading(1),
            Style::Strong,
            Style::Emph,
            Style::Link,
            Style::Quote,
            Style::TaskDone,
        ] {
            assert!(!unchecked_style(s), "{s:?}");
        }
    }

    #[test]
    fn finds_embeds_on_a_line() {
        assert_eq!(
            embeds("see ![[Note]] and ![[a.png|200]]."),
            [(4, 13), (18, 32)]
        );
        assert_eq!(embeds("[[Note]] is a link, not an embed"), []);
        assert_eq!(embeds("an unclosed ![[Note"), []);
        assert_eq!(embeds("café ![[Ünï]]"), [(6, 16)]);
    }

    #[test]
    fn the_menu_leaves_out_check_spelling_only() {
        assert!(!keeps_item(Some("spelling.enabled")));
        for a in ["spelling.add", "spelling.ignore", "spelling.correct"] {
            assert!(keeps_item(Some(a)));
        }
        // Sections and submenus (the suggestions, the language list).
        assert!(keeps_item(None));
    }
}
```

Run: `cargo test -q -p burrow spell` — expected: 5 passed (`starts_in_the_saved_language_only_if_installed`, `code_tags_and_front_matter_are_unchecked`, `finds_embeds_on_a_line`, `the_menu_leaves_out_check_spelling_only`, and settings' `spell_language_is_remembered`).

- [ ] **Step 5: `LiveView`: the right-click hit-test (G1, G2) and the drawn underline**

`crates/burrow/src/editor/view.rs`. `iter_at_point` uses `line_at_y`, `forward_display_line`, `forward_display_line_end` and `get_cursor_locations` only; in GTK 4.24 none maps a point to an index (`docs/editor-notes.md`, "libspelling audit"). The misspelling underline is drawn in the `AboveText` layer: any underline on a tag makes GTK treat it as size-affecting, and libspelling's results then re-measured every line they touched (PERF-01). All visible waves are one path and one stroke, kept as a render node until its key (a change counter, the visible rectangle, the width, the text's height) changes; the wave scales with each segment's cursor height.

```diff
diff --git a/crates/burrow/src/editor/view.rs b/crates/burrow/src/editor/view.rs
index 7c3c710..bf37804 100644
--- a/crates/burrow/src/editor/view.rs
+++ b/crates/burrow/src/editor/view.rs
@@ -91,6 +91,15 @@ mod imp {
         /// Find in note's current match (ED-21), drawn stronger than the
         /// rest.
         pub current: RefCell<Vec<Range>>,
+        /// libspelling's misspelling tag (ED-22): the view draws its wavy
+        /// underline, so the tag itself has no style.
+        pub spell_tag: RefCell<Option<gtk::TextTag>>,
+        /// Bumped by anything that can move or change a drawn misspelling:
+        /// a tag applied or removed, an edit, a palette change.
+        pub spell_gen: Cell<u64>,
+        /// The misspellings' render node, kept while nothing in its key
+        /// changed, so a blink or a repaint re-appends it (PERF-01).
+        pub spell_node: RefCell<Option<(SpellKey, Option<gsk::RenderNode>)>>,
         pub palette: RefCell<Option<Palette>>,
         pub line_width: Cell<LineWidth>,
         pub margin: Cell<i32>,
@@ -103,6 +112,11 @@ mod imp {
         pub icon_theme: RefCell<String>,
     }
 
+    /// What the drawn misspellings depend on: the change counter, the
+    /// visible rectangle, the view's width and the text's total height
+    /// (GTK measuring lines above the view moves the ones in it).
+    pub type SpellKey = (u64, [i32; 5], u64);
+
     #[glib::object_subclass]
     impl ObjectSubclass for LiveView {
         const NAME: &'static str = "BurrowLiveView";
@@ -149,8 +163,10 @@ mod imp {
             // calls gtk_text_view_get_iter_at_location, which aborts the
             // process on lines with invisible text (§6.1 G2). We lose only
             // its current-line highlight and background pattern.
-            if layer == gtk::TextViewLayer::BelowText {
-                self.obj().draw_decos(&snapshot);
+            match layer {
+                gtk::TextViewLayer::BelowText => self.obj().draw_decos(&snapshot),
+                gtk::TextViewLayer::AboveText => self.obj().draw_misspellings(&snapshot),
+                _ => {}
             }
         }
     }
@@ -246,8 +262,118 @@ impl LiveView {
             .collect()
     }
 
+    /// ED-22: draw a wavy underline under the text `tag` covers. libspelling
+    /// styles its tag with an underline, and any underline makes GTK treat a
+    /// tag as changing line sizes: each of its results re-measured the lines
+    /// it touched, so the first check of a long note kept GTK's validation
+    /// idle busy for ~90 ms (PERF-01). The tag carries no style; it is
+    /// drawn here, for the visible lines only, and a change to it redraws.
+    pub fn set_spell_tag(&self, tag: Option<gtk::TextTag>) {
+        *self.imp().spell_tag.borrow_mut() = tag;
+        self.spell_changed();
+    }
+
+    /// Something that can move or change a drawn misspelling happened (a
+    /// tag applied or removed, an edit): draw them afresh next time.
+    pub fn spell_changed(&self) {
+        let imp = self.imp();
+        imp.spell_gen.set(imp.spell_gen.get().wrapping_add(1));
+    }
+
+    /// For tests: the misspelled runs drawn on the visible lines.
+    pub fn misspellings_shown(&self) -> Vec<Range> {
+        let Some(tag) = self.imp().spell_tag.borrow().clone() else {
+            return Vec::new();
+        };
+        let (first, last) = self.visible_lines();
+        let mut it = self.iter_at(Pos::new(first, 0));
+        let end = self.iter_at(Pos::new(last + 1, 0));
+        let mut out = Vec::new();
+        if !it.has_tag(&tag) {
+            it.forward_to_tag_toggle(Some(&tag));
+        }
+        while it < end {
+            let mut stop = it;
+            stop.forward_to_tag_toggle(Some(&tag));
+            out.push(Range::new(
+                Pos::new(it.line(), it.line_index()),
+                Pos::new(stop.line(), stop.line_index()),
+            ));
+            it = stop;
+            if !it.forward_to_tag_toggle(Some(&tag)) {
+                break;
+            }
+        }
+        out
+    }
+
+    /// The misspellings on the visible lines, as one stroke: one path for
+    /// every wave, kept as a render node until its key changes. The wave
+    /// grows with the text (a heading's, or a zoomed font's): its sizes are
+    /// for a body line's cursor height and scale with each segment's.
+    fn draw_misspellings(&self, snapshot: &gtk::Snapshot) {
+        let imp = self.imp();
+        let vr = self.visible_rect();
+        let upper = self.vadjustment().map_or(0.0, |a| a.upper());
+        let key = (
+            imp.spell_gen.get(),
+            [vr.x(), vr.y(), vr.width(), vr.height(), self.width()],
+            upper.to_bits(),
+        );
+        if let Some((k, node)) = imp.spell_node.borrow().as_ref()
+            && *k == key
+        {
+            if let Some(node) = node {
+                snapshot.append_node(node);
+            }
+            return;
+        }
+        let node = self.misspelling_node();
+        if let Some(node) = &node {
+            snapshot.append_node(node);
+        }
+        *imp.spell_node.borrow_mut() = Some((key, node));
+    }
+
+    fn misspelling_node(&self) -> Option<gsk::RenderNode> {
+        let palette = self.imp().palette.borrow();
+        let pal = palette.as_ref()?;
+        let path = gsk::PathBuilder::new();
+        let mut width: Option<f32> = None;
+        for range in self.misspellings_shown() {
+            if range.start.line != range.end.line {
+                continue;
+            }
+            for (a, x2, ..) in self.pill_segments(range) {
+                let (x1, x2) = (a.x() as f32, x2 as f32);
+                if x2 - x1 < 1.0 {
+                    continue;
+                }
+                let k = (a.height() as f32 / WAVE_LINE_HEIGHT).max(1.0);
+                width = Some(width.map_or(k, |w| w.min(k)));
+                let (period, height) = (WAVE_PERIOD * k, WAVE_HEIGHT * k);
+                let y = (a.y() + a.height()) as f32 - WAVE_RISE * k;
+                path.move_to(x1, y);
+                let mut x = x1;
+                let mut up = true;
+                while x < x2 {
+                    let step = (period / 2.0).min(x2 - x);
+                    let dy = if up { -height } else { height };
+                    path.quad_to(x + step / 2.0, y + dy, x + step, y);
+                    x += step;
+                    up = !up;
+                }
+            }
+        }
+        let width = width?;
+        let snap = gtk::Snapshot::new();
+        snap.append_stroke(&path.to_path(), &gsk::Stroke::new(width), &pal.misspelled);
+        snap.to_node()
+    }
+
     pub fn set_palette(&self, palette: Palette) {
         *self.imp().palette.borrow_mut() = Some(palette);
+        self.spell_changed();
         self.queue_draw();
     }
 
@@ -360,6 +486,47 @@ impl LiveView {
         out
     }
 
+    /// The character under (x, y), in buffer coordinates, for a right-click
+    /// (ED-22): on the display line holding y, the last shown character
+    /// whose box starts at or left of x, or else the line's first shown
+    /// character (a click left of the text, or in a heading's or a box's
+    /// padding). Hit-tested against cursor locations on the line that
+    /// `line_at_y` finds, stepping by display lines (§6.1 G1, G2: never
+    /// `get_iter_at_location`, which aborts over hidden text). A hidden
+    /// character is never returned; `None` when the line shows none.
+    pub fn iter_at_point(&self, x: i32, y: i32) -> Option<gtk::TextIter> {
+        let (mut it, _) = self.line_at_y(y);
+        let line = it.line();
+        // The display line holding y: the last one that starts above it.
+        loop {
+            let mut next = it;
+            if !self.forward_display_line(&mut next) || next.line() != line {
+                break;
+            }
+            if self.pos_rect(&next).y() > y || next <= it {
+                break;
+            }
+            it = next;
+        }
+        let mut end = it;
+        if !end.ends_line() {
+            self.forward_display_line_end(&mut end);
+        }
+        let (mut best, mut first) = (None, None);
+        loop {
+            if !is_hidden(&it) {
+                first = first.or(Some(it));
+                if self.pos_rect(&it).x() <= x {
+                    best = Some(it);
+                }
+            }
+            if it >= end || !it.forward_char() {
+                break;
+            }
+        }
+        best.or(first)
+    }
+
     /// The first and last buffer lines that are at least partly visible.
     /// `line_at_y` takes no x position, so it's safe on lines with hidden
     /// text (§6.1 G2).
@@ -618,6 +785,11 @@ impl LiveView {
     }
 }
 
+/// Whether the character at `it` is hidden (an invisible tag is on it).
+fn is_hidden(it: &gtk::TextIter) -> bool {
+    it.tags().iter().any(|t| t.is_invisible())
+}
+
 /// GtkSourceView's colour drop targets on `w` (§6.1 G2): none on a
 /// `LiveView` once `new` has run (the fidelity checks).
 pub fn rgba_drop_targets(w: &impl IsA<gtk::Widget>) -> Vec<gtk::DropTarget> {
@@ -631,6 +803,15 @@ pub fn rgba_drop_targets(w: &impl IsA<gtk::Widget>) -> Vec<gtk::DropTarget> {
         .collect()
 }
 
+/// A misspelling's wavy underline (ED-22), for a line whose cursor is
+/// `WAVE_LINE_HEIGHT` px tall (the body text): one wave per `WAVE_PERIOD`
+/// px, `WAVE_HEIGHT` px above and below a line `WAVE_RISE` px above the
+/// line's bottom, 1 px wide. Taller text scales all four.
+const WAVE_LINE_HEIGHT: f32 = 20.0;
+const WAVE_PERIOD: f32 = 4.0;
+const WAVE_HEIGHT: f32 = 1.0;
+const WAVE_RISE: f32 = 2.0;
+
 /// Dashed underline of an unresolved wikilink (R1: 1 px dashes).
 const DASH: f32 = 3.0;
 const DASH_GAP: f32 = 2.0;
```

- [ ] **Step 6: Wire it into the editor, the app and the developer window**

`crates/burrow/src/editor/mod.rs`: the module, the `spell` field, the right-click hook in the capture-phase click gesture, the plain tag and its redraw, the public methods, `spell_at_point` (read-only and no-hit cases return early; the press defers the reveal), and the restyle's no-spell-check ranges (`spell_skip`; plain wikilinks, bare URLs, embeds and markers; synced by `sync_spell_skips` so unchanged text isn't re-checked); `style_snapshot` ignores libspelling's asynchronous tag:

```diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index 4b66dfd..c6747fe 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -10,6 +10,7 @@ pub mod links;
 mod overlays;
 pub mod palette;
 mod restyle;
+pub mod spell;
 pub mod tags;
 pub mod view;
 
@@ -172,6 +173,8 @@ struct Inner {
     /// ED-21: find in note owns the matches drawn: it moves them with the
     /// edits and finds them again, so an edit doesn't clear them.
     find_active: Cell<bool>,
+    /// ED-22: spell check, once the app turns it on for this editor.
+    spell: RefCell<Option<spell::Spell>>,
 }
 
 impl Inner {
@@ -262,6 +265,7 @@ impl LiveEditor {
             front_warning,
             front_warning_at: Cell::new(None),
             find_active: Cell::new(false),
+            spell: RefCell::default(),
         });
         *inner.me.borrow_mut() = Rc::downgrade(&inner);
         inner.install_completion();
@@ -277,6 +281,11 @@ impl LiveEditor {
         click.connect_pressed(move |g, n_press, x, y| {
             let Some(i) = w.upgrade() else { return };
             let button = g.current_button();
+            // ED-22: a right-click puts the cursor on the word under the
+            // pointer first, so the menu's suggestions are for that word.
+            if button == gtk::gdk::BUTTON_SECONDARY && n_press == 1 {
+                i.spell_at_point(x, y);
+            }
             // A second click of a double click selects a word, as before.
             let claimed = if button == 1 {
                 i.click_overlay(x, y)
@@ -974,6 +983,9 @@ impl LiveEditor {
     /// restyling matches a full one.
     pub fn style_snapshot(&self) -> Vec<u64> {
         let tags = self.inner.tags.all();
+        // ED-22: misspellings are libspelling's, found asynchronously, not
+        // the restyle's.
+        let spelling = self.spell_adapter().and_then(|a| a.tag());
         let b = &self.inner.buffer;
         let mut out = Vec::with_capacity(b.char_count() as usize);
         let mut it = b.start_iter();
@@ -989,7 +1001,7 @@ impl LiveEditor {
                 }
             }
             for t in &on {
-                if !tags.contains(t) {
+                if !tags.contains(t) && spelling.as_ref() != Some(t) {
                     mix(1 << 32 | t.pixels_above_lines() as u64);
                     mix(2 << 32 | t.pixels_below_lines() as u64);
                 }
@@ -1076,6 +1088,60 @@ impl LiveEditor {
         self.inner.toggle_task_at_cursor()
     }
 
+    /// ED-22: check spelling while the `spell-check` setting is on, in the
+    /// app's language (`spell-language`). The app calls this once per
+    /// editor; a plain, too-large note has no editor and no checking.
+    pub fn enable_spell_check(&self, settings: &gtk::gio::Settings) {
+        if self.inner.spell.borrow().is_some() {
+            return;
+        }
+        let view: &gtk::TextView = self.inner.view.upcast_ref();
+        let s = spell::Spell::new(&self.inner.buffer, view, settings);
+        let tag = s.plain_tag();
+        // The view draws the misspellings and keeps them between frames: a
+        // change to its tag redraws, and any tag change or edit (which can
+        // move text) makes it draw them afresh.
+        for remove in [false, true] {
+            let (t, v) = (tag.clone(), self.inner.view.downgrade());
+            let changed = move |tg: &gtk::TextTag| {
+                if let Some(v) = v.upgrade() {
+                    v.spell_changed();
+                    if t.as_ref() == Some(tg) {
+                        v.queue_draw();
+                    }
+                }
+            };
+            if remove {
+                self.inner
+                    .buffer
+                    .connect_remove_tag(move |_, tg, _, _| changed(tg));
+            } else {
+                self.inner
+                    .buffer
+                    .connect_apply_tag(move |_, tg, _, _| changed(tg));
+            }
+        }
+        let v = self.inner.view.downgrade();
+        self.inner.buffer.connect_changed(move |_| {
+            if let Some(v) = v.upgrade() {
+                v.spell_changed();
+            }
+        });
+        self.inner.view.set_spell_tag(tag);
+        *self.inner.spell.borrow_mut() = Some(s);
+    }
+
+    /// For tests: the spell check adapter, once checking is set up.
+    pub fn spell_adapter(&self) -> Option<libspelling::TextBufferAdapter> {
+        self.inner.spell.borrow().as_ref().map(|s| s.adapter())
+    }
+
+    /// For tests: what a right-click at (x, y) in the view's widget
+    /// coordinates does before the menu opens (ED-22).
+    pub fn spell_right_click(&self, x: f64, y: f64) {
+        self.inner.spell_at_point(x, y);
+    }
+
     /// For tests: a pointer press at (x, y) in the view's widget
     /// coordinates, as the editor's click handler sees it (§6.1 G5).
     /// Returns true if it hit an overlay.
@@ -1216,6 +1282,61 @@ impl Inner {
             .apply_tag(tag, &self.iter(r.start), &self.iter(r.end));
     }
 
+    /// ED-22: the part of `r` spell check skips, as buffer offsets: all of
+    /// it except the punctuation it starts with. libspelling 0.4.11 never
+    /// checks a word that ends exactly where a skipped range starts (its
+    /// word scan stops one character short of each checked run), so the
+    /// run must end in a character that isn't a letter: `**wrod**` still
+    /// has its "wrod" checked. Punctuation holds no words, so leaving it in
+    /// is harmless.
+    fn spell_skip(&self, r: Range) -> Option<(i32, i32)> {
+        let (mut s, e) = (self.iter(r.start), self.iter(r.end));
+        while s < e && !s.char().is_alphanumeric() {
+            s.forward_char();
+        }
+        (s < e).then(|| (s.offset(), e.offset()))
+    }
+
+    /// ED-22: make the no-spell-check tag cover exactly `want` (offsets)
+    /// between `s` and `e`, touching the buffer only if it differs. Every
+    /// apply or remove of the tag makes libspelling clear and re-check that
+    /// text, and a restyle redoes unchanged lines (a reveal, an idle
+    /// chunk, a whole-note restyle), which mustn't re-check them.
+    fn sync_spell_skips(&self, s: &gtk::TextIter, e: &gtk::TextIter, mut want: Vec<(i32, i32)>) {
+        want.sort_unstable();
+        let mut merged: Vec<(i32, i32)> = Vec::with_capacity(want.len());
+        for (a, b) in want {
+            match merged.last_mut() {
+                Some(last) if a <= last.1 => last.1 = last.1.max(b),
+                _ => merged.push((a, b)),
+            }
+        }
+        let tag = &self.tags.no_spell;
+        let end = e.offset();
+        let mut have = Vec::new();
+        let mut it = *s;
+        if !it.has_tag(tag) {
+            it.forward_to_tag_toggle(Some(tag));
+        }
+        while it.offset() < end {
+            let mut stop = it;
+            stop.forward_to_tag_toggle(Some(tag));
+            have.push((it.offset(), stop.offset().min(end)));
+            it = stop;
+            if it.offset() >= end || !it.forward_to_tag_toggle(Some(tag)) {
+                break;
+            }
+        }
+        if have == merged {
+            return;
+        }
+        self.buffer.remove_tag(tag, s, e);
+        for (a, b) in merged {
+            let (a, b) = (self.buffer.iter_at_offset(a), self.buffer.iter_at_offset(b));
+            self.buffer.apply_tag(tag, &a, &b);
+        }
+    }
+
     fn unapply(&self, tag: &gtk::TextTag, r: Range) {
         self.buffer
             .remove_tag(tag, &self.iter(r.start), &self.iter(r.end));
@@ -1679,10 +1800,14 @@ impl Inner {
         };
         let span = Range::new(Pos::new(first, 0), Pos::new(last + 1, 0));
         let (s, e) = (self.iter(span.start), self.iter(span.end));
+        // The no-spell-check tag is synced at the end instead (ED-22).
         for t in self.tags.all().iter().chain(&self.space_tags()) {
-            self.buffer.remove_tag(t, &s, &e);
+            if t != &self.tags.no_spell {
+                self.buffer.remove_tag(t, &s, &e);
+            }
         }
         self.buffer.apply_tag(&self.tags.body, &s, &e);
+        let mut skips = Vec::new();
         let mut it = s;
         while it < e {
             if it.ends_line() && !it.is_end() {
@@ -1702,10 +1827,13 @@ impl Inner {
         };
         for si in st.index.styles(&st.model, first, last + 1) {
             let (style, r) = &st.model.styles[si];
-            if let Some(r) = clip(r)
-                && let Some(tag) = self.tags.for_style(*style)
-            {
-                self.apply(tag, r);
+            if let Some(r) = clip(r) {
+                if let Some(tag) = self.tags.for_style(*style) {
+                    self.apply(tag, r);
+                }
+                if spell::unchecked_style(*style) {
+                    skips.extend(self.spell_skip(r));
+                }
             }
         }
         // ED-07: wikilinks that don't resolve are dimmed (and drawn with a
@@ -1717,6 +1845,16 @@ impl Inner {
             {
                 self.apply(&self.tags.unresolved, r);
             }
+            // ED-22: a bare URL isn't prose, nor is a wikilink's target. A
+            // Markdown link's URL and an aliased wikilink's `[[target|` are
+            // markers; a plain `[[Note]]` shows its target, so it is skipped
+            // whole. An alias is prose, and checked (§20).
+            let target_shows = l.kind == burrow_core::markdown::LinkKind::Wiki && l.alias.is_none();
+            if (l.kind == burrow_core::markdown::LinkKind::Auto || target_shows)
+                && let Some(r) = clip(&l.range)
+            {
+                skips.extend(self.spell_skip(r));
+            }
         }
         for i in st.index.elements(&st.model, first, last + 1) {
             let el = &st.model.elements[i];
@@ -1726,6 +1864,8 @@ impl Inner {
             let hide = !Self::shown(&st, i);
             for (k, m) in el.markers.iter().enumerate() {
                 let Some(m) = clip(m) else { continue };
+                // ED-22: syntax is never spell-checked, hidden or shown.
+                skips.extend(self.spell_skip(m));
                 // A revealed table is body-coloured monospace (Ben, R1), not
                 // dim syntax, so it doesn't get the marker tag.
                 if (hide || el.kind != ElementKind::Table) && Self::dimmed(el, k, hide) {
@@ -1741,6 +1881,17 @@ impl Inner {
                 }
             }
         }
+        // ED-22: `![[…]]` embeds name files and notes; the model keeps a
+        // note embed as plain text, so find them in the lines' text.
+        for l in first..=last.min(self.buffer.line_count() - 1) {
+            let (a, b) = (self.iter(Pos::new(l, 0)), self.iter(Pos::new(l + 1, 0)));
+            let text = self.buffer.text(&a, &b, true);
+            for (from, to) in spell::embeds(&text) {
+                let r = Range::new(Pos::new(l, from as i32), Pos::new(l, to as i32));
+                skips.extend(self.spell_skip(r));
+            }
+        }
+        self.sync_spell_skips(&s, &e, skips);
         self.restyle_pills(&st, first, last);
         // The tags above were cleared with every space tag, so only the
         // non-zero totals need applying.
@@ -1874,6 +2025,42 @@ impl Inner {
         w
     }
 
+    /// ED-22: before the right-click menu opens, put the cursor on the
+    /// character under the pointer (Burrow's own hit-test, §6.1 G2) and
+    /// have libspelling look up that word's suggestions. A selection is
+    /// left alone, for the menu's Cut and Copy; so is everything while
+    /// checking is off or the note can't be edited (there's no spelling
+    /// menu then). The press holds back the reveal the cursor move causes
+    /// until its release (ED-04), whatever order GTK runs the press
+    /// controllers in.
+    fn spell_at_point(&self, x: f64, y: f64) {
+        let Some(adapter) = self
+            .spell
+            .borrow()
+            .as_ref()
+            .filter(|s| s.enabled())
+            .map(|s| s.adapter())
+        else {
+            return;
+        };
+        if self.buffer.has_selection() || !self.view.is_editable() {
+            return;
+        }
+        let (bx, by) =
+            self.view
+                .window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
+        // No shown character there: the old cursor's suggestions would be
+        // for a word elsewhere, so look none up.
+        let Some(it) = self.view.iter_at_point(bx, by) else {
+            return;
+        };
+        if !self.state.borrow().pointer_down {
+            self.set_pointer_down(true);
+        }
+        self.buffer.place_cursor(&it);
+        adapter.update_corrections();
+    }
+
     fn set_pointer_down(&self, down: bool) {
         let apply = {
             let mut st = self.state.borrow_mut();
```

`crates/burrow/src/app/window/pane.rs` and `crates/burrow/src/dev/window.rs`:

```diff
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index b72b1fe..2ed06b4 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -648,6 +648,8 @@ impl Pane {
                 let editor = LiveEditor::new(full.parent().map(PathBuf::from).unwrap_or_default());
                 install_resolvers(&editor, vault, &link_from);
                 editor.set_completion(completion_source(vault, &link_from, &note_folder));
+                // ED-22: the app's settings (borrowed, then released).
+                editor.enable_spell_check(&vault.app_settings());
                 let view: gtk::TextView = editor.view().clone().upcast();
                 if read_only.is_some() {
                     view.set_editable(false);
diff --git a/crates/burrow/src/dev/window.rs b/crates/burrow/src/dev/window.rs
index 76092eb..844332b 100644
--- a/crates/burrow/src/dev/window.rs
+++ b/crates/burrow/src/dev/window.rs
@@ -51,6 +51,8 @@ impl SimpleComponent for DevWindow {
 
         let base_dir = args.file.parent().map(PathBuf::from).unwrap_or_default();
         let editor = LiveEditor::new(base_dir);
+        // ED-22: on, as in the app, with settings that never reach dconf.
+        editor.enable_spell_check(&crate::settings::in_memory());
         editor.load(&text);
         if args.raw {
             editor.set_raw(true);
```

Run: `cargo build -p burrow` — expected: builds with no warnings.

- [ ] **Step 7: Fidelity checks and the bench**

Create `crates/burrow/src/dev/spell.rs`:

````rust
//! The spell check fidelity checks (spec ED-22, TEST-02), run by
//! `--fidelity` after the others.
//!
//! - Only prose is underlined: a misspelling in inline code, a code block, a
//!   bare URL, a Markdown link's URL, a wikilink, a tag and front matter
//!   isn't, while one in bold text is.
//! - Every hidden letter and digit carries the no-spell-check tag (on the note
//!   under test, r1.md in the strict run).
//! - §6.1 G2: the right-click hit-test sweeps every few pixels of the
//!   visible lines in several cursor states and never lands on hidden text;
//!   a right-click on a misspelling puts the cursor in it and fills the
//!   menu's suggestions.
//! - The menu: in the view's right-click menu while checking is on and the
//!   note can be edited; libspelling's "Check Spelling" item left out.
//! - The language: chosen from the menu's action, it is the one a new
//!   editor starts with (one checker for the app, §20).

use super::fidelity::{Report, pump};
use crate::editor::LiveEditor;
use burrow_core::markdown::{ElementKind, Pos};
use libspelling::prelude::*;
use relm4::gtk::{self, gio, glib};

/// A note with the same misspelling ("wrod", "mispelt") in every kind of
/// text ED-22 names.
const NOTE: &str = "---
titel: mispelt wrod
---
Prose with a mispelt wrod in it, and **wrod** in bold.

Some `mispelt wrod` code, and a [mispelt link](https://example.com/wrodd) and
https://example.com/mispelt as a bare URL.

A wikilink to [[Mispelt Wrod]], one with [[Mispelt Wrod|a mispelt alias]] and a tag #mispelt.

Embeds ![[Mispelt Wrod]] and ![[wrodd.png]] here.

```
mispelt wrod in a code block
```
";

/// The `n`th (0-based) occurrence of `needle` in the buffer, hidden text
/// included.
fn find(ed: &LiveEditor, needle: &str, n: usize) -> Option<gtk::TextIter> {
    let mut it = ed.buffer().start_iter();
    let mut seen = 0;
    while let Some((s, e)) = it.forward_search(needle, gtk::TextSearchFlags::empty(), None) {
        if seen == n {
            return Some(s);
        }
        seen += 1;
        it = e;
    }
    None
}

/// Whether the `n`th `needle` starts under the misspelling tag.
fn underlined(ed: &LiveEditor, tag: &gtk::TextTag, needle: &str, n: usize) -> Option<bool> {
    find(ed, needle, n).map(|it| {
        let mut mid = it;
        mid.forward_char();
        it.has_tag(tag) || mid.has_tag(tag)
    })
}

/// The suggestions libspelling's menu holds now.
fn suggestions(adapter: &libspelling::TextBufferAdapter) -> i32 {
    adapter
        .menu_model()
        .item_link(0, gio::MENU_LINK_SECTION)
        .and_then(|m| m.item_link(0, gio::MENU_LINK_SECTION))
        .map(|c| c.n_items())
        .unwrap_or(0)
}

/// Every action named in a menu model, submenus and sections included.
fn actions(m: &gio::MenuModel, out: &mut Vec<String>) {
    for i in 0..m.n_items() {
        if let Some(a) = m
            .item_attribute_value(i, gio::MENU_ATTRIBUTE_ACTION, Some(glib::VariantTy::STRING))
            .and_then(|v| v.str().map(String::from))
        {
            out.push(a);
        }
        for link in [gio::MENU_LINK_SECTION, gio::MENU_LINK_SUBMENU] {
            if let Some(sub) = m.item_link(i, link) {
                actions(&sub, out);
            }
        }
    }
}

/// Wait for libspelling's checking (a worker thread, then idles) to
/// settle on `needle` being underlined.
fn wait_underlined(ed: &LiveEditor, tag: &gtk::TextTag, needle: &str, n: usize) -> bool {
    for _ in 0..40 {
        pump(100);
        if underlined(ed, tag, needle, n) == Some(true) {
            pump(300);
            return true;
        }
    }
    false
}

pub fn run(ed: &LiveEditor, original: &str, r: &mut Report) {
    let Some(adapter) = ed.spell_adapter() else {
        r.check("spell check is set up (ED-22)", false, || {
            "the editor has no spell check adapter".into()
        });
        return;
    };
    r.check(
        "spell check is on by default (ED-22)",
        adapter.is_enabled(),
        || "the adapter is disabled".into(),
    );
    let provider = libspelling::Provider::default();
    let installed = provider.supports_language("en_US");
    r.check("the en_US dictionary is installed", installed, || {
        "enchant has no en_US dictionary (tools/xvfb/Containerfile)".into()
    });
    if !installed {
        return;
    }
    adapter.set_language("en_US");
    ed.load(NOTE);
    ed.drain_restyle();
    let Some(tag) = adapter.tag() else {
        r.check("libspelling made its tag", false, || "no tag".into());
        return;
    };
    let checked = wait_underlined(ed, &tag, "mispelt", 1);
    r.check(
        "a misspelling in prose is underlined (ED-22)",
        checked,
        || "\"mispelt\" in the first paragraph has no underline after 4 s".into(),
    );
    let expect = [
        ("in front matter", "mispelt", 0, false),
        ("in prose", "wrod", 1, true),
        ("in bold, beside its markers", "wrod", 2, true),
        ("in inline code", "mispelt", 2, false),
        ("in a Markdown link's text", "mispelt", 3, true),
        ("in a Markdown link's URL", "wrodd", 0, false),
        ("in a bare URL", "mispelt", 4, false),
        (
            "in a plain wikilink (its target shows)",
            "Mispelt",
            0,
            false,
        ),
        ("in an aliased wikilink's target", "Mispelt", 1, false),
        ("in a wikilink's alias", "mispelt", 5, true),
        ("in a tag", "mispelt", 6, false),
        ("in a note embed", "Mispelt", 2, false),
        ("in an image embed", "wrodd", 1, false),
        ("in a code block", "mispelt", 7, false),
    ];
    for (place, needle, n, want) in expect {
        let got = underlined(ed, &tag, needle, n);
        let verb = if want { "underlined" } else { "not underlined" };
        r.check(
            &format!("a misspelling {place} is {verb} (ED-22)"),
            got == Some(want),
            || format!("{needle} #{n}: {got:?}"),
        );
    }
    // The view draws the underline; the tag has no style of its own, so
    // its changes never make GTK re-measure lines (PERF-01).
    ed.view().scroll_to_pos(Pos::new(0, 0), 0.0);
    pump(300);
    let drawn = ed.view().misspellings_shown().len();
    let plain: bool = tag.property("underline-set");
    r.check(
        "misspellings are drawn by the view, and the tag has no underline",
        drawn > 0 && !plain,
        || format!("{drawn} drawn, underline-set {plain}"),
    );
    right_click_suggests(ed, &adapter, r);
    menu(ed, &adapter, r);
    language(ed, &adapter, &tag, r);
    ed.load(original);
    ed.drain_restyle();
    hidden_is_unchecked(ed, r);
    hit_test_sweep(ed, r);
    adapter.set_language("en_US");
}

/// A right-click on a misspelling moves the cursor into it and the menu
/// offers suggestions; with a selection the cursor stays.
fn right_click_suggests(ed: &LiveEditor, adapter: &libspelling::TextBufferAdapter, r: &mut Report) {
    let Some(word) = find(ed, "wrod", 1) else {
        return;
    };
    ed.place_cursor(ed.first_body_pos());
    ed.view().scroll_to_pos(Pos::new(word.line(), 0), 0.0);
    pump(300);
    let mut mid = word;
    mid.forward_chars(2);
    let rect = ed.view().pos_rect(&mid);
    let (x, y) = ed.view().buffer_to_window_coords(
        gtk::TextWindowType::Widget,
        rect.x() + 1,
        rect.y() + rect.height() / 2,
    );
    ed.spell_right_click(x as f64, y as f64);
    ed.set_pointer_down(false);
    let at = ed.buffer().iter_at_mark(&ed.buffer().get_insert());
    let inside = at.line() == word.line()
        && at.line_offset() >= word.line_offset()
        && at.line_offset() <= word.line_offset() + 4;
    r.check(
        "a right-click puts the cursor in the word under the pointer (ED-22, G2)",
        inside,
        || {
            format!(
                "cursor at {}:{}, word at {}:{}",
                at.line(),
                at.line_offset(),
                word.line(),
                word.line_offset()
            )
        },
    );
    let n = suggestions(adapter);
    r.check("the menu offers suggestions for it", n > 0, || {
        "no suggestions".into()
    });
    // ED-04: the press holds back the reveal its cursor move causes: a
    // right-click into bold text leaves the `**` hidden until the release.
    if let Some(bold) = find(ed, "wrod", 2) {
        ed.place_cursor(ed.first_body_pos());
        ed.drain_restyle();
        let mut mid = bold;
        mid.forward_chars(2);
        let rect = ed.view().pos_rect(&mid);
        let (x, y) = ed.view().buffer_to_window_coords(
            gtk::TextWindowType::Widget,
            rect.x() + 1,
            rect.y() + rect.height() / 2,
        );
        let star = |ed: &LiveEditor| {
            let mut it = find(ed, "**wrod", 0).expect("bold");
            it.forward_char();
            it.tags().iter().any(|t| t.is_invisible())
        };
        ed.spell_right_click(x as f64, y as f64);
        ed.drain_restyle();
        let held = star(ed);
        ed.set_pointer_down(false);
        ed.drain_restyle();
        let shown = !star(ed);
        r.check(
            "a right-click's reveal waits for the release (ED-04)",
            held && shown,
            || format!("hidden while held {held}, shown after release {shown}"),
        );
    }
    // Left of the text, the line's first word is taken, not the old cursor's.
    ed.place_cursor(ed.first_body_pos());
    let (_, ly) = ed.view().buffer_to_window_coords(
        gtk::TextWindowType::Widget,
        0,
        rect.y() + rect.height() / 2,
    );
    ed.spell_right_click(1.0, ly as f64);
    ed.set_pointer_down(false);
    let at = ed.buffer().iter_at_mark(&ed.buffer().get_insert());
    r.check(
        "a right-click left of the text takes the line's first character",
        at.line() == word.line() && at.line_offset() == 0,
        || format!("cursor at {}:{}", at.line(), at.line_offset()),
    );
    // A note that can't be edited keeps its cursor (it has no menu).
    ed.place_cursor(ed.first_body_pos());
    let before = ed.buffer().iter_at_mark(&ed.buffer().get_insert()).offset();
    ed.view().set_editable(false);
    ed.spell_right_click(x as f64, y as f64);
    ed.set_pointer_down(false);
    ed.view().set_editable(true);
    let after = ed.buffer().iter_at_mark(&ed.buffer().get_insert()).offset();
    r.check(
        "a right-click in a note that can't be edited keeps the cursor",
        before == after,
        || format!("cursor moved from {before} to {after}"),
    );
    // A selection is left for the menu's Cut and Copy.
    let mut end = word;
    end.forward_chars(4);
    ed.buffer().select_range(&word, &end);
    ed.spell_right_click(5.0, 5.0);
    r.check(
        "a right-click keeps a selection",
        ed.buffer().has_selection(),
        || "the selection was dropped".into(),
    );
    ed.place_cursor(ed.first_body_pos());
}

/// The menu is in the view's menu while checking is on and the note can
/// be edited, without libspelling's "Check Spelling".
fn menu(ed: &LiveEditor, adapter: &libspelling::TextBufferAdapter, r: &mut Report) {
    let view = ed.view();
    let mut acts = Vec::new();
    if let Some(m) = view.extra_menu() {
        actions(&m, &mut acts);
    }
    let has = |a: &str| acts.iter().any(|x| x == a);
    r.check(
        "the right-click menu has Add to Dictionary, Ignore and the languages (ED-22)",
        has("spelling.add") && has("spelling.ignore") && has("spelling.language"),
        || format!("actions {acts:?}"),
    );
    r.check(
        "the right-click menu leaves out Check Spelling (its switch is M8)",
        !has("spelling.enabled"),
        || format!("actions {acts:?}"),
    );
    view.set_editable(false);
    let read_only = view.extra_menu().is_none();
    view.set_editable(true);
    r.check(
        "a note that can't be edited has no spelling menu",
        read_only,
        || "the menu stayed".into(),
    );
    adapter.set_enabled(false);
    let off = view.extra_menu().is_none();
    adapter.set_enabled(true);
    r.check(
        "with spell check off there is no spelling menu",
        off,
        || "the menu stayed".into(),
    );
    r.check(
        "the menu comes back when checking is on again",
        view.extra_menu().is_some(),
        || "no menu".into(),
    );
}

/// Choosing a language from the menu's action switches this note and is
/// the language a new editor starts in.
fn language(
    ed: &LiveEditor,
    adapter: &libspelling::TextBufferAdapter,
    tag: &gtk::TextTag,
    r: &mut Report,
) {
    let provider = libspelling::Provider::default();
    if !provider.supports_language("de_DE") {
        r.check("the de_DE dictionary is installed", false, || {
            "enchant has no de_DE dictionary (tools/xvfb/Containerfile)".into()
        });
        return;
    }
    ed.view()
        .activate_action("spelling.language", Some(&"de_DE".to_variant()))
        .ok();
    // "with" is English: wrong in German ("Prose" is German too).
    let switched = wait_underlined(ed, tag, "with", 0);
    r.check(
        "choosing German from the menu re-checks the note in German",
        adapter.language().as_deref() == Some("de_DE") && switched,
        || {
            format!(
                "language {:?}, \"with\" underlined {switched}",
                adapter.language()
            )
        },
    );
    let other = LiveEditor::new(std::path::PathBuf::new());
    other.enable_spell_check(&crate::settings::in_memory());
    let lang = other.spell_adapter().and_then(|a| a.language());
    r.check(
        "a new note starts in the chosen language (one checker, §20)",
        lang.as_deref() == Some("de_DE"),
        || format!("{lang:?}"),
    );
    ed.view()
        .activate_action("spelling.language", Some(&"en_US".to_variant()))
        .ok();
    pump(300);
}

/// Every hidden letter and digit is skipped by spell check.
fn hidden_is_unchecked(ed: &LiveEditor, r: &mut Report) {
    let table = ed.buffer().tag_table();
    let Some(no_spell) = table.lookup(crate::editor::spell::NO_SPELL_CHECK) else {
        r.check("the no-spell-check tag exists", false, || "missing".into());
        return;
    };
    let (mut hidden, mut bad) = (0, Vec::new());
    let mut it = ed.buffer().start_iter();
    while !it.is_end() {
        // Hidden punctuation that starts a skipped range is left to the
        // checker (it holds no words; see `Inner::spell_skip`).
        if it.char().is_alphanumeric() && it.tags().iter().any(|t| t.is_invisible()) {
            hidden += 1;
            if !it.has_tag(&no_spell) && bad.len() < 5 {
                bad.push((it.line(), it.line_offset(), it.char()));
            }
        }
        it.forward_char();
    }
    r.check(
        "every hidden letter and digit has the no-spell-check tag (ED-22)",
        hidden > 0 && bad.is_empty(),
        || format!("{hidden} hidden, first without the tag {bad:?}"),
    );
}

/// §6.1 G2: the right-click hit-test never returns hidden text, and the
/// right-click path survives on every probed pixel of lines with hidden
/// markers, in tables, headings and callouts.
fn hit_test_sweep(ed: &LiveEditor, r: &mut Report) {
    let first_of = |kind: ElementKind| {
        ed.with_model(|m| {
            m.elements
                .iter()
                .find(|e| e.kind == kind)
                .map(|e| e.range.start.line)
        })
    };
    let states = [
        ("cursor at the start", Some(ed.first_body_pos()), false),
        (
            "cursor on a heading",
            first_of(ElementKind::Heading).map(|l| Pos::new(l, 3)),
            false,
        ),
        (
            "cursor in a table",
            first_of(ElementKind::Table).map(|l| Pos::new(l, 2)),
            false,
        ),
        (
            "cursor in a callout",
            first_of(ElementKind::Callout).map(|l| Pos::new(l, 3)),
            false,
        ),
        ("raw mode", Some(ed.first_body_pos()), true),
    ];
    for (name, at, raw) in states {
        let Some(at) = at else {
            r.skip(
                &format!("right-click hit-test sweep ({name})"),
                "no such element",
            );
            continue;
        };
        ed.set_raw(raw);
        ed.place_cursor(at);
        ed.view().scroll_to_pos(Pos::new(at.line, 0), 0.0);
        pump(200);
        ed.drain_restyle();
        let view = ed.view();
        let (first, last) = view.visible_lines();
        let width = view.width();
        let (mut found, mut probes, mut on_hidden) = (0u64, 0u64, 0u64);
        for line in first..=last {
            let (y0, h) = view.line_yrange(&view.iter_at(Pos::new(line, 0)));
            for y in (y0..y0 + h).step_by(2) {
                for x in (0..width).step_by(7) {
                    probes += 1;
                    if let Some(it) = view.iter_at_point(x, y) {
                        found += 1;
                        if it.tags().iter().any(|t| t.is_invisible()) {
                            on_hidden += 1;
                        }
                    }
                }
            }
        }
        r.check(
            &format!("right-click hit-test sweep never lands on hidden text ({name}, G2)"),
            found > 0 && on_hidden == 0,
            || format!("{probes} probes, {found} found, {on_hidden} on hidden text"),
        );
        // The whole right-click path, cursor move and suggestions, on a
        // coarser grid of each visible line.
        for line in first..=last {
            let (y0, h) = view.line_yrange(&view.iter_at(Pos::new(line, 0)));
            let (_, wy) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, y0 + h / 2);
            for x in (0..width).step_by(60) {
                ed.set_pointer_down(true);
                ed.spell_right_click(x as f64, wy as f64);
                ed.set_pointer_down(false);
                ed.place_cursor(at);
            }
        }
        r.check(
            &format!("the right-click path survives every visible line ({name}, G2)"),
            true,
            String::new,
        );
    }
    ed.set_raw(false);
}
````

Register it and call it last from `fidelity::run`:

```diff
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index 5dade3e..e7c0bed 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -146,6 +146,8 @@ pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -
     ed.load(original);
     find_in_note(ed, header, original, &mut r);
     ed.load(original);
+    super::spell::run(ed, original, &mut r);
+    ed.load(original);
     r
 }
 
diff --git a/crates/burrow/src/dev/mod.rs b/crates/burrow/src/dev/mod.rs
index d518fa9..023a8cc 100644
--- a/crates/burrow/src/dev/mod.rs
+++ b/crates/burrow/src/dev/mod.rs
@@ -6,4 +6,5 @@ pub mod bench;
 pub mod bindings;
 pub mod fidelity;
 pub mod nav;
+pub mod spell;
 pub mod window;
```

`crates/burrow/src/dev/bench.rs`: a keystroke judged while the first spell check of a freshly loaded note is still landing results (the samples fall about 125 to 420 ms after the load), and the misspellings on screen during the keystrokes:

```diff
diff --git a/crates/burrow/src/dev/bench.rs b/crates/burrow/src/dev/bench.rs
index e0fe07a..e01254e 100644
--- a/crates/burrow/src/dev/bench.rs
+++ b/crates/burrow/src/dev/bench.rs
@@ -242,11 +242,14 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
     }
     let mut stale = 0;
     let (mut parse_us, mut style_us) = (Vec::new(), Vec::new());
+    // ED-22: the misspellings drawn on screen at each keystroke.
+    let mut shown = Vec::new();
     let samples: Vec<u128> = picks
         .iter()
         .map(|l| {
             let (us, styled) = keystroke(ed, *l);
             stale += usize::from(!styled);
+            shown.push(ed.view().misspellings_shown().len());
             let timing = ed.last_timing();
             parse_us.push(timing.parse_us);
             style_us.push(timing.style_us);
@@ -254,6 +257,29 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
         })
         .collect();
     ok &= verdict("PERF-01 keystroke", warm(samples), 16.0);
+    shown.sort_unstable();
+    println!(
+        "info ED-22 misspellings on screen during the keystrokes: median {}, max {}",
+        shown.get(shown.len() / 2).copied().unwrap_or(0),
+        shown.last().copied().unwrap_or(0)
+    );
+    // ED-22: the same keystroke while spell check's first pass over a
+    // freshly loaded note is still landing its results (they start about
+    // 130 ms after the load and run for about 300 ms on this note).
+    if ed.spell_adapter().is_some() {
+        let samples: Vec<u128> = (0..12)
+            .map(|i| {
+                ed.load(original);
+                pump(100 + 25 * i);
+                keystroke(ed, top[i as usize % top.len()]).0
+            })
+            .collect();
+        ok &= verdict(
+            "PERF-01 keystroke during the first spell check after a load",
+            warm(samples),
+            16.0,
+        );
+    }
     println!(
         "info keystroke split: parse median {:.2} ms, restyle median {:.2} ms",
         stats(parse_us).0,
```

- [ ] **Step 8: Record the audit and the rulings**

`docs/editor-notes.md`: the G2 table's libspelling row, and a "libspelling audit" section before "GTK behaviours found in milestone 2"; spec §20 gets the rulings:

```diff
diff --git a/docs/editor-notes.md b/docs/editor-notes.md
index 9a4cb4e..15e53cc 100644
--- a/docs/editor-notes.md
+++ b/docs/editor-notes.md
@@ -52,7 +52,7 @@ Built-in bindings to keep, but know about:
 | Clicks in text, drag selection | Safe (the spike), and with ED-04's deferral | Spike, `drive.sh` |
 | Hover providers, gutters, space drawing | Not used | Never enabled |
 | `GtkSourceSearchContext` | **Not used** since 2026-11-27 (find matches with Burrow's matcher, §20). **Safe** (2026-11-26): it walks buffer iterators only; the view's search hooks use `gtk_text_view_get_line_at_y` | Source read and Xvfb run, below (milestone 6, ED-21) |
-| libspelling menu and word-at-pointer | **To audit** before ED-22 | Milestone 7 |
+| libspelling menu and word-at-pointer | **Safe** (2026-11-28): libspelling 0.4.11 calls no `gtk_text_view_*` function; it corrects the word at the cursor. Its sample moves the cursor to a right-click with `get_iter_at_location`; Burrow uses its own hit-test (`LiveView::iter_at_point`) | Source read and Xvfb runs, below (milestone 7, ED-22) |
 | Drop positions (drag and drop) | **To audit**; use Burrow's own hit-testing (ED-18) | Milestone 7 |
 | GtkSourceView's colour drop (`gtk_source_view_rgba_drop`) | **Removed** (2026-11-26): it maps the drop point with `get_iter_at_location`. `LiveView::new` removes the view's `GdkRGBA` drop target | Source read (`gtksourceview.c:1578`, `4733`); fidelity check "the view has no colour drop target (G2)" (milestone 6) |
 
@@ -146,6 +146,102 @@ run the app under `gdb --args` inside the container with
 `G_DEBUG=fatal-warnings` (attaching to a running process isn't permitted
 there) and step those matches.
 
+## libspelling audit (ED-22, 2026-11-28)
+
+Spell check (ED-22) uses libspelling's `SpellingTextBufferAdapter`. G2 says
+to audit its suggestion menu and word-at-pointer code first.
+
+**Source (libspelling 0.4.11, `lib/`).**
+- No file in `lib/` calls a `gtk_text_view_*` function or includes a view
+  or layout header. The adapter, the engine (`spelling-engine.c`), the job
+  (`spelling-job.c`, run on a worker thread with `g_task_run_in_thread`)
+  and the cursor helpers work on buffer offsets and iterators, the
+  `no-spell-check` tag's toggles and a `GtkBitset`.
+- The menu (`spelling-menu.c`) is a `GMenuModel`: a suggestions section
+  (`spelling.correct`), Add to Dictionary, Ignore, Check Spelling
+  (`spelling.enabled`) and a Languages submenu (`spelling.language`). The
+  app puts it in the view with `gtk_text_view_set_extra_menu` and inserts
+  the adapter as the `spelling` action group.
+- **Word at pointer:** there is none. Suggestions are for the word at the
+  *insert mark* (`remember_word_under_cursor`, after a cursor move or
+  `spelling_text_buffer_adapter_update_corrections`). The library's own
+  sample (`test/test-spelling.c`) moves the cursor on a right-click with
+  `gtk_text_view_get_iter_at_location`, the aborting API.
+- GTK 4.24's own right-click (`gtk_text_view_click_gesture_pressed`,
+  `gtk_text_view_do_popup`) doesn't move the cursor or map the point to a
+  position: it only places the popover at the pointer.
+
+**What Burrow does.** A capture-phase right-click (button 3, one press,
+spell check on, no selection) moves the cursor with
+`LiveView::iter_at_point` and calls `update_corrections` before GTK opens
+the menu. `iter_at_point` finds the line with `gtk_text_view_get_line_at_y`,
+steps by display lines with `forward_display_line` and
+`forward_display_line_end`, and compares the cursor locations
+(`get_cursor_locations`, G1) of that display line's characters with the
+pointer, skipping hidden ones: the last shown character starting at or left
+of the pointer, else the display line's first. With none, the cursor stays
+and no suggestions are looked up. A read-only note keeps its cursor. In GTK 4.24 these end in
+`gtk_text_layout_get_line_at_y`, `gtk_text_layout_move_iter_to_next_line`,
+`gtk_text_layout_move_iter_to_line_end` and
+`gtk_text_layout_get_cursor_locations`, which map byte indexes to
+positions (`pango_layout_get_cursor_pos`), never a point to an index.
+
+**Runs (Xvfb).**
+- `tools/xvfb/run.sh --fidelity target/fixtures/r1.md`: the spell check
+  checks sweep `iter_at_point` over every 7 px by 2 px of the visible
+  lines in five states (cursor at the start, on a heading, in a table, in
+  a callout, raw mode): it never returns a hidden character. The whole
+  right-click path (cursor move and suggestions) runs every 60 px along
+  each visible line in the same states. Every hidden letter and digit has
+  the no-spell-check tag. All pass; no GTK warning or critical from them.
+- `drive.sh g2spell` on r1.md: real right-clicks on the hidden-marker line
+  (`**bold**`, `~~struck~~`, `==highlighted==`, inline code), the link
+  line, tags, list bullets, tasks, the quote, a callout title and body,
+  the heading line and the note header's title, each followed by Escape;
+  `drive.sh g2table2` (scrolled to line 40): the table's cells and border,
+  the code block and its language label, the image placeholders, the rule,
+  a link and wrapped prose lines. The process survived every one, and
+  `grep -iE 'gtk-(warning|critical)|critical|off the end'` matched only the
+  container's missing portal backend.
+
+**libspelling behaviours to know.**
+- **A word at the end of a checked run isn't checked.** The job's word
+  scan (`find_word_end`) stops one character before each fragment's end,
+  so a word that ends exactly where a skipped range starts is never
+  checked (`**wrod**` with the `**` skipped). Burrow leaves the punctuation
+  a skipped range starts with unskipped (`Inner::spell_skip`), so each run
+  ends in a non-letter.
+- **Every apply or remove of the no-spell-check tag re-checks that text**
+  (`invalidate_tag_region_cb`), so the restyle changes the tag only where
+  it differs (`Inner::sync_spell_skips`).
+- **Any underline makes a tag "size-affecting" in GTK**
+  (`_gtk_text_tag_affects_size` counts `underline_set`), so every tag
+  libspelling applies or clears re-measures those lines.
+  - Its first check of a note lands results across the whole note (about
+    130 to 420 ms after loading the 5,000-line note). The re-measuring kept
+    GTK's validation idle busy for ~90 ms, so a keystroke then failed
+    PERF-01 (p95 ~95 ms in about one bench run in two).
+  - Burrow strips the tag's style (`underline-set` false,
+    `Spell::plain_tag`; this holds because the buffer never has a style
+    scheme). `LiveView` draws the wavy underline in the `AboveText` layer,
+    for the visible lines, in `@error_color` (THEME-01): one stroke for all
+    of them, kept as a render node until a tag change, an edit, a scroll, a
+    width or palette change or GTK re-measuring lines invalidates it. The
+    wave scales with the text's cursor height.
+  - The bench judges a keystroke during that first check (`PERF-01
+    keystroke during the first spell check after a load`) and prints the
+    misspellings on screen during the keystrokes.
+- libspelling's own style is a fixed `#e01b24` single underline, or the
+  style scheme's `def:misspelled-word`; the editor has no scheme.
+- **Table cells aren't checked**: a table's lines are all syntax markers
+  (the grid is a widget), and markers are skipped hidden or shown.
+- **Wikilinks:** an alias is checked; the target is skipped (a marker in
+  `[[target|alias]]`; the whole link in a plain `[[Note]]`). `![[…]]`
+  embeds are skipped, found in the line's text (the model keeps a note
+  embed as plain text).
+- The language list groups dictionaries by language (German, English),
+  each a submenu of regions, radio items on `spelling.language`.
+
 ## GTK behaviours found in milestone 2
 
 These extend spec §6.1: G8 (replacing heavily tagged text), G9 (unmeasured
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index e61a247..df50db1 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -2128,6 +2128,26 @@ with rabbit ears, in `design/icon/`).
   the editor's right-click menu (libspelling's) switches it, and the choice is
   remembered app-wide. The `spell-check` setting works now; its switch in
   Preferences comes with milestone 8.
+- **What spell check covers, and its menu** (controller's rulings on the Task 6
+  review, ED-22):
+  - **A right-click moves the cursor** to the word under the pointer while
+    checking is on and the note can be edited, so the menu's suggestions are
+    for that word. A selection is left alone. The cursor move's reveal waits
+    for the release (ED-04).
+  - **"Check Spelling" isn't in the menu.** Checking is switched by the
+    `spell-check` setting, whose switch is milestone 8's Preferences.
+  - **Skipped:** code, front matter, syntax markers, bare URLs, tags,
+    wikilink targets (a plain `[[Note]]` shows its target, so it is skipped
+    whole) and `![[…]]` embed targets. **Checked:** a wikilink's alias.
+  - **Table cells aren't checked:** the grid is a widget, and the table's
+    text is all syntax markers.
+  - **PERF-01 holds right after a load too:** typing while spell check's
+    first pass over a note is still landing its results is judged like any
+    other typing (the bench has a line for it).
+  - **Burrow draws the misspelling underline itself** (`LiveView`, in
+    `@error_color`): libspelling's underline is a tag style, and GTK counts
+    any underline as changing line sizes, so each result re-measured the
+    lines it touched and kept GTK busy for ~90 ms after a long note opened.
 
 ## 21. Revision history
```

- [ ] **Step 9: Verify**

```sh
cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cargo run -q -p burrow-core --example fixtures -- target/fixtures
export BURROW_XVFB_CONTAINER=burrow-m7-t6   # your container
tools/xvfb/run.sh --fidelity target/fixtures/r1.md        # 245 PASS, 0 FAIL
for i in 1 2 3 4 5; do tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md | grep -E 'PERF-01|^FAIL'; done
```

Bench: every line passes on every run, including `PASS PERF-01 keystroke during the first spell check after a load` (p95 about 7 to 9 ms). Fidelity's spell lines include the underline checks for prose, bold, link text and a wikilink alias (underlined) and front matter, inline code, a link URL, a bare URL, a plain wikilink, an aliased wikilink's target, a tag, a note embed, an image embed and a code block (not); "misspellings are drawn by the view, and the tag has no underline"; the right-click checks (cursor in the word, suggestions, the reveal waits for the release, left of the text, read-only keeps the cursor, a selection is kept); the menu checks; German and a new note in German; "every hidden letter and digit has the no-spell-check tag"; and the five hit-test sweeps.

Screenshots (look at each next to R1/R2; spell check has no board). Make the note:

````sh
mkdir -p target/spell-vault && cat > target/spell-vault/Spelling.md <<'EOF'
# Spelling

Prose with a mispelt wrod in it, and **wrod** in bold.

Some `mispelt wrod` code, a [mispelt link](https://example.com/wrodd) and
https://example.com/mispelt as a bare URL.

A link to [[Mispelt Wrod]], one with [[Mispelt Wrod|a mispelt alias]] and a tag #mispelt.

Embeds ![[Mispelt Wrod]] and ![[wrodd.png]] here.

```
mispelt wrod in a code block
```
EOF
````

Then:

```sh
tools/xvfb/drive.sh sp3 "wait 4" --dev-open target/spell-vault/Spelling.md --light
tools/xvfb/drive.sh sp2-dark "wait 4" --dev-open target/spell-vault/Spelling.md --dark
tools/xvfb/drive.sh sp-menu "wait 2; rclick 245,228; wait 1; shot sp-menu3" --dev-open target/spell-vault/Spelling.md --light
tools/xvfb/app.sh spswitch "wait 3; size 1100,1000; wait 1; rclick 508,228; wait 1; click 565,803; wait 1; click 554,284; wait 1; click 615,380; wait 3; wshot spswitch-de; sh cat ../config/glib-2.0/settings/keyfile" target/spell-vault
BURROW_APP_SETTINGS="spell-language='de_DE'" tools/xvfb/app.sh spstart "wait 4; size 1100,1000; wait 2; wshot spstart-de; sh sed -i s/^spell-language.*/spell-check=false/ ../config/glib-2.0/settings/keyfile; wait 3; rclick 508,228; wait 1; shot spoff-menu" target/spell-vault
tools/xvfb/app.sh spfix "wait 3; size 1100,1000; wait 1; rclick 508,228; wait 1; click 545,547; wait 3; sh grep Prose Spelling.md; key ctrl+z; wait 3; sh grep Prose Spelling.md" target/spell-vault
```

(The final screenshot of `drive.sh` is the window, named after the run; mid-run `shot` names must differ from it to keep the popover. The menu coordinates assume the note as above.) Expect:
- `sp3`, `sp2-dark`: wavy `@error_color` underlines under "mispelt", "wrod", bold "wrod", the link text "mispelt" and the alias "mispelt"; nothing in the code pill, the URLs, "Mispelt Wrod", the tag, the embeds or the code block.
- `sp-menu3`: GTK's items, then "word, rod, trod, wood, prod, w rod", Add to Dictionary, Ignore, Languages; no Check Spelling.
- `spswitch-de`: English words underlined in German; the keyfile prints `spell-language='de_DE'`. `spstart-de`: the same straight after start-up. `spoff-menu`: no underlines, no spelling items.
- `spfix`: `… a mispelt word in it …`, then after Ctrl+Z `… a mispelt wrod in it …`.

G2, by hand under Xvfb (no `CRASHED`, and `grep -iE 'gtk-(warning|critical)|critical|off the end' shots/NAME.log` matches only the portal line):

```sh
A=""; for p in 100,321 135,321 300,321 440,321 495,321 700,321 120,360 260,360 400,360 520,360 120,400 75,438 100,500 150,640 120,673 200,724 125,787 150,815 150,178 60,178 80,110 20,321 20,787; do A="$A rclick $p; wait 1; key Escape;"; done
tools/xvfb/drive.sh g2spell2 "wait 2; $A" --dev-open target/fixtures/r1.md --light
A=""; for p in 100,215 500,253 100,290 800,290 300,234 200,151 800,142 150,365 150,450 150,537 400,599 228,638 125,60 400,690 400,702 400,715 600,843 450,960 20,500 880,500; do A="$A rclick $p; wait 1; key Escape;"; done
tools/xvfb/drive.sh g2table3 "wait 2; $A" --dev-open target/fixtures/r1.md --light --scroll 40
tools/xvfb/down.sh
```

- [ ] **Step 10: Commit**

```sh
git add Cargo.lock crates data docs tools
git commit -m "feat(app): spell check (ED-22)"   # with the harness's Co-Authored-By line
```

### Task 7: Code block highlighting

**Requirements:** ED-20 (SHOULD), ED-08's code block look, THEME-01, PERF-01, §6.1 (G11, no buffer changes).

**Files:**
- Create: `crates/burrow/src/editor/highlight.rs`
- Modify: `crates/burrow/src/editor/mod.rs` (module, `Inner` and `State` fields, `token_at`, `drain_highlights`, `work_pending`), `editor/tags.rs` (seven token tags), `editor/palette.rs` (token colours), `editor/restyle.rs` (queue hook, `outside` made `pub(super)`), `dev/fidelity.rs` (checks), `dev/bench.rs` (figures), `burrow-core/src/fixture.rs` and `examples/fixtures.rs` (`code_note`, the `code-60x138.md` stress fixture), the spec's §20 (the 150-line cap)

**Interfaces:**
- `editor::highlight::{Cat, CATS, Highlighter, Block, MAX_LINES}`; `Highlighter::new()`, `Highlighter::tokens(&mut self, info: &str, code: &str) -> Vec<(i32, i32, Cat)>` (char offsets in `code`)
- `Tags::token(Cat) -> &TextTag`, `Tags::token_tags() -> &[TextTag]` (not in `Tags::all()`)
- `Palette::token(Cat) -> RGBA`
- `LiveEditor::token_at(Pos) -> Option<Cat>`, `LiveEditor::drain_highlights() -> Vec<u128>`; `drain_restyle` drains highlights too; `work_pending` includes them

**Verification:** container-verified (shots `hl` light, `hld` dark, `hlraw` Show Markdown Syntax; fidelity r1 0 FAIL, 218 PASS; release bench long-5000 all PASS).

**Approach (measured, not assumed):** a hidden `GtkSourceBuffer` per editor, language from the fence's first word. Cost, release build: about 10 µs per line for the engine, 0.03 ms for a typical 1 to 3 line bash block, 3 ms for 300 plain-ish lines, 12 ms for 1200 lines; first use of a language about 5 ms (loads its spec). Dense 300-line blocks cost 14 ms with the tag application, so blocks over 150 code lines stay monospace-only (spec §20; v1.x may lift it). Measured on `code-60x138.md` (`cargo run -p burrow-core --example fixtures -- target/fixtures`): 60 blocks of 138 dense python lines. No new dependency. GtkSourceView's language specs and styles are in the library's resources, so nothing needs installing. Highlighting is debounced (150 ms pause) and runs in one DEFAULT_IDLE callback, off the keystroke path.

**Why a token scheme:** `GtkSourceTag`s are unnamed and the context classes cover only comments and strings. Stock schemes leave most `def:` styles inheriting (`scheme.style("def:string")` returns no foreground in `classic`), so colours can't be matched back. The hidden buffer gets a scheme, written to a private per-run folder (mode 0700, unpredictable name, in the runtime directory, removed at once) with a foreground per `def:` style that encodes the category (blue channel = index + 1). The codes are never drawn.

- [ ] **Step 1: Create `editor/highlight.rs`**

Create `crates/burrow/src/editor/highlight.rs` with exactly:

```rust
//! Syntax highlighting inside fenced code blocks (spec ED-20).
//!
//! The block's text goes into a hidden `GtkSourceBuffer` with the fence's
//! language set; `ensure_highlight` runs GtkSourceView's own engine over
//! it, and each token's tag is mapped back to one of Burrow's token
//! categories (a `GtkSourceTag` doesn't say which style made it, and the
//! engine's context classes only cover comments and strings). Burrow's own
//! tags, coloured from the palette (THEME-01), are then applied to the real
//! buffer's text: nothing is written to it (FILE-03, §6.1 G11).
//!
//! The editor has no style scheme (the view never draws one). The hidden
//! buffer has a scheme of its own, written once to a temporary folder, that
//! gives every `def:` style a foreground that encodes its category (the
//! blue channel is the category's index plus one). Those colours are codes,
//! never drawn, so THEME-01 doesn't apply to them. Stock schemes can't do
//! this: they leave most styles inheriting from others.

use super::Inner;
use super::restyle::outside;
use burrow_core::markdown::{Deco, LineSpan, Model, Pos, merge_spans};
use relm4::gtk::{self, gdk::RGBA, glib, prelude::*};
use sourceview5 as sv;
use std::collections::HashMap;
use std::time::Instant;
use sv::prelude::*;

/// A kind of token, each with its own palette colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cat {
    Comment,
    Str,
    Number,
    Keyword,
    Type,
    Function,
    Special,
}

pub const CATS: [Cat; 7] = [
    Cat::Comment,
    Cat::Str,
    Cat::Number,
    Cat::Keyword,
    Cat::Type,
    Cat::Function,
    Cat::Special,
];

impl Cat {
    pub fn index(self) -> usize {
        CATS.iter().position(|c| *c == self).unwrap_or(0)
    }
}

/// GtkSourceView's `def:` style ids per category.
const STYLES: &[(Cat, &[&str])] = &[
    (
        Cat::Comment,
        &["def:comment", "def:shebang", "def:doc-comment-element"],
    ),
    (Cat::Str, &["def:string", "def:character", "def:added-line"]),
    (
        Cat::Special,
        &[
            "def:preprocessor",
            "def:special-char",
            "def:error",
            "def:special-constant",
            "def:removed-line",
            "def:warning",
        ],
    ),
    (
        Cat::Number,
        &[
            "def:number",
            "def:decimal",
            "def:base-n-integer",
            "def:floating-point",
            "def:boolean",
            "def:constant",
            "def:complex",
        ],
    ),
    (Cat::Type, &["def:type"]),
    (Cat::Function, &["def:function", "def:builtin"]),
    (
        Cat::Keyword,
        &["def:keyword", "def:statement", "def:changed-line"],
    ),
];

/// The category scheme's XML.
fn scheme_xml() -> String {
    let mut x = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<style-scheme id=\"burrow-tokens\" \
         name=\"Burrow tokens\" version=\"1.0\">\n",
    );
    for (cat, ids) in STYLES {
        for id in *ids {
            x.push_str(&format!(
                "<style name=\"{id}\" foreground=\"#0000{:02x}\"/>\n",
                cat.index() + 1
            ));
        }
    }
    x.push_str("</style-scheme>\n");
    x
}

/// Load the category scheme. It's written to a folder made for this
/// purpose (mode 0700, a name that can't be predicted, in the user's runtime
/// directory), and removed again: GtkSourceView reads schemes only from
/// folders.
fn token_scheme() -> Option<sv::StyleScheme> {
    use std::os::unix::fs::DirBuilderExt;
    let base = glib::user_runtime_dir();
    let base = if base.is_dir() {
        base
    } else {
        std::env::temp_dir()
    };
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let dir = base.join(format!("burrow-hl-{}-{nanos:08x}", std::process::id()));
    // `create` fails if the name exists, so the folder is ours.
    std::fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
    let written = std::fs::write(dir.join("burrow-tokens.xml"), scheme_xml());
    let manager = sv::StyleSchemeManager::new();
    manager.append_search_path(dir.to_str()?);
    let scheme = written.ok().and_then(|_| manager.scheme("burrow-tokens"));
    std::fs::remove_dir_all(&dir).ok();
    scheme
}

/// Extra names for info strings that aren't a language id.
const ALIASES: &[(&str, &str)] = &[
    ("py", "python3"),
    ("python", "python3"),
    ("javascript", "js"),
    ("ts", "typescript"),
    ("bash", "sh"),
    ("zsh", "sh"),
    ("shell", "sh"),
    ("console", "sh"),
    ("yml", "yaml"),
    ("rs", "rust"),
    ("c++", "cpp"),
    ("cs", "c-sharp"),
    ("csharp", "c-sharp"),
    ("md", "markdown"),
    ("tex", "latex"),
    ("rb", "ruby"),
    ("golang", "go"),
    ("kt", "kotlin"),
    ("ps1", "powershell"),
];

/// A token: char offsets within the block's text, and its category.
pub type Token = (i32, i32, Cat);

pub struct Highlighter {
    buffer: sv::Buffer,
    langs: HashMap<String, Option<sv::Language>>,
}

impl Highlighter {
    pub fn new() -> Self {
        let buffer = sv::Buffer::new(None::<&gtk::TextTagTable>);
        // Every block replaces the text: no history to keep.
        buffer.set_enable_undo(false);
        buffer.set_highlight_syntax(true);
        buffer.set_highlight_matching_brackets(false);
        match token_scheme() {
            Some(scheme) => buffer.set_style_scheme(Some(&scheme)),
            None => eprintln!("burrow: code highlighting is off: no token scheme"),
        }
        Self {
            buffer,
            langs: HashMap::new(),
        }
    }

    /// The language for a fence's info string, if GtkSourceView knows it.
    fn language(&mut self, info: &str) -> Option<sv::Language> {
        let key = info.to_ascii_lowercase();
        self.langs
            .entry(key.clone())
            .or_insert_with(|| {
                let lm = sv::LanguageManager::default();
                let id = ALIASES
                    .iter()
                    .find(|(a, _)| *a == key)
                    .map_or(key.as_str(), |(_, id)| id);
                lm.language(id)
                    .or_else(|| lm.guess_language(Some(format!("x.{key}")), None))
            })
            .clone()
    }

    /// The tokens of `code` in language `info`, or none for an unknown one.
    pub fn tokens(&mut self, info: &str, code: &str) -> Vec<Token> {
        let Some(lang) = self.language(info) else {
            return Vec::new();
        };
        self.buffer.set_language(Some(&lang));
        self.buffer.set_text(code);
        let (start, end) = self.buffer.bounds();
        self.buffer.ensure_highlight(&start, &end);
        let mut out: Vec<Token> = Vec::new();
        let mut from = start;
        let mut it = start;
        loop {
            let more = it.forward_to_tag_toggle(None::<&gtk::TextTag>);
            if let Some(cat) = Self::category(&from) {
                let (a, b) = (from.offset(), it.offset());
                match out.last_mut() {
                    Some(last) if last.1 == a && last.2 == cat => last.1 = b,
                    _ => out.push((a, b, cat)),
                }
            }
            from = it;
            if !more {
                break;
            }
        }
        out
    }

    /// The category of the text at `at`: from the highest-priority tag
    /// that sets a foreground.
    fn category(at: &gtk::TextIter) -> Option<Cat> {
        for tag in at.tags().iter().rev() {
            if tag.property::<bool>("foreground-set") {
                let c = tag.property::<RGBA>("foreground-rgba");
                let code = (c.blue() * 255.0).round() as usize;
                return code.checked_sub(1).and_then(|i| CATS.get(i)).copied();
            }
        }
        None
    }
}

/// Fenced blocks with more code lines than this stay monospace-only. A
/// block is highlighted in one idle callback, and measured at 300 dense
/// lines that takes 14 ms (the engine 7.6 ms, applying the tags the rest);
/// 150 lines keeps the worst case within PERF-01's 8 ms idle chunk. Longer
/// blocks are logged for v1.x.
pub const MAX_LINES: i32 = 150;

/// How long typing in a block must pause before the block is highlighted
/// again.
const HIGHLIGHT_DELAY: std::time::Duration = std::time::Duration::from_millis(150);

/// A fenced code block: its code lines `first..=last` (empty when
/// `last < first`), and the info string's language word.
#[derive(Debug, PartialEq)]
pub(super) struct Block {
    pub fence: i32,
    pub first: i32,
    pub last: i32,
    pub lang: Option<String>,
}

/// The fenced code blocks of `m`, in order.
pub(super) fn blocks(m: &Model) -> Vec<Block> {
    let langs: HashMap<i32, &String> = m
        .decos
        .iter()
        .filter_map(|d| match d {
            Deco::CodeLang { fence, lang, .. } => Some((*fence, lang)),
            _ => None,
        })
        .collect();
    m.elements
        .iter()
        .filter(|e| e.kind.is_code_block() && !e.markers.is_empty())
        .map(|e| {
            let fence = e.range.start.line;
            let closed = e.markers.len() > 1;
            Block {
                fence,
                first: fence + 1,
                last: e.range.end.line - i32::from(closed),
                lang: langs.get(&fence).map(|l| (*l).clone()),
            }
        })
        .collect()
}

impl Inner {
    /// After a re-parse: queue the code blocks the edit touched for
    /// highlighting (`full`: every block; a load drops the tags with the
    /// text, so it queues every block too), and clear stale highlighting
    /// from lines that aren't code any more. Code lines keep their old
    /// tags until their block is highlighted again, so typing in a block
    /// never flashes it plain (ED-20).
    pub(super) fn note_highlights(&self, dirty: &[LineSpan], full: bool) {
        let lines = self.buffer.line_count();
        let everything;
        let queued = {
            let mut st = self.state.borrow_mut();
            everything = std::mem::take(&mut st.highlight_all) || full;
            let all = everything;
            let spans = if all {
                vec![LineSpan {
                    first: 0,
                    last: lines - 1,
                }]
            } else {
                dirty.to_vec()
            };
            let code = blocks(&st.model);
            // Lines outside every block's code lines lose their tokens.
            let mut plain = spans.clone();
            for b in &code {
                plain = outside(&plain, b.first, b.last);
            }
            for s in &plain {
                let (a, b) = (
                    self.iter(Pos::new(s.first, 0)),
                    self.iter(Pos::new(s.last + 1, 0)),
                );
                for t in self.tags.token_tags() {
                    self.buffer.remove_tag(t, &a, &b);
                }
            }
            // Only spans that touch a block's lines need a pass.
            let touching = spans.into_iter().filter(|s| {
                code.iter()
                    .any(|b| s.last >= b.fence && s.first <= b.last.max(b.fence))
            });
            st.hl_pending.extend(touching);
            st.hl_pending = merge_spans(std::mem::take(&mut st.hl_pending));
            !st.hl_pending.is_empty()
        };
        if queued {
            // A load or a restyle of everything has nothing to wait for; an
            // edit waits for a pause in the typing, so a block is never
            // highlighted again per keystroke (PERF-01).
            self.schedule_highlight(!everything);
        }
    }

    fn schedule_highlight(&self, debounce: bool) {
        if debounce {
            // Each edit restarts the wait: only the newest timer acts.
            let ticket = self.highlight_wait.get().wrapping_add(1).max(1);
            self.highlight_wait.set(ticket);
            let w = self.me.borrow().clone();
            glib::timeout_add_local_once(HIGHLIGHT_DELAY, move || {
                if let Some(i) = w.upgrade()
                    && i.highlight_wait.get() == ticket
                {
                    i.highlight_wait.set(0);
                    i.schedule_highlight(false);
                }
            });
            return;
        }
        // Not waiting any more: a timer still out is void.
        self.highlight_wait.set(0);
        if self.highlight_idle.replace(true) {
            return;
        }
        let w = self.me.borrow().clone();
        // After painting: a block is never on the keystroke path.
        glib::idle_add_local_full(glib::Priority::DEFAULT_IDLE, move || {
            let Some(i) = w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if i.highlight_one().is_some() {
                glib::ControlFlow::Continue
            } else {
                i.highlight_idle.set(false);
                glib::ControlFlow::Break
            }
        });
    }

    /// Highlight the queued block nearest the top of the screen. Returns
    /// how long it took (µs), or None when nothing is queued (or the model
    /// is stale: the re-parse queues again).
    pub(super) fn highlight_one(&self) -> Option<u128> {
        let top = self.first_screen().0;
        let t = Instant::now();
        let block = {
            let mut st = self.state.borrow_mut();
            if st.scheduled || st.hl_pending.is_empty() {
                return None;
            }
            let found = blocks(&st.model)
                .into_iter()
                .filter(|b| {
                    st.hl_pending
                        .iter()
                        .any(|s| s.last >= b.fence && s.first <= b.last.max(b.fence))
                })
                .min_by_key(|b| (b.fence - top).abs());
            let Some(block) = found else {
                st.hl_pending.clear();
                return None;
            };
            st.hl_pending = outside(&st.hl_pending, block.fence, block.last.max(block.fence));
            block
        };
        self.highlight_block(&block);
        Some(t.elapsed().as_micros())
    }

    /// Replace the token tags on a block's code lines.
    fn highlight_block(&self, b: &Block) {
        if b.last < b.first {
            return;
        }
        let (s, e) = (
            self.iter(Pos::new(b.first, 0)),
            self.iter(Pos::new(b.last + 1, 0)),
        );
        for t in self.tags.token_tags() {
            self.buffer.remove_tag(t, &s, &e);
        }
        let Some(lang) = b.lang.as_deref().filter(|_| b.last - b.first < MAX_LINES) else {
            return;
        };
        // The hidden buffer sees exactly the characters the real one has
        // here (hidden ones too, so offsets line up).
        let code = self.buffer.text(&s, &e, true);
        let tokens = self
            .highlighter
            .borrow_mut()
            .get_or_insert_with(Highlighter::new)
            .tokens(lang, &code);
        let base = s.offset();
        let end = e.offset();
        for (from, to, cat) in tokens {
            let (a, z) = (base + from, (base + to).min(end));
            if a < z {
                self.buffer.apply_tag(
                    self.tags.token(cat),
                    &self.buffer.iter_at_offset(a),
                    &self.buffer.iter_at_offset(z),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use burrow_core::markdown::parse;

    #[test]
    fn finds_fenced_blocks_and_their_code_lines() {
        let m = parse("# T\n\n```python\na = 1\nb = 2\n```\n\n```\nplain\n```\n\n```sh\nopen");
        let b = blocks(&m);
        assert_eq!(
            b,
            [
                Block {
                    fence: 2,
                    first: 3,
                    last: 4,
                    lang: Some("python".into())
                },
                Block {
                    fence: 7,
                    first: 8,
                    last: 8,
                    lang: None
                },
                // Not closed: the code runs to the end of the note.
                Block {
                    fence: 11,
                    first: 12,
                    last: 12,
                    lang: Some("sh".into())
                },
            ]
        );
    }

    #[test]
    fn an_empty_block_has_no_code_lines() {
        let m = parse("```rust\n```\n");
        let b = blocks(&m);
        assert_eq!(b.len(), 1);
        assert!(b[0].last < b[0].first);
    }

    #[test]
    fn indented_code_is_not_a_fenced_block() {
        assert!(blocks(&parse("para\n\n    indented\n")).is_empty());
    }

    #[test]
    fn the_scheme_gives_every_category_its_own_code() {
        let xml = scheme_xml();
        for (i, c) in CATS.iter().enumerate() {
            assert_eq!(c.index(), i);
            assert!(xml.contains(&format!("foreground=\"#0000{:02x}\"", i + 1)));
        }
        // Each style id appears once.
        for (_, ids) in STYLES {
            for id in *ids {
                assert_eq!(xml.matches(&format!("name=\"{id}\"")).count(), 1, "{id}");
            }
        }
    }
}
```

- [ ] **Step 2: Apply the changes to the other files**

Apply each diff (`git apply`, or by hand). They are against the parent of Task 7's commits and cover the code, the stress fixture and the spec entry.

`crates/burrow/src/editor/tags.rs`:

```diff
diff --git a/crates/burrow/src/editor/tags.rs b/crates/burrow/src/editor/tags.rs
index 056826e..7a93539 100644
--- a/crates/burrow/src/editor/tags.rs
+++ b/crates/burrow/src/editor/tags.rs
@@ -5,4 +5,5 @@
 //! follow the text column.
 
+use super::highlight::{CATS, Cat};
 use super::palette::Palette;
 use super::view::{BLOCK_INSET, pill_pad_x};
@@ -111,4 +112,8 @@ pub struct Tags {
     /// Hidden syntax (ED-01).
     pub hidden: gtk::TextTag,
+    /// One tag per code token category (ED-20). Not in `all`: restyling a
+    /// code line must not wipe its highlighting, which is applied (and
+    /// replaced) block by block, off the keystroke path.
+    tokens: Vec<gtk::TextTag>,
     all: Vec<gtk::TextTag>,
 }
@@ -181,4 +186,19 @@ impl Tags {
         let collapse = add(t().size_points(1.0).line_height(0.1).build());
         let hidden = add(t().invisible(true).build());
+        // Created last, so they win over the code block's own tag. Only
+        // colour and weight/slant: the block's size and font stay.
+        let tokens = CATS
+            .iter()
+            .map(|c| {
+                let b = t();
+                let tag = match c {
+                    Cat::Keyword => b.weight(500).build(),
+                    Cat::Comment => b.style(pango::Style::Italic).build(),
+                    _ => b.build(),
+                };
+                table.add(&tag);
+                tag
+            })
+            .collect();
         Self {
             body,
@@ -211,4 +231,5 @@ impl Tags {
             collapse,
             hidden,
+            tokens,
             all,
         }
@@ -264,4 +285,14 @@ impl Tags {
     }
 
+    /// The tag for code tokens of `cat` (ED-20).
+    pub fn token(&self, cat: Cat) -> &gtk::TextTag {
+        &self.tokens[cat.index()]
+    }
+
+    /// Every code token tag, for clearing a span.
+    pub fn token_tags(&self) -> &[gtk::TextTag] {
+        &self.tokens
+    }
+
     /// Every tag, for clearing a span.
     pub fn all(&self) -> &[gtk::TextTag] {
@@ -315,4 +346,7 @@ impl Tags {
         fg(&self.front_matter, &p.syntax);
         fg(&self.marker, &p.syntax);
+        for c in CATS {
+            fg(self.token(c), &p.token(c));
+        }
     }
 
```

`crates/burrow/src/editor/palette.rs`:

```diff
diff --git a/crates/burrow/src/editor/palette.rs b/crates/burrow/src/editor/palette.rs
index faa322d..4223f7e 100644
--- a/crates/burrow/src/editor/palette.rs
+++ b/crates/burrow/src/editor/palette.rs
@@ -10,4 +10,5 @@
 //! text) follow the system accent colour from `AdwStyleManager`.
 
+use super::highlight::Cat;
 use burrow_core::markdown::CalloutKind;
 use relm4::gtk::gdk::RGBA;
@@ -69,4 +70,8 @@ pub struct Palette {
     /// the other matches' yellow.
     pub hit_current_bg: RGBA,
+    /// Code token colours, by `Cat::index` (ED-20): the mockups' keyword
+    /// (`.k`, the accent) and flag (`.f`) colours, and GNOME palette
+    /// colours for the rest.
+    tokens: [RGBA; 7],
     callouts: [CalloutColors; 4],
 }
@@ -107,4 +112,14 @@ impl Palette {
                 // GNOME's orange 3 (`@orange_3`) at 55%.
                 hit_current_bg: rgba(0xff7800, 0.55),
+                // Comment, string, number, keyword, type, function, special.
+                tokens: [
+                    rgb(0x9a9aa0),
+                    rgb(0x8ff0a4),
+                    rgb(0xffa348),
+                    accent_text,
+                    rgb(0x93ddc2),
+                    rgb(0xdc8add),
+                    rgb(0xff8a80),
+                ],
                 callouts: [
                     CalloutColors {
@@ -146,4 +161,14 @@ impl Palette {
                 // GNOME's orange 2 (`@orange_2`) at 85%.
                 hit_current_bg: rgba(0xffa348, 0.85),
+                tokens: [
+                    // GNOME's dark 3 (`@dark_3`): 4.5:1 on the code background.
+                    rgb(0x5e5c64),
+                    rgb(0x1b6b42),
+                    rgb(0xb04200),
+                    accent_text,
+                    rgb(0x1c7084),
+                    // GNOME's purple 4 (`@purple_4`): the mockup's `.f`
+                    // (#a347ba) is 4.4:1, under AA.
+                    rgb(0x813d9c),
+                    rgb(0xa51d2d),
+                ],
                 callouts: [
                     CalloutColors {
@@ -168,4 +193,9 @@ impl Palette {
     }
 
+    /// The colour of code tokens of `cat` (ED-20).
+    pub fn token(&self, cat: Cat) -> RGBA {
+        self.tokens[cat.index()]
+    }
+
     pub fn callout(&self, kind: CalloutKind) -> CalloutColors {
         self.callouts[match kind {
@@ -231,4 +261,42 @@ mod tests {
     }
 
+    #[test]
+    fn code_token_colours_follow_the_mockups() {
+        let light = Palette::new(false, BLUE, BLUE_TEXT);
+        // The generator's `.k` (the accent text); `.f` darkened to `@purple_4`
+        // for AA contrast.
+        assert_eq!(light.token(Cat::Keyword), BLUE_TEXT);
+        assert_eq!(light.token(Cat::Function), rgb(0x813d9c));
+        let dark = Palette::new(true, BLUE, rgb(0x81d0ff));
+        assert_eq!(dark.token(Cat::Keyword), rgb(0x81d0ff));
+        assert_eq!(dark.token(Cat::Function), rgb(0xdc8add));
+    }
+
+    /// WCAG contrast ratio of two opaque colours.
+    fn contrast(a: RGBA, b: RGBA) -> f32 {
+        let lin = |c: f32| {
+            if c <= 0.03928 {
+                c / 12.92
+            } else {
+                ((c + 0.055) / 1.055).powf(2.4)
+            }
+        };
+        let l = |c: RGBA| 0.2126 * lin(c.red()) + 0.7152 * lin(c.green()) + 0.0722 * lin(c.blue());
+        let (x, y) = (l(a) + 0.05, l(b) + 0.05);
+        x.max(y) / x.min(y)
+    }
+
+    #[test]
+    fn light_code_tokens_are_readable_on_the_code_background() {
+        let p = Palette::new(false, BLUE, BLUE_TEXT);
+        for c in crate::editor::highlight::CATS {
+            let ratio = contrast(p.token(c), p.code_bg);
+            assert!(ratio >= 4.5, "{c:?}: {ratio:.2}:1");
+        }
+    }
+
     #[test]
     fn accent_colours_follow_the_accent() {
```

`crates/burrow/src/editor/mod.rs`:

```diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index 4b66dfd..6b785eb 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -6,4 +6,5 @@
 pub mod complete;
 pub mod find;
+pub mod highlight;
 pub mod images;
 pub mod links;
@@ -78,4 +79,8 @@ struct State {
     /// Restyle everything at the next re-parse (load, raw mode switched).
     full_restyle: bool,
+    /// Code blocks to highlight again, in the last model's lines (ED-20).
+    hl_pending: Vec<LineSpan>,
+    /// Every block needs highlighting (the text was replaced).
+    highlight_all: bool,
     /// How long the last `load` took, in µs (PERF-03).
     load_us: u128,
@@ -129,4 +134,11 @@ struct Inner {
     /// An idle restyle-chunk handler is queued.
     chunks_pending: Cell<bool>,
+    /// An idle code-highlighting handler is queued (ED-20).
+    highlight_idle: Cell<bool>,
+    /// Generation of the timer that waits for typing to pause before that
+    /// (0: none).
+    highlight_wait: Cell<u32>,
+    /// The hidden buffer that highlights code blocks; made on first use.
+    highlighter: RefCell<Option<highlight::Highlighter>>,
     /// Overlays moved or newly placed so far (bench: PERF-02).
     moved: Cell<usize>,
@@ -245,4 +257,7 @@ impl LiveEditor {
             position_pending: Cell::new(false),
             chunks_pending: Cell::new(false),
+            highlight_idle: Cell::new(false),
+            highlight_wait: Cell::new(0),
+            highlighter: RefCell::new(None),
             moved: Cell::new(0),
             me: RefCell::default(),
@@ -659,4 +674,5 @@ impl LiveEditor {
             let mut st = self.inner.state.borrow_mut();
             st.full_restyle = true;
+            st.highlight_all = true;
             st.front_open = false;
         }
@@ -775,4 +791,5 @@ impl LiveEditor {
             let mut st = self.inner.state.borrow_mut();
             st.full_restyle = true;
+            st.highlight_all = true;
             st.front_open = false;
         }
@@ -853,4 +870,5 @@ impl LiveEditor {
             st.raw = raw;
             st.full_restyle = true;
+            st.highlight_all = true;
             st.front_open = false;
         }
@@ -948,5 +966,13 @@ impl LiveEditor {
     /// return how long each idle chunk took, in µs (PERF-01).
     pub fn drain_restyle(&self) -> Vec<u128> {
-        std::iter::from_fn(|| self.inner.restyle_chunk()).collect()
+        let chunks = std::iter::from_fn(|| self.inner.restyle_chunk()).collect();
+        self.drain_highlights();
+        chunks
+    }
+
+    /// Highlight every queued code block now (ED-20; for checks). Returns
+    /// each block's time in µs.
+    pub fn drain_highlights(&self) -> Vec<u128> {
+        std::iter::from_fn(|| self.inner.highlight_one()).collect()
     }
 
@@ -957,4 +983,12 @@ impl LiveEditor {
     }
 
+    /// For tests: the code token category tagged at `p` (ED-20).
+    pub fn token_at(&self, p: Pos) -> Option<highlight::Cat> {
+        let it = self.inner.iter(p);
+        highlight::CATS
+            .into_iter()
+            .find(|c| it.has_tag(self.inner.tags.token(*c)))
+    }
+
     /// For tests: every overlay showing now, with the model widget it's
     /// placed for (None: showing but not placed) and its position.
@@ -990,5 +1024,5 @@ impl LiveEditor {
             }
             for t in &on {
-                if !tags.contains(t) {
+                if !tags.contains(t) && !self.inner.tags.token_tags().contains(t) {
                     mix(1 << 32 | t.pixels_above_lines() as u64);
                     mix(2 << 32 | t.pixels_below_lines() as u64);
@@ -1007,4 +1041,6 @@ impl LiveEditor {
             || self.inner.position_pending.get()
             || self.inner.chunks_pending.get()
+            || self.inner.highlight_idle.get()
+            || self.inner.highlight_wait.get() != 0
     }
 
```

`crates/burrow/src/editor/restyle.rs`:

```diff
diff --git a/crates/burrow/src/editor/restyle.rs b/crates/burrow/src/editor/restyle.rs
index 3c95200..727478a 100644
--- a/crates/burrow/src/editor/restyle.rs
+++ b/crates/burrow/src/editor/restyle.rs
@@ -82,5 +82,5 @@ fn line_hashes(s: &str) -> Vec<u64> {
 
 /// `spans` minus the lines `top..=bottom`.
-fn outside(spans: &[LineSpan], top: i32, bottom: i32) -> Vec<LineSpan> {
+pub(super) fn outside(spans: &[LineSpan], top: i32, bottom: i32) -> Vec<LineSpan> {
     let mut out = Vec::new();
     for s in spans {
@@ -473,4 +473,9 @@ impl Inner {
                 s.last += 1;
             }
+            st.hl_pending = if full {
+                Vec::new()
+            } else {
+                shift_spans(&st.hl_pending, edit)
+            };
             st.queue.clear();
             st.scheduled = false;
@@ -501,4 +506,5 @@ impl Inner {
         };
         self.restyle_spans(&dirty);
+        self.note_highlights(&dirty, full);
         self.refresh_decos();
         if full {
```

`crates/burrow/src/dev/fidelity.rs`:

```diff
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index 5dade3e..bccca1b 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -130,4 +130,7 @@ pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -
     code_block_boxes(ed, &mut r);
     ed.load(original);
+    code_highlighting(ed, &mut r);
+    code_highlighting_after_edits(ed, &mut r);
+    ed.load(original);
     typing_on_the_empty_last_line(ed, original, &mut r);
     ed.load(original);
@@ -1302,4 +1305,187 @@ fn code_block_boxes(ed: &LiveEditor, r: &mut Report) {
 }
 
+/// ED-20: through the real debounce (no draining by hand), highlighting
+/// follows edits that move or reshape blocks: a line inserted above shifts
+/// the block's tokens along with its text, and a closing fence that is
+/// removed leaves the block highlighted to the end of the note.
+fn code_highlighting_after_edits(ed: &LiveEditor, r: &mut Report) {
+    use crate::editor::highlight::Cat;
+    let note = "# T\n\n```python\ndef f(x):\n    return \"a\"  # c\n```\n\nafter\n";
+    ed.load(note);
+    pump(400);
+    let at = |l, c| ed.token_at(Pos::new(l, c));
+    r.check(
+        "a block is highlighted after a load, with no help",
+        at(3, 0) == Some(Cat::Keyword) && !ed.work_pending(),
+        || format!("{:?}", at(3, 0)),
+    );
+    // Two lines above the block, then a pause longer than the debounce.
+    ed.place_cursor(Pos::new(0, 0));
+    type_text(ed, "one\ntwo\n");
+    pump(500);
+    r.check(
+        "lines inserted above a block move its tokens with its text",
+        at(5, 0) == Some(Cat::Keyword)
+            && at(6, 11) == Some(Cat::Str)
+            && at(3, 0).is_none()
+            && at(4, 0).is_none(),
+        || {
+            format!(
+                "{:?} {:?} {:?} {:?}",
+                at(5, 0),
+                at(6, 11),
+                at(3, 0),
+                at(4, 0)
+            )
+        },
+    );
+    // Typing in the block, then more lines above before the pause ends.
+    ed.place_cursor(Pos::new(5, 0));
+    type_text(ed, "#");
+    ed.place_cursor(Pos::new(0, 0));
+    type_text(ed, "x\n");
+    pump(500);
+    r.check(
+        "an edit in a block and another above it, inside one pause, both land",
+        at(6, 2) == Some(Cat::Comment) && at(7, 11) == Some(Cat::Str),
+        || format!("{:?} {:?}", at(6, 2), at(7, 11)),
+    );
+    // The closing fence goes: the block runs on to the end of the note.
+    let b = ed.buffer().clone();
+    let (mut s, mut e) = (
+        b.iter_at_line_offset(8, 0).unwrap_or(b.start_iter()),
+        b.iter_at_line_offset(9, 0).unwrap_or(b.start_iter()),
+    );
+    b.begin_user_action();
+    b.delete(&mut s, &mut e);
+    b.end_user_action();
+    pump(500);
+    r.check(
+        "removing the closing fence keeps the block highlighted",
+        at(7, 11) == Some(Cat::Str) && ed.text().ends_with("# c\n\nafter\n"),
+        || format!("{:?}", at(7, 11)),
+    );
+}
+
+/// ED-20: fenced code is highlighted in the info string's language through
+/// Burrow's own tags: the buffer's text is never touched, an unknown or
+/// missing language stays plain, an edit re-highlights its block (and an
+/// undo puts it back), changing the info string or removing the fence takes
+/// the highlighting away, Show Markdown Syntax keeps it, and the incremental
+/// styling equals a full restyle.
+fn code_highlighting(ed: &LiveEditor, r: &mut Report) {
+    use crate::editor::highlight::Cat;
+    let note = "# T\n\n```python\ndef f(x):\n    return \"a\"  # c\n```\n\n```weirdlang\ndef f\n```\n\n```\ndef g\n```\n";
+    ed.load(note);
+    ed.drain_highlights();
+    let at = |l, c| ed.token_at(Pos::new(l, c));
+    r.check(
+        "code in a known language is highlighted (keyword, string, comment)",
+        at(3, 0) == Some(Cat::Keyword)
+            && at(4, 11) == Some(Cat::Str)
+            && at(4, 17) == Some(Cat::Comment)
+            && at(3, 6).is_none(),
+        || {
+            format!(
+                "{:?} {:?} {:?} {:?}",
+                at(3, 0),
+                at(4, 11),
+                at(4, 17),
+                at(3, 6)
+            )
+        },
+    );
+    r.check(
+        "an unknown language and a missing one stay plain",
+        at(8, 0).is_none() && at(12, 0).is_none(),
+        || format!("{:?} {:?}", at(8, 0), at(12, 0)),
+    );
+    r.check(
+        "highlighting leaves the buffer's text alone (FILE-03)",
+        ed.text() == note,
+        || "the buffer differs".into(),
+    );
+    r.check(
+        "the fence lines and the text around the block carry no token",
+        at(2, 4).is_none() && at(0, 2).is_none() && at(5, 1).is_none(),
+        || format!("{:?} {:?} {:?}", at(2, 4), at(0, 2), at(5, 1)),
+    );
+    // An edit that turns the `def` line into a comment.
+    ed.place_cursor(Pos::new(3, 0));
+    type_text(ed, "#");
+    pump(60);
+    let during = at(3, 2);
+    ed.drain_highlights();
+    r.check(
+        "an edit re-highlights its block",
+        at(3, 2) == Some(Cat::Comment),
+        || format!("{during:?} then {:?}", at(3, 2)),
+    );
+    ed.buffer().undo();
+    pump(60);
+    ed.drain_highlights();
+    r.check(
+        "undo puts the highlighting back",
+        at(3, 0) == Some(Cat::Keyword) && ed.text() == note,
+        || format!("{:?}", at(3, 0)),
+    );
+    r.check(
+        "incremental styling equals a full restyle with highlighting on",
+        differs_from_full(ed).is_none(),
+        || "differs".into(),
+    );
+    ed.drain_highlights();
+    r.check(
+        "highlighting survives a full restyle",
+        at(3, 0) == Some(Cat::Keyword),
+        || format!("{:?}", at(3, 0)),
+    );
+    ed.set_raw(true);
+    ed.drain_highlights();
+    r.check(
+        "Show Markdown Syntax keeps the highlighting",
+        at(3, 0) == Some(Cat::Keyword) && at(4, 11) == Some(Cat::Str),
+        || format!("{:?} {:?}", at(3, 0), at(4, 11)),
+    );
+    ed.set_raw(false);
+    ed.drain_highlights();
+    // The info string changes to a language that isn't known.
+    let b = ed.buffer().clone();
+    let (s, e) = (
+        b.iter_at_line_offset(2, 3).unwrap_or(b.start_iter()),
+        b.iter_at_line_offset(2, 9).unwrap_or(b.start_iter()),
+    );
+    b.begin_user_action();
+    let mut s2 = s;
+    b.delete(&mut s2, &mut e.clone());
+    b.insert(&mut s2, "nope");
+    b.end_user_action();
+    pump(60);
+    ed.drain_highlights();
+    r.check(
+        "changing the info string to an unknown language takes the highlighting away",
+        at(3, 0).is_none() && at(4, 11).is_none(),
+        || format!("{:?} {:?}", at(3, 0), at(4, 11)),
+    );
+    // Removing the opening fence's characters ends the block.
+    ed.load(note);
+    ed.drain_highlights();
+    let b = ed.buffer().clone();
+    let (mut s, mut e) = (
+        b.iter_at_line_offset(2, 0).unwrap_or(b.start_iter()),
+        b.iter_at_line_offset(2, 9).unwrap_or(b.start_iter()),
+    );
+    b.begin_user_action();
+    b.delete(&mut s, &mut e);
+    b.end_user_action();
+    pump(60);
+    ed.drain_highlights();
+    r.check(
+        "text that stops being code loses its highlighting",
+        at(3, 0).is_none() && at(4, 11).is_none(),
+        || format!("{:?} {:?}", at(3, 0), at(4, 11)),
+    );
+}
+
 /// §6.1 G14: typing on the empty last line (or removing it) changes where
 /// the space after a block goes, so the line before it restyles too: each
```

`crates/burrow/src/dev/bench.rs`:

```diff
diff --git a/crates/burrow/src/dev/bench.rs b/crates/burrow/src/dev/bench.rs
index e0fe07a..99f1dea 100644
--- a/crates/burrow/src/dev/bench.rs
+++ b/crates/burrow/src/dev/bench.rs
@@ -146,4 +146,52 @@ fn keystroke(ed: &LiveEditor, line: i32) -> (u128, bool) {
 }
 
+/// The fenced blocks of `text` as (info string, code).
+fn fenced_blocks(text: &str) -> Vec<(String, String)> {
+    let mut out = Vec::new();
+    let mut cur: Option<(String, String)> = None;
+    for line in text.lines() {
+        match &mut cur {
+            None => {
+                if let Some(info) = line.strip_prefix("```") {
+                    cur = Some((info.trim().to_string(), String::new()));
+                }
+            }
+            Some((_, code)) => {
+                if line.starts_with("```") {
+                    out.extend(cur.take());
+                } else {
+                    code.push_str(line);
+                    code.push('\n');
+                }
+            }
+        }
+    }
+    out
+}
+
+/// ED-20: what highlighting every code block costs (reported, not judged).
+fn highlight_info(text: &str) {
+    use crate::editor::highlight::Highlighter;
+    let blocks = fenced_blocks(text);
+    if blocks.is_empty() {
+        return;
+    }
+    let mut h = Highlighter::new();
+    let mut tokens = 0;
+    let mut per_block = Vec::new();
+    let t0 = Instant::now();
+    for (info, code) in &blocks {
+        let t = Instant::now();
+        tokens += h.tokens(info, code).len();
+        per_block.push(t.elapsed().as_micros());
+    }
+    let (median, p95) = stats(per_block);
+    println!(
+        "info ED-20 highlight {} blocks: {tokens} tokens, total {:.2} ms, per block median {median:.2} ms, p95 {p95:.2} ms",
+        blocks.len(),
+        t0.elapsed().as_micros() as f64 / 1000.0
+    );
+}
+
 pub fn run(ed: &LiveEditor, original: &str) -> bool {
     let mut ok = true;
@@ -167,4 +215,6 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
     println!("info parse: median {parse_ms:.2} ms (PERF-01 re-parses per block above 8 ms)");
 
+    highlight_info(original);
+
     // PERF-03: open a note; the first screen is styled when load returns.
     // The 1 MB note takes too long to repeat, so it gets one sample and no
@@ -255,4 +305,30 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
         .collect();
     ok &= verdict("PERF-01 keystroke", warm(samples), 16.0);
+    // ED-20: a keystroke on a code line, which doesn't highlight the block
+    // (that waits for a pause), then the block's highlighting after the
+    // pause, which runs in one idle callback.
+    let code_lines: Vec<i32> = ed.with_model(|m| {
+        m.decos
+            .iter()
+            .filter_map(|d| match d {
+                burrow_core::markdown::Deco::CodeLang { line, .. } => Some(*line),
+                _ => None,
+            })
+            .collect()
+    });
+    if !code_lines.is_empty() {
+        let step = (code_lines.len() / 20).max(1);
+        let (mut keys, mut idles) = (Vec::new(), Vec::new());
+        for l in code_lines.iter().step_by(step).take(20) {
+            keys.push(keystroke(ed, *l).0);
+            idles.extend(ed.drain_highlights());
+        }
+        ok &= verdict("PERF-01 keystroke in a code block", warm(keys), 16.0);
+        ok &= verdict(
+            "PERF-01 code block re-highlighted after a pause (idle callback)",
+            warm(idles),
+            8.0,
+        );
+    }
     println!(
         "info keystroke split: parse median {:.2} ms, restyle median {:.2} ms",
```

`crates/burrow-core/src/fixture.rs`:

```diff
diff --git a/crates/burrow-core/src/fixture.rs b/crates/burrow-core/src/fixture.rs
index 23cbd41..99d4706 100644
--- a/crates/burrow-core/src/fixture.rs
+++ b/crates/burrow-core/src/fixture.rs
@@ -147,4 +147,25 @@ pub fn long_note(lines: usize) -> String {
 }
 
+/// A note of `blocks` python code blocks of `block_lines` dense lines each
+/// (3 lines repeat: a def with a type, a comment, a return with a string
+/// and a number), with headings and filler between them. The code
+/// highlighting stress case (ED-20): `code_note(60, 138)` is about 11,000
+/// lines.
+pub fn code_note(blocks: usize, block_lines: usize) -> String {
+    let unit = "def total(xs: list[int]) -> int:\n    # sum them\n    return sum(x * 2 for x in xs) + 12  # done\n";
+    let mut out = String::new();
+    for i in 0..blocks {
+        out.push_str(&format!(
+            "## Part {i}\n\nSome text about part {i} with **bold** text.\n\n```python\n"
+        ));
+        for _ in 0..block_lines / 3 {
+            out.push_str(unit);
+        }
+        out.push_str("```\n\n");
+        out.push_str(&"Filler paragraph.\n\n".repeat(20));
+    }
+    out
+}
+
 /// A note of at least `bytes` bytes, built the same way (PERF-03's 1 MB
 /// fixture).
```

`crates/burrow-core/examples/fixtures.rs`:

```diff
diff --git a/crates/burrow-core/examples/fixtures.rs b/crates/burrow-core/examples/fixtures.rs
index dc084b2..74a7fc3 100644
--- a/crates/burrow-core/examples/fixtures.rs
+++ b/crates/burrow-core/examples/fixtures.rs
@@ -1,4 +1,4 @@
 //! Write the editor fixtures: `cargo run -p burrow-core --example fixtures -- DIR`.
-//! Writes `r1.md`, `spacing.md`, `long-5000.md` and `big-1mb.md` into DIR (TEST-02, TEST-03),
+//! Writes `r1.md`, `spacing.md`, `long-5000.md`, `code-60x138.md` (60 python blocks of 138 dense lines, the ED-20 stress case) and `big-1mb.md` into DIR (TEST-02, TEST-03),
 //! and the PERF-05 vault (5,000 notes, seed 1) into `target/fixture-vault`, apart from DIR.
 
@@ -6,5 +6,5 @@ use std::path::Path;
 
 use burrow_core::fixture::{
-    EOF_CALLOUT_NOTE, EOF_QUOTE_NOTE, SPACING_NOTE, long_note, r1_note, sized_note,
+    EOF_CALLOUT_NOTE, EOF_QUOTE_NOTE, SPACING_NOTE, code_note, long_note, r1_note, sized_note,
     write_fixture_vault,
 };
@@ -18,4 +18,5 @@ fn main() -> std::io::Result<()> {
     std::fs::write(dir.join("eof-callout.md"), EOF_CALLOUT_NOTE)?;
     std::fs::write(dir.join("long-5000.md"), long_note(5000))?;
+    std::fs::write(dir.join("code-60x138.md"), code_note(60, 138))?;
     std::fs::write(dir.join("big-1mb.md"), sized_note(1 << 20))?;
     // Not under `dir`: fidelity runs point at `dir` and must never index it.
```

`docs/superpowers/specs/2026-11-08-burrow-v1-design.md`:

```diff
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index e61a247..63b3881 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -2129,4 +2129,9 @@ with rabbit ears, in `design/icon/`).
   remembered app-wide. The `spell-check` setting works now; its switch in
   Preferences comes with milestone 8.
+- **Code blocks over 150 lines stay monospace-only** (ED-20, controller). A
+  block is highlighted in one idle callback, and a dense 300-line block costs
+  about 14 ms to re-highlight, over PERF-01's 8 ms idle chunk; 150 lines
+  keeps it within. A block that grows past 150 lines loses its colours.
+  v1.x may lift the cap by highlighting in slices.
 
 ## 21. Revision history
```

- [ ] **Step 3: Unit tests, lint, format**

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`
Expect: all pass (new tests: `finds_fenced_blocks_and_their_code_lines`, `an_empty_block_has_no_code_lines`, `indented_code_is_not_a_fenced_block`, `the_scheme_gives_every_category_its_own_code`, `code_token_colours_follow_the_mockups`, `light_code_tokens_are_readable_on_the_code_background`).

- [ ] **Step 4: Fidelity**

```sh
export BURROW_XVFB_CONTAINER=burrow-m7-t7
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md
```
Expect: 0 FAIL. The new `code_highlighting` check prints PASS for: known language highlighted (keyword, string, comment); unknown and missing languages plain; text untouched; fences and surrounding text untagged; an edit re-highlights its block; undo restores; incremental equals full; survives a full restyle; (`code_highlighting_after_edits`, through the real 150 ms debounce) a block highlighted after a load with no help, lines inserted above move its tokens, an edit in the block plus one above inside one pause both land, removing the closing fence keeps it highlighted; Show Markdown Syntax keeps it; info string changed to an unknown language clears it; text that stops being code clears it.

- [ ] **Step 5: Bench**

```sh
tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md
```
Expect all PASS, including `PERF-01 keystroke in a code block` (median about 6 ms, target 16) and `PERF-01 code block re-highlighted after a pause (idle callback)` (median 0.15 ms, target 8). Stress, `tools/xvfb/run.sh --release --bench target/fixtures/code-60x138.md`: keystroke in a code block 11.2 ms, re-highlight 5.8 ms median (its `structural edit, idle chunk` FAIL is there without this task too).

- [ ] **Step 6: Screenshots**

Make a note `target/hlvault/Code.md` with a `bash`, a `python`, a `rust`, a `weirdlang` and an unlabelled fenced block, then:
```sh
tools/xvfb/drive.sh hl "wait 2" --dev-open target/hlvault/Code.md
tools/xvfb/drive.sh hld "wait 2" --dev-open target/hlvault/Code.md --dark
tools/xvfb/drive.sh hlraw "wait 2" --dev-open target/hlvault/Code.md --raw --cursor 8:3
```
Look at each beside `design/mockups/R1-Reference-light.png` and `R2-Reference-dark.png`. Expect: keywords in the accent colour at weight 500 (R1's `.k`), functions purple (`.f`), strings green, numbers orange, comments grey italic; the weirdlang and unlabelled blocks plain monospace; dark mode recoloured; the raw shot keeps the colours with the fences revealed.

- [ ] **Step 7: Commit**

```sh
git add crates && git commit -m "feat(app): code block highlighting (ED-20)"  # the review fixes may be folded in
```

### Task 8: Close out milestone 7

- [x] **Step 1: Merge.** Merge `m7-draft` into `m7-writing` once Ben has approved this plan.
- [x] **Step 2: Verify.** `cargo test --workspace`, clippy and fmt; fidelity r1, spacing, home-server (`docs/spike/home-server.md`) and long-5000 (release) at 0 FAIL; the bench; PERF-05 (`cargo run --release -p burrow-core --example index_bench`); the leak probe; the pot.
- [x] **Step 3: Final review** of the whole branch on the most capable model; one fix round, one scoped re-review.
- [x] **Step 4: As built.** Append an "As built" section to this plan.
- [x] **Step 5: Ben's checklist.** Hand it to Ben, in fish. Anything he reports is fixed or logged before the merge.

**Ben's checklist (exit: build a note using only the insert menu, paste screenshots into a note inside a folder, check spelling suggestions):**
1. Insert menu: `/` on an empty line, Ctrl+/, Insert…; filter (`/warn`); every item, including Image… (images first, then All Files); Esc; Ctrl+A still selects all; keyboard only; compare with B5 and D4, light and dark.
2. Tables: insert, Tab, Shift+Tab, Enter, Ctrl+Shift+Enter, Esc; re-alignment only after an edit; a table inside a list item; compare with B6. Look at the hint bar's corners, shadow and arrow (Xvfb can't draw them), including after inserting near the window's bottom. Revealed rows sit about 34 px apart against B6's 24 px (the existing ED-12 style): fine, or change it?
3. Callouts: insert, the picker, Esc keeps Note, reopening from the icon and with Ctrl+Enter on the first line; the title stays selected after a choice (unproven on Wayland); the picker's look and icon colours against B7, light and dark. Danger uses the editor's filled icon, not B7's outlined "!".
4. Lists and quotes: Enter continuing and ending, Enter then Tab (no heading flash), Enter on an empty nested item outdents, Tab/Shift+Tab, numbered lists; quotes and nested quotes; formatting keys with and without a selection; Ctrl+K; pasting a URL over text. After indenting an item, is a stale bullet left behind?
5. Images and files: paste a real screenshot into a note inside a folder; drop images and a PDF from Files (the PDF goes in inline); drop a file already in the vault; drag a word within a note (it still moves); copy an image in Firefox and in Chromium, then Ctrl+V; undo.
6. Spell check: underlines only in prose (aliases checked; code, URLs, link targets and tags not), right-click suggestions, Add to Dictionary, switching language; typing straight after opening a large note.
7. Code blocks: highlighting in a few languages, light and dark. R1's `restic` stays plain (the shell grammar doesn't mark commands).
8. Feel: undo after each helper, dark mode across everything new.

## As built

### Commits by task
| Task | Commits |
|---|---|
| 0 Planning decisions, plan | 6523d3f (skeleton, Ben's rulings), 862ad50 (plan) |
| 1 The insert menu | 721764c, d905128, 2609a7c |
| 2 Tables | cef3e21, f067494, 27996bf |
| 3 Callouts and the type picker | cfb11a7, 3e31862 |
| 4 Lists, quotes, formatting, URL paste | 47a3089, ef84aa6, 7282eab |
| 5 Pasted and dropped images and files | b15def0, 42806f5; merge 269094b |
| 6 Spell check | 3b5ec65, 92a4321, 724e27b; merge 98ea013 |
| 7 Code block highlighting | d74baa6, 6e766ad; controller 55248a3; merge 874f353 |
| 8 Close out | 9a609c7 (merge), b8f4ac5, 4128f88, 3310d28, 88216a5 (final review) |

### How it differs from the original plan
- **Drafted from code.** As in milestones 3 to 6, every task was built and reviewed on `m7-draft`, and this plan records that code. Execution was the merge (9a609c7) plus Task 8.
- **Stage A ran in parallel** (Tasks 5, 6 and 7 in their own worktrees), and stage B in order (4, 2, 3, 1), since the key handlers share `editor/mod.rs`.
- **Spell check draws its own underline.** An underlined text tag made GTK re-measure lines and broke PERF-01 just after a load; Burrow now draws the wavy line itself (§20).
- **No icon look-ups per keystroke.** The image overlays re-set their placeholder icon on every keystroke (about 22 per keystroke). They now set it only when it changes, and the bench fails if typing sets one.
- **Close-out fix (b8f4ac5).** The spell-check skip tag trimmed leading punctuation from each restyle chunk's piece of a range, so a code block crossing a chunk boundary was tagged differently by incremental and full restyles (long-5000 failed). It now trims at the range's start, then clips.

### Rulings
Every ruling is in spec §20 under "Decided while planning milestone 7", with its reason and cost. Ben is most likely to notice:
- **Code:** blocks over 150 lines stay plain monospace. The light theme's function colour is `@purple_4` (#813d9c), darker than the mockup, to meet 4.5:1.
- **Tables:** a `|` in inline code splits the cell, as GFM does; write `\|`.
- **Attachments:** images go on their own line; other files go inline at the drop point. Image… from the insert menu gets ED-13's blank lines. Copied files get Windows-safe names, with " 1" on a clash. With text and an image on the clipboard, Ctrl+V pastes the text.
- **Spell check:** wikilink aliases are checked; link targets, tags, embeds and code aren't. A right-click moves the cursor to the word.
- **Ctrl+Enter** on a line that isn't a task does nothing.
- **Callouts:** the title follows a type change only while it's still the default; inserting and choosing a type are two undo steps.

### Final review (Task 8 Step 3)
- **Fixed (Critical):**
  - A single non-ASCII character (é, 日, an emoji, →) alone on an indented line under a list item panicked the parser: on open, while typing, and in the index worker (3310d28, with regression tests).
  - A reload during a paste, drop or Image… made the pending spot cover the whole note, so the link replaced the note's text. Ben ruled (2026-11-30) that the link goes in at the cursor of the reloaded note, deleting nothing; the spot now carries a text generation (88216a5, §20).
- **Fixed (Important):** an image pasted or dropped in a table or code block became a table row or plain code. Ben ruled it goes after the block, with ED-13's blank lines (88216a5, §20).
- **Fixed (Minor):** a URL pasted over a selection in front matter stays plain text (Ben's ruling); a file link where front matter ends the note no longer breaks the closing `---`; `|` in a file name is escaped in link text; the spell-skip pass skips markers outside the restyled span; the code colour scheme is built once per process.
- **Re-review:** approved, no new Critical or Important issues.

### Known limits
- **Containers:** an image placed after a table or code block inside a quote or list item goes at column 0, so it ends the quote or list (§20).
- **Code in quotes and lists:** highlighting sees the `> ` prefix or list indent as part of the code, which can mis-tokenise the first column.
- **Formatting toggle:** a literal `*` mid-text can stop Ctrl+B or Ctrl+I toggling off.
- **Stale bullet:** a bullet may be left drawn after indenting an item (pre-existing; on the checklist).
- **Attaching during a vault move** isn't held back.
- **Keystroke timing** is bimodal (about 8 or 14 ms at p95 across runs), all within target.
- **Not driven automatically** (on Ben's checklist): popover corners and arrows, the Wayland selection after a callout choice, real screenshot and browser image pastes, drags from Files and within a note.

### Final verification (88216a5)
- **Checks:** `cargo fmt --check`, clippy `-D warnings` and `cargo test --workspace` (1,136 tests) are clean.
- **Fidelity:** at b8f4ac5, r1 351/0, spacing 297/0, home-server 328/0, long-5000 (release) 335/0 (find suite skipped). After the final fixes, r1 357/0.
- **Bench (release, long-5000):** every check passes. Keystroke median 7.5–8.3 ms, p95 9.2–9.7 ms; in a code block p95 9.2 ms; during the first spell check after a load p95 7.3 ms; no icon sets; open, first screen styled median 25 ms.
- **PERF-05:** corpus fill 91 ms, 70.1 MB held; searches median 7.7–45.8 ms (target 150 ms).
- **Leak probe:** 20 switches, 0 alive (buffer, view, scroller, header, properties, editor, find bar), on the sample vault with find open.
- **pot:** 235 entries.

### Ben's checklist, round 1 (2026-12-01): fixes

Ben's report was fixed in three batches, each implemented in its own
worktree, reviewed, fixed and merged into `m7-writing`. Every behaviour
change is in spec §20 under "Ben's milestone 7 checklist, round 1".

- **Batch A** (merge 87d2ce3: 638c4c9, 6feb52f, 472c1ef, b50b0f9):
  - **Popover arrows (A1):** every arrowed popover is pointed through
    `popover_anchor`, so its arrow sits 32 px in from the start edge. A
    source-scan unit test and a runtime audit stop a new popover from
    bypassing it.
  - **`/` filter (A2):** finds callout types by alias (`/info`, `/error`).
  - **Table hint (A3):** shows whenever the cursor is in a table.
- **Batch B** (merge 089dd86: 5403983, f169cea), code blocks while typing:
  - **Inset (B1):** new and empty last code lines take the code inset on
    their own frame.
  - **Fences (B2):** revealed fences line up with the code.
  - **Tab (B3):** Tab is four spaces after any list or quote prefix, and
    tabs show 4 columns wide in code and in prose (prose was 8).
  - **Cursor at the end (B4):** an unclosed fence takes the note's empty
    last line.
  - **Typed text (B5):** keeps its token's look on the keystroke's frame,
    through a synchronous re-highlight of up to 3 edited lines.
  - **`/` menu (B6):** never opens in code.
- **Batch C** (merge cd1833e: 3bc994f, 22b56ec, 915fa62):
  - **Renumbering (C1):** ordered lists an Enter, Tab or Shift+Tab touched
    are renumbered at each level.
  - **Callout header (C2):** Enter and Tab on a callout header go to the
    body.
  - **Spell check language (C3):** starts in the system language, else an
    installed dictionary of the same language (plain `en_US` before
    `-large`).
- **Also:**
  - 4fc2e4c: the hidden-letter spell check skips notes that hide no
    letters, which fixed eof-quote's FAIL.
  - 75baddd: pot references refreshed.

Known limits added:
- Deleting an item's line (Backspace, cut, typing over) doesn't renumber.
  Fixed in follow-up D (m7-fix-d): plain edits that add or remove a line
  break renumber (§20 "Ordered lists are renumbered").
- Renumbering reads 400 lines on each side of the cursor.
- The note's empty last line keeps the body font's height until its first
  character is typed.
- Empty code lines inside a block are about 6 px shorter than code lines.
  This predates the round.
- An indented (not fenced) code block keeps GTK's Tab.
- MenuButton popovers are placed by GTK and are outside the guard.

Verification on 75baddd:
- fmt and clippy clean; `cargo test --workspace` 1157 passed.
- Fidelity, 0 FAIL on every note:

  | Note | PASS | SKIP |
  |---|---|---|
  | r1 | 394 | 0 |
  | spacing | 340 | 9 |
  | home-server | 371 | 2 |
  | eof-quote | 309 | 18 |
  | eof-callout | 315 | 16 |
  | long-5000 (release) | 379 | 0 |

- Release bench 19 PASS:
  - keystroke p95 10.75 ms
  - in a code block 10.39 ms
  - at an unclosed fence at the note's end 9.28 ms (75.42 ms before the
    review fix)
  - with find open 12.19 ms
- Leak probe PASS, `index_bench` 0 FAIL.

### Ben's re-check (2026-12-02): renumbering after deletions

Ben confirmed every round 1 fix apart from one: deleting an item didn't
renumber, and he asked for that to be fixed before continuing.

Merge b087b65 (7b96011, 1ae9eaf, 2593db0) fixes it. Any user edit that adds
or removes a line break renumbers the ordered lists around it:
- Backspace or Delete joining two lines.
- A selection deleted, cut, typed over or pasted over.
- A paste or drop containing line breaks.
- GtkSourceView's move-lines and join-lines.

The renumbering is in the edit's own undo step. Undo, redo, note loads and
Burrow's own edits don't trigger it.

A deletion that removes a list's first item keeps the list's start (my
ruling). Counting from the new first item showed `2.` and left a sub-list
as plain text. Only the list that lost items keeps its start.

Review fixes:
- A kept start leaked onto a separate later list.
- The work grew as roughly n³ with the list's length (about 1.1 s on a
  4000-item list); it's now linear, about 0.2 ms.
- HTML blocks were renumbered.

Known limits (spec §20):
- A kept-start sub-list after a blank line isn't renumbered.
- A deletion before the re-parse in the same main-loop turn counts the list
  from its new first item.
- Dragging isn't checked headless.
- The bench check "keystrokes set no image placeholder icon" fails about 2
  runs in 3 on 784ada9 as well, so it predates this fix. It passed in this
  round's runs.

Verification:
- On m7-fix-d (2593db0):
  - fmt and clippy clean; 1167 tests pass.
  - Fidelity: r1 404 PASS / 0 FAIL; long-5000 (release) 389 PASS / 0 FAIL.
  - Release bench: all rows PASS, keystroke p95 8.7 and 10.3 ms.
- On the merge:
  - Fidelity, 0 FAIL on every note:

    | Note | PASS | SKIP |
    |---|---|---|
    | spacing | 350 | 9 |
    | home-server | 381 | 2 |
    | eof-quote | 319 | 18 |
    | eof-callout | 325 | 16 |
    | r1 | 404 | 0 |

  - Leak probe PASS; `index_bench` 0 FAIL.

### Ben's checklist (2026-12-02)

Passed. Round 1 (2026-12-01) issues were fixed in batches A, B and C; the
re-check found deletions didn't renumber, fixed in D; Ben approved the merge
on 2026-12-02.
