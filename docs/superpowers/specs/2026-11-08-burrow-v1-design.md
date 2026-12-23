# Burrow v1: requirements and design

Date: 2026-11-08 · Status: v1 complete (merged 2026-12-13); revision history in §21 · Owner: Ben Paulsen

Burrow is a native GNOME notes app for plain Markdown vaults: Obsidian-style
linking and organisation, rendered live in a single pane, built with Rust,
GTK 4, libadwaita and Relm4. Linking and structure are always available and
never required, so a vault can be a tidy knowledge base or a pile of loose
notes.

This document is the source of truth for v1. Requirement IDs (`VLT-03`,
`ED-12`, …) are referenced by the implementation plan and by commit messages.
**MUST** means required for v1; **SHOULD** means expected but may slip to v1.x
with Ben's agreement; **v2** and **Later** items are out of scope and listed
only so v1 doesn't paint itself into a corner. Where this document is silent
on behaviour the user would notice, ask Ben (see `AGENTS.md`).

Companion material in this repository:

| Path | What it is |
|---|---|
| `design/mockups/*.png` | Every v1 screen, rendered at 1:1 (board IDs in §19) |
| `design/generator/` | Source of the mockups, including the reference colour palette |
| `docs/spike/FINDINGS.md` | Results of the editor feasibility spike. **Read before touching the editor.** |
| `docs/spike/src/` | The spike's code: a working reference for the live-preview technique (see its README for what *not* to copy) |
| `design/icon/burrow-interim.svg` | Interim app icon |

Board IDs in this document (A1, B1, …) always mean the mockup boards in §19.
The spike's findings use "B1" for the layout option that was chosen. That is
unrelated to board B1, Add Property.

---

## 1. Goals and non-goals

**Goals**

1. Plain files are the truth. A vault is an ordinary folder of `.md` files.
   Burrow never rewrites a file the user didn't edit, and the bytes on disk
   are exactly what was typed.
2. Live rendering in one pane, Typora-style: syntax hides except for the
   element being edited. No split preview.
3. Looks and behaves like a first-class GNOME app (libadwaita patterns, HIG
   wording, light and dark, adaptive down to phone width).
4. Opens an existing Obsidian vault and just works: same link syntax and
   resolution, callouts, front matter, property types, image embeds.
5. Organisation is optional: folders, links, tags and properties are all
   there, but a note can be a loose file at the vault root.

**Non-goals for v1**: sync, accounts, plugins, graph view, mobile-specific
touch editing, collaborative editing, rendering raw HTML, multiple vaults
open at once, opening individual files from Files or the command line
(Later).

## 2. Scope by version

| Area | v1 | v2 | Later |
|---|---|---|---|
| Vault | Folder vault, sidebar tree, file watching, trash | Tabs | Multiple vaults at once, sync, open file from Files |
| Linking | Wikilinks, aliases, heading links, backlinks, rename/move updates links, unresolved links | Note/PDF embeds, block references | Graph view |
| Organising | Folders, `#tags`, typed properties editor | Views over note properties | Daily notes, templates |
| Editor | Live rendering (§6), insert menu, image embeds and size hints | Inline typed tables (Loop-style), editing inside the table grid, Mermaid, footnotes, drag-resize images, file attachments, HTML paste | Math, plugins |
| Finding | Quick switcher, full-text search, tag filter, find in note | Find and replace | Saved searches |

Footnotes, Mermaid, math, note embeds (`![[Note]]`) and block references
(`[[Note#^id]]`) are **displayed as plain text** in v1, never mangled and
never hidden.

## 3. Platform and stack

- **Language/toolkit**: Rust (edition 2024), Relm4 0.11 (`libadwaita`,
  `gnome_49` features), gtk4-rs 0.11, libadwaita-rs 0.9, sourceview5 0.11
  (`v5_22`), comrak 0.59 for Markdown parsing.
- **Minimum platform**: GNOME 51 runtime (GTK 4.24, libadwaita 1.10,
  GtkSourceView 5.22). This is what the spike was proven on.
- **App ID** `tech.benpaulsen.Burrow`; licence GPL-3.0-or-later.
- **Other crates (suggested, not mandated)**: `notify` + `notify-debouncer-full`
  for recursive file watching; `nucleo-matcher` for fuzzy matching;
  `saphyr` or `yaml-rust2` for *reading* YAML; `libspelling` for spell check;
  `gettext-rs` for translations; `tempfile` and `proptest` for tests.
- **Structure** (MUST): a Cargo workspace with
  - `crates/burrow-core`: pure Rust, no GTK. Markdown model, link resolution
    and rewriting, title derivation, front-matter editing, vault index,
    search, file I/O. Fully unit-testable.
  - `crates/burrow`: the GTK/Relm4 application, including the live editor.
- **No web views.** WebKitGTK and web editors are ruled out. If the
  GtkSourceView approach ever proves unworkable, the fallback is a custom
  text widget, not a web view.

---

## 4. Vault

**VLT-01** A vault is a folder. Burrow lists `.md` files (exactly that
extension, any case) and folders inside it, recursively.
- **Ignored:** dot-files and dot-folders (`.obsidian/`, `.git/`, `.trash/`,
  `.burrow/`).
- **Symlinks:** symlinked folders are not followed (loop risk). Symlinked
  `.md` files are listed.
- **Sidebar contents:** notes and folders only, so images and other files
  don't appear there. The index still knows about image files, so it can
  resolve embeds and rename them.
- **Large files:** a note larger than 10 MB opens as plain, unrendered,
  read-only text with an info banner: "This note is too large to edit in
  Burrow."

**VLT-02** Burrow's own per-vault data lives in `.burrow/` at the vault root:
- `settings.json`: vault preferences (§12)
- `state.json`: the auto-titled notes set, windows and their open notes,
  expanded folders, window sizes and sidebar visibility
- `types.json`, when Obsidian's isn't used (PROP-03)
- an optional index cache.

App-wide state lives in GSettings: last vault, recent vaults, and editor
preferences. Deleting `.burrow/` must never lose user content.

**VLT-03** First run (board **F3**): a welcome window offering **Create a
Vault** (folder chooser defaulting to a new `~/Documents/Notes`) and **Open
Existing Folder…**. Copy: "Welcome to Burrow" / "Plain Markdown notes in a
folder you own. Start a new vault, or open an existing one, even from
Obsidian."

**VLT-04** Burrow reopens the last vault on launch and restores its windows
from `state.json`. If the vault folder is gone, it shows the welcome window
(F3) with an error banner: "The vault at <path> couldn’t be found."

**VLT-05** Vault switcher (board **D3**): the vault name in the sidebar header
opens a popover listing recent vaults (name and path, a check on the current
one), then **Open Folder as Vault…**, **New Vault…**, and **Show in Files**.
Switching saves everything (FILE-04 applies), closes the vault's other
windows, and opens the chosen vault in the current window. One vault is open
per app instance.

**VLT-06** The term in the UI is **vault**.

**VLT-07** Files on disk are the source of truth. The in-memory index (titles,
headings, links, tags, properties, text for search) is rebuilt from the files
at startup on a worker thread. The UI is usable before indexing finishes.
Until it has, search and backlinks show a spinner, and link styling treats
everything as resolved. Target: see PERF-05.

**VLT-08 File watching.** Burrow watches the vault recursively. Outside
additions, removals and renames reach the sidebar and index within 1 s.
- **Burrow's own writes:** recognised by comparing the file's content hash
  with the last one Burrow wrote, not by timing, and ignored.
- **Open note changed on disk:**
  - **No unsaved edits:** reload silently, keeping the cursor and scroll
    position as close as possible.
  - **Unsaved edits:** show the conflict banner (**E1**), styled as an error.
    "This note was changed by another app while you were editing it."
    Buttons: **Keep Mine** (flat) and **Reload** (destructive).
    - **Keep Mine** writes the buffer to disk immediately.
    - **Reload** replaces the buffer with the disk version (undoable).
- **Open note renamed or moved outside Burrow** (the watcher reports a
  rename): the window follows the file to its new path, with no banner.
- **Open note deleted outside Burrow:** the same banner reads "This note was
  deleted by another app.", with **Keep Mine** (re-creates the file
  immediately) and **Close Note**.

**VLT-09** Flatpak (packaging is the last milestone): the vault can live
anywhere in home, and the document portal breaks inotify watching. The
manifest therefore uses `--filesystem=home`, with a justification in the
metainfo.

## 5. Notes, titles and files

**NOTE-01** A note's title **is** its filename without `.md`.
- **Display:** the title is a large editable field above the body (boards
  **A1**, **A3**), part of the note header (ED-24).
- **Committing an edit:** Enter or focus leaving the field. Esc reverts.
  Typing in the field alone renames nothing.

**NOTE-02 New notes.** Notes are created by Ctrl+N, the New Note button, and
the New Note items in **D2** and **D5**.
- **Where:**
  - in the folder of the sidebar's selected item (a selected folder, or a
    selected note's parent folder)
  - at the vault root if nothing is selected, or if the vault preference
    "Create New Notes In" is "Vault Root".
- **On disk:** the file is created immediately as `Untitled.md` (made unique
  by NOTE-03's rule).
- **Display:** it opens in the current window with the cursor in the body.

**NOTE-03 Title follows the first line.**
- **Which notes:** only notes created through NOTE-02 start *auto-titled*.
  Notes created with a name ("Create note “…”" in the quick switcher or in
  autocomplete, or clicking an unresolved link) are *fixed* from the start.
- **What fixes it:** an auto-titled note becomes fixed for good when:
  - the user commits a title (the title field, F2, or a menu's Rename), or
  - any other note links to it (detected by the index). Block-reference links
    and note embeds count (Ben, 2026-11-15).

  Moving a note does not fix its title.
- **While auto-titled:**
  - **When it renames:** the filename is derived from the first non-empty
    line of the body (after any front matter). This is debounced with
    autosave (FILE-02) and also runs when the note closes.
  - **What it renames:** auto-title renames never rewrite links (nothing links
    to an auto-titled note, by definition) and show no toast.
  - **How it looks:** the title field shows the derived name in the faint
    text colour (board **A3**). There is no other hint.
- **Derivation** (`burrow_core::title::derive_title`):
  1. Strip Markdown syntax: block prefixes, and emphasis and link punctuation,
     keeping link and alias text.
  2. Replace `/ \ : * ? " < > | # ^ [ ]` with spaces, and collapse
     whitespace.
  3. Trim. Drop leading dots, and trailing dots and spaces.
  4. Truncate to 80 characters at a word boundary.
  5. An empty result gives "Untitled".
- **Collisions:** compared case-insensitively within the same folder; " 2",
  " 3" and so on is appended. The same name in a different folder is
  allowed.
- **Empty notes:** an auto-titled note whose body is empty (whitespace only,
  no front matter) is deleted outright, not trashed, when the window
  navigates away from it or closes.
- **Storage:** the auto-titled set is in `.burrow/state.json`. A note that
  isn't in it is fixed.

**NOTE-04 Rename** via the title field, F2, the note menu (**D1**), or the main
menu (**D4**).
- **Invalid titles:** validation (`validate_title`) rejects an empty title,
  the characters in NOTE-03 step 2, a leading dot, trailing dots or spaces,
  and more than 250 bytes. Invalid characters are refused as you type, with a
  tooltip.
- **Taken names:** a name already used in the same folder (compared
  case-insensitively) puts the field in its error state with the tooltip "A
  note with this name already exists", and doesn't rename.

**NOTE-05 Rename and move update links.** Renaming or moving a note, a folder
or an image rewrites every reference whose **resolved target** (LINK-01) is
the renamed item. Matching is never by text, because another note may share
the name.
- **What is rewritten:**
  - wikilinks in every form: `[[Old]]`, `[[Old|alias]]`, `[[Old#Heading]]`,
    `[[Old#^id]]`, `[[folder/Old]]`, `[[Old.md]]`
  - embeds: `![[Old]]` and `![[img.png|300]]`
  - Markdown links, `[x](Old.md)`, `[x](../folder/Old.md)` and
    `[x](<Old note.md>)`, keeping each link's original style of URL-encoding
    or angle brackets
  - Markdown images
  - reference definitions (`[label]: Old.md "Title"`; only the destination
    changes)
  - wikilinks in quoted front-matter strings (`related: "[[Old]]"`); only
    the `[[…]]` text changes, and never to text containing a quote or
    backslash
  - for a folder, every reference to any note or image beneath it.
- **Moves protect other links** (Ben, 2026-11-15): for every link in a note,
  take what it resolved to before (`old`), and where that item is after the
  move (`want`). If the link's text, read from the note's new location,
  doesn't resolve to `want`, it is rewritten per LINK-06. So a move that would
  make an unrelated `[[Other]]` mean a different note (`B/Other.md` moves to
  the root, and `[[Other]]` in `C/` meant `C/Other.md`) rewrites that link to
  `[[C/Other]]`. Links that still resolve to `want` are left as written.
  Unresolved links stay as they are.
- **What is left alone:** links inside inline code, code blocks, HTML
  comments and HTML blocks, and unquoted front matter.
- **Link text:** every rewritten link uses the *link writing rule* (LINK-06).
  Only the link target text changes; the rest of each file is untouched
  byte-for-byte.
- **Notes open in a window:** the change is applied to their buffer as one
  undo step and saved by the normal autosave.
- **Atomicity:**
  1. Write every changed file to a temporary file first.
  2. Then rename them all into place.
  3. If any step fails, rename back the ones already done.
  4. Show an error toast: "Couldn’t update links in “Name”". The rename
     itself is then also reverted.
- **Toast** (**E2**): "Updated links in N notes" with **Undo** (nothing is
  shown when N = 0).
  - **Undo** applies the inverse rename and the inverse rewrite to the files'
    *current* contents, so later edits survive.
  - Files whose link text no longer matches are skipped, and a toast says so.

**NOTE-06 Move.** Drag a note or folder onto a folder in the sidebar, onto
the empty area to move it to the root, or use **Move To…** (a dialog listing
the vault's folders).
- **Links that point at the moved items** are rewritten if their resolution
  changes, per NOTE-05.
- **Links inside the moved items** are rewritten if their resolution would
  change because of the new location: for example a relative path, or a
  shortest-path name that resolved through the same-folder preference.
- **Links in other notes that the move would capture** are rewritten to keep
  their target (see "Moves protect other links", NOTE-05).

**NOTE-07 Delete** (board **E3**).
- **Trashing a note** (**Move to Trash**: Delete in the sidebar tree, or the
  menus):
  - The item disappears straight away from the sidebar, the index, search,
    backlinks, the quick switcher and link resolution.
  - A toast "“Gift ideas” moved to trash" offers **Undo**.
  - The actual trashing (`gio::File::trash`) happens 6 s later, or on quit,
    whichever comes first. Undo cancels it.
  - Toasts use high priority, so a new deletion replaces the previous toast,
    and the previous deletion commits at that moment.
  - Creating an item with the same name as one waiting to be trashed commits
    the pending trash first.
- **Folders:** deleting a folder that contains files first asks (board
  **E4**): "Move “Recipes” to Trash?" / "The folder and the N files in it
  will be moved to the trash. You can restore them from Files." [Cancel] [Move
  to Trash (destructive)]. N counts every file, not just notes. Once
  confirmed, the folder follows the same pending-trash flow and toast.
- **If trashing fails** (some filesystems have no trash), Burrow asks: "Delete
  “Name” Permanently?" / "This location has no trash. It can’t be undone."
  [Cancel] [Delete (destructive)].
- **Deleting the open note:** the window opens the most recently viewed
  other note, or the empty state (**E5**).

**FILE-01 Encoding and line endings.**
- **Encoding:** files must be valid UTF-8 with no NUL bytes. Any other file
  opens **read-only** with an error banner, "This note isn’t valid UTF-8 text,
  so Burrow won’t edit it.", and is never autosaved.
- **Byte-order mark:** a leading BOM is preserved byte-exactly (it stays in
  the buffer). Front-matter detection skips it.
- **Line endings:** detected per file from the first line break. Saving makes
  every line ending consistent with the detected one: stray LFs in a CRLF
  file become CRLF, and stray CRLFs in an LF file become LF
  (`burrow_core::fs::normalize_line_endings`). New files use LF.
  - In a CRLF file, newlines that are typed or pasted are inserted as `\r\n`.
  - Files without a trailing newline are not given one.
- **Positions:** core positions follow GTK's line breaking (`\n`, `\r\n`, a
  lone `\r`, U+2029). This is already implemented and tested in
  `burrow_core::markdown`.

**FILE-02 Autosave**, with no Save button.
- **When:** 1 s after the last edit, when switching notes, when closing the
  window, and on quit.
- **How:** writes are atomic: a temporary file in the same folder, fsync,
  rename over the original, keeping its permissions
  (`burrow_core::fs::write_atomic`). If the note's path is a symlink, Burrow
  writes to the resolved target path, so the link survives. Notes whose file
  permissions are read-only (for example 0444) are still saved: the rename
  replaces the file whatever its mode.
- **Conflict check:** immediately before writing, Burrow checks the file's
  current content hash against the last version it read or wrote. If they
  differ, it doesn't write, and treats the situation as an outside change
  (VLT-08).

**FILE-03** Burrow never writes a file it hasn't changed. That covers
opening, indexing, revealing or hiding syntax, resolving links, and moving
through a table (ED-14). This is enforced by tests (§17).

**FILE-04 Failed saves.**
- **Display:** a failed write shows a persistent toast, "Couldn’t save
  “Name”", with **Retry**. The note stays dirty and retries on the next
  edit.
- **Leaving:** closing the window, switching vault, or quitting while any
  note has a failed save asks first: "Unsaved Changes" / "“Name” couldn’t be
  saved." [Cancel] [Discard (destructive)] [Try Again (suggested)].

## 6. Editor: live rendering

The spike (`docs/spike/FINDINGS.md`) proved the approach and found the GTK
problems that must be worked around. The technique is mandatory:

**ED-01 The view.** The editor is a GtkSourceView 5 `View` subclass whose
buffer holds **exactly** the file's text.
- **Styling:** `GtkTextTag`s. Syntax is hidden with an `invisible` tag.
- **Language:** the buffer has **no** `GtkSourceLanguage`, and its syntax
  highlighting is off, so it doesn't fight Burrow's tags.
- **Overlays:** checkboxes, images and table grids are widgets placed over
  the text with `gtk_text_view_add_overlay`. They are *display* widgets with
  routed clicks (G5).
- **Interactive content stays out of the overlays:** the title field and
  properties block are a header widget, not overlays (ED-24).
- **Backgrounds:** rounded backgrounds (callouts, code blocks, tag and code
  pills) are drawn in `snapshot_layer`.
- **No child anchors:** they insert placeholder characters.

**ED-02 Parsing.** `burrow_core::markdown::parse` is milestone 1, already
specified with code and tests in the plan. It uses comrak plus Burrow's own
handling of callouts, tags, image size hints and embeds.
- **Positions:** (line, byte-in-line), mapped onto `iter_at_line_index`.
- **Clamping:** every conversion to a `TextIter` is clamped, because GTK
  aborts the process on a byte index past the end of a line.
- **Bad positions:** elements whose positions comrak gets wrong are dropped
  (left as plain text), never passed on.

**ED-03 Reveal rules.** Each element has a range and syntax markers; the
markers are hidden unless the element is *active*.
- **Active:** an element is active when the cursor is inside its *reveal
  range*, or one position either side of it (`Range::touches`), or the
  selection overlaps it.
- **Ancestors:** every active element's ancestors are active too, so bold
  inside a link inside a callout reveals all three (except list and task
  items, which reveal only at their marker; see §20).
- **Several at once:** several elements can be active at once.

| Element | Reveal range (what the cursor must touch) | What shows |
|---|---|---|
| Bold, italic, strikethrough, highlight, inline code | The span, delimiters included | Its delimiters |
| Wikilink, Markdown link | The link, brackets included | `[[`, `target|`, `]]`, or `[`, `](url)` |
| Heading | The heading line | The `#`s |
| Bulleted list item | The bullet character | `-` (the drawn bullet hides) |
| Task item | The `- [ ] ` marker | The raw marker (the checkbox hides) |
| Quote, callout | Any line of the block | Every `>`, and `[!type]` |
| Fenced code block | Any line of the block | Both fence lines |
| Table | Any line of the table | The raw table, in monospace (the grid hides) |
| Image on its own line | The image line | The source line, above the image |
| Horizontal rule | Its line | `---` |
| Front matter | Never (ED-05) | — |
| Tags, ordered-list numbers, bare URLs | Not applicable | They have no hidden syntax |

**ED-04 Reveal on release** (an early requirement). While a mouse button is
held, reveal and hide changes are deferred, and applied when it's released.
Otherwise the text shifts under the pointer between press and release, and a
click becomes a selection (seen in the spike). The same applies during a drag
selection.

**ED-05 Front matter**:
- **Display:** front matter is never revealed by the cursor. It's replaced by
  the properties block (§7), and shows as raw YAML only when Show Markdown
  Syntax is on.
- **Keeping the cursor out:**
  - Any cursor position that would land inside the hidden front matter (for
    example Ctrl+Home, or Up from the first body line) is moved to the first
    body position.
  - A deletion that would cross into it (Backspace at the first body
    character) is refused, unless the selection covers all of the front
    matter.
- **Opening a note:** the cursor goes to the first body position.

**ED-06 Show Markdown Syntax** (Ctrl+M, the main menu **D4**, and Preferences
**F1**; global, remembered) disables hiding entirely.
- **What still renders:** formatting is still styled, and widgets are still
  shown.
- **What changes:** all markers stay visible, front matter is raw YAML, and
  the properties block hides.
- **Clicking:** in this mode, a plain click on a link or tag places the
  cursor; Ctrl+click follows it.

**ED-07 Element rendering.** Boards **R1**/**R2** are the visual reference for
every element, at rest and with the cursor inside.
- **Headings:** H1 to H6, by size and weight.
- **Inline:** bold, italic, strikethrough, `==highlight==`, and inline code as
  a rounded pill.
- **Links:**
  - wikilinks in the accent colour, with the alias form showing only the alias
  - unresolved wikilinks dimmed with a dashed underline
  - Markdown links underlined
  - bare URLs autolinked.
- **Tags:** `#tags` as pills.
- **Lists:** bulleted lists with drawn bullets ("•", then "◦" when nested),
  and numbered lists with their numbers styled dim.
- **Tasks:** task items with real checkboxes. Done items are dimmed.
- **Quotes:** blockquotes in a rounded grey box.
- **Callouts:** `> [!type] Title` in a rounded box coloured by type.
  - The types are **note**/info (blue), **tip**/success (green), **warning**
    (yellow) and **danger**/error (red). Other Obsidian types map as in
    `CalloutKind::from_type`.
  - The title row shows the type's icon.
- **Code blocks:** fenced, with the fence lines collapsed, the language label
  at the top right, and monospace text in a rounded box. Highlighting is in
  ED-20.
- **Tables:** shown as a grid (ED-12).
- **Images:** see ED-11.
- **Horizontal rules:** a 1 px line.
- **Inline images:** an image in the middle of a paragraph shows as its
  source text, styled as a link.

**ED-08** Rendering, spacing and proportions must match the mockups:
- the text column
- heading sizes
- callout padding (12 px × 16 px)
- 10 px corner radii.

**ED-09 Text column.** The text column is centred, with a maximum width set by
the Line Width preference:
- Narrow 640 px
- Medium 760 px (the default)
- Wide 960 px
- Full width.

Margins are at least 18 px at narrow sizes and 56 px on desktop.

**ED-10 Clicking rendered elements.**
- **Links:** a click on a link or tag that isn't active follows it.
  - A wikilink opens its note in this window.
  - An unresolved wikilink creates the note (fixed title) and opens it.
    A bare name goes in the new-note location. A path
    (`[[Projects/Plan]]`) creates that vault path, and any missing
    folders, as Obsidian does. `./` and `../` targets resolve against the
    linking note's folder, and one that lands outside the vault is
    refused with a toast. A target with an extension other than `.md`
    (`[[diagram.png]]`) creates nothing and gets a "Couldn’t find" toast.
  - A web link opens with `gtk::UriLauncher`.
  - A relative link to a non-Markdown file opens with the default app.
- **Tags:** a click on a tag opens the tag filter (**C3**).
- **New windows:** Ctrl+click or middle-click opens a note in a new window
  (WIN-01), including on an active link.
- **Active elements:** a click on an active link or tag (cursor already in it,
  or next to it) just places the cursor. To edit a link, arrow into it or
  click beside it.
- **Keyboard:** **Alt+Enter** follows the link or tag under the cursor, and
  Ctrl+Alt+Enter opens it in a new window. Enter always inserts a newline.
- **Callouts:** a click on a callout's icon opens the callout type picker
  (**B7**).

**ED-11 Images.**
- **Which:** `![alt](path)` and `![[image.png]]` on a line of their own,
  including consecutive image lines with no blank line between them.
- **Size:** natural size, capped at the text column width, never upscaled.
  Obsidian size hints are honoured: `![alt|300](…)`, `![alt|300x200](…)` and
  `![[img.png|300]]`.
- **Path resolution:**
  - `![](path)` resolves relative to the note first, then relative to the
    vault root (as Obsidian does).
  - `![[name]]` resolves by filename across the vault, with the same
    tie-break as LINK-01.
- **Loading:** images are decoded off the main thread. Until they're ready,
  the space is reserved at the hinted size, or at 240 × 60.
- **Missing or failed images:** a 240 × 60 placeholder with a broken-image
  icon and the file name.
- **Remote images** (`http(s)://`) are **not fetched**, for privacy. They show
  as a placeholder: a globe icon, the URL, and "Remote images aren’t loaded".
- **With the cursor on the image line,** the source line shows above the
  image.
- **Raw HTML `<img>`** isn't rendered.

**ED-12 Tables.**
- **At rest:** a `GtkGrid` overlay with a header row, rounded corners and a
  1 px border. The source lines collapse.
- **Cells:** a cell's inline Markdown shows as raw text inside the grid.
  Rendered cell formatting is v2.
- **Revealing:** clicking the grid, or arrowing into it, reveals the raw
  table in **monospace**, so the columns line up.
- **Arrowing down** into a collapsed table lands on its first row.

**ED-13 Insert menu** (board **B5**).
- **Opening it:**
  - type `/` at the start of an empty line
  - press **Ctrl+/** (override GtkTextView's built-in Ctrl+/ select-all in
    the capture phase; Ctrl+A still selects all)
  - use **Insert…** in the main menu.
  Ctrl+/ or Insert… on a line that has text opens the menu, and the block is
  inserted on a new line after it.
- **Items, in groups:**
  - Text: Heading (inserts `## `), Bulleted List, Numbered List, Task List,
    Quote
  - Blocks: Table, Callout, Code Block, Divider, Image… (a file chooser; the
    file is then handled as in ED-18)
- **Display:** each item shows its Markdown shortcut on the right.
- **Filtering:** typing after `/` filters the list (fuzzy). Callout type names
  match too: `/warn` offers Warning Callout.
- **Keys:** Enter replaces the `/query` with the block. Esc closes the menu
  and leaves the typed text as it is.
- **Blank lines:** inserted blocks get a blank line before and after them,
  where needed. This matters because `---` under a paragraph would become a
  heading underline, and at the very top of a file it would become front
  matter.
- **Where it doesn't trigger:** a `/` anywhere else (inside a sentence or a
  path) never opens the menu.

**ED-14 Tables: insertion and editing helpers** (board **B6**).
- **Inserting:** a header row plus one empty row, with three columns.
  "Column 1" is selected.
- **Keys:** these apply only while the cursor is inside a table, and are
  handled in the capture phase.
  - **Tab** moves to the next cell, selecting its contents. Tab on the last
    cell adds a row.
  - **Shift+Tab** moves to the previous cell.
  - **Enter** moves to the same cell in the next row, or adds a row if it's
    the last row.
  - **Ctrl+Shift+Enter** adds a column after the current one.
  - **Esc** moves the cursor to the line after the table, adding an empty line
    if the table ends the document. The table then renders.
- **Alignment:** columns are re-aligned (padded with spaces) when the cursor
  leaves the table, but **only if the table's text changed during that
  visit**. Re-alignment is one undo step.
- **Hint bar:** a popover lists these keys while the cursor is in a table,
  any table (one just inserted or one already in the note), and goes when
  the cursor leaves it or the view loses focus (Ben, 2026-12-01).

**ED-15 Callout insertion** (board **B7**).
- **Inserting:** Callout inserts `> [!note] Note` and a second line `> `,
  with "Note" selected.
- **Type picker:** the **Callout Type** picker opens straight away, listing
  Note, Tip, Warning and Danger with each type's icon and aliases. Enter
  applies the choice, and Esc keeps Note.
- **Changing it later:** the same picker reopens from the callout's icon, and
  picking a type rewrites only the `[!type]` text.
- **Moving on:** Enter or Tab on the header line goes to the body (§20).

**ED-16 Wikilink autocomplete** (board **B3**).
- **Opening it:** typing `[[` auto-inserts `]]`, unless the cursor is inside
  inline code or a code block. A popover opens at the cursor.
- **Focus:** stays in the editor. Up, Down, Enter, Tab and Esc are routed to
  the popover while it's open.
- **Results:**
  - fuzzy matches on note titles and aliases, each with its folder
  - the top result selected
  - below a separator, **Create note “…”** (it creates the note now, with a
    fixed title, in the new-note location, then inserts the link).
- **Choosing a result:**
  - Enter inserts the target using the link writing rule (LINK-06), and puts
    the cursor after the `]]`. Tab fills the target in and stays inside the
    link with the popover open (§20, 2026-11-17).
  - Choosing an alias result writes `[[Target|alias]]`.
  - Typing `|` completes the target and moves on to the alias.
  - Typing `#` after a complete target lists that note's headings.
- **Brackets:** typing `]]` over the auto-inserted `]]` steps over it.
  Backspace straight after `[[` removes both pairs.
- **Esc:** closes the popover and leaves the text as it is.
- **Editing a link:** typing or deleting inside an existing link's target or
  heading opens the popover for that part (§20, 2026-11-17).

**ED-17 Editing conveniences.**
- **Lists:** Enter continues a list (bullet, number+1, or `- [ ] `). Enter on
  an empty item ends the list. Tab and Shift+Tab indent and outdent list items
  (outside tables).
- **Tasks:** Ctrl+Enter toggles the task on the cursor line.
- **Formatting:** Ctrl+B bold, Ctrl+I italic, Ctrl+Shift+X strikethrough,
  Ctrl+Shift+H highlight, Ctrl+E inline code, Ctrl+K link. Each wraps the
  selection, or inserts the markers with the cursor between them.
- **Pasting:** a URL pasted over selected text makes `[text](url)`. Other text
  is pasted verbatim, with line endings converted (FILE-01).
- **Undo/redo:** Ctrl+Z and Ctrl+Shift+Z, grouped by word. Undo history
  belongs to a note's visit in the window, and is lost when the window
  navigates to another note (it's saved first).

**ED-18 Pasted and dropped images.**
- **Pasted image data** is saved as `Pasted image YYYYMMDDHHMMSS.png` in the
  attachments folder.
- **Image files dropped** from outside the vault are copied there. Files
  already inside the vault are linked in place.
- **Attachments folder:**
  - The vault preference sets it (default `attachments/`, vault-relative).
  - If `.obsidian/app.json` sets `attachmentFolderPath`, that's used instead.
  - `./` means the note's own folder, and `./sub` means a subfolder of the
    note's folder.
- **The inserted link** is `![](<path>)`, with the path **relative to the
  note** (for example `../attachments/Pasted image ….png`) and URL-encoded.
  Burrow never writes the `![[…]]` form.
- **Drop position:** the insertion point for a drop comes from Burrow's own
  hit-testing (G2), not `get_iter_at_location`.

**ED-19 Checkboxes.** Clicking a task's checkbox toggles `[ ]`/`[x]` in the
source: exactly one character, as one undo step.

**ED-20 (SHOULD) Code block syntax highlighting.** Highlight fenced blocks in
their info-string language.
- **Approach:** either highlight the block's text in a hidden per-block
  `GtkSourceBuffer` that has the language set, call `ensure_highlight` (it
  highlights asynchronously otherwise), and copy its context classes across
  as Burrow tags; or use a Rust highlighter (tree-sitter or syntect).
- **If it's costly:** ship v1 with monospace-only blocks and log it for v1.x.
- **Look:** the mockups show it.

**ED-21 Find in note** (Ctrl+F): a search bar above the editor (the GNOME Text
Editor pattern), matching as vault search does (NAV-05; Ben, 2026-11-26).
- **Audit first:** check it doesn't use the aborting API (G2).
- **Behaviour:** matches are highlighted, Enter and Shift+Enter move between
  them, and Esc closes the bar.
- **Hidden matches:** a match inside hidden syntax reveals its element.
- Replace is v2. There's no mockup.

**ED-22 Spell check** (SHOULD; on by default; a preference), via libspelling.
- **Ignored text:** code, URLs, wikilink targets and syntax markers, through a
  Burrow-applied no-spell-check tag.
- **Audit first:** libspelling's suggestion menu and word-at-pointer code
  (G2).

**ED-23 Accessibility.**
- **Keyboard:** every control is reachable from the keyboard.
- **Overlay widgets** have keyboard equivalents: Ctrl+Enter for tasks,
  arrowing into tables, and Alt+Enter for links.
- **Screen readers** must read the *rendered* text, without the hidden
  markers. This is unverified, and must be checked with Orca in the editor
  milestone (§18).

**ED-24 The note header** (the title field and properties block).
- **Placement:** the header is an ordinary widget, not a text-view overlay,
  so its entries get focus, keyboard input and clicks normally. It's layered
  above the text view (for example a `GtkOverlay` over the editor's
  `ScrolledWindow`), and moves in step with the vertical scroll position, so
  it scrolls away with the text.
- **Space:** the text view reserves room for it through its top margin, which
  is updated whenever the header's height changes.
- **Virtualisation:** the text view must stay the `ScrolledWindow`'s direct
  scrollable child, so large notes stay virtualised (PERF-03).
- **Spike first:** milestone 2 starts with a short spike proving this:
  typing, Tab order from the title to the properties to the body, a popover
  opening from a property, and smooth scrolling.

### 6.1 GTK constraints the editor must respect (from the spike)

These are known GTK 4.24 behaviours. Code around them as described, and keep a
comment at each workaround that points at this section.

| # | Behaviour | Required handling |
|---|---|---|
| G1 | `gtk_text_view_get_iter_location` ignores invisible text, so x positions are shifted by the number of hidden bytes earlier on the line | Use `get_cursor_locations` for all positioning |
| G2 | `gtk_text_view_get_iter_at_location` **aborts the process** when the point is in the bottom margin (`pixels-below-lines`) of a line with invisible text: the real cause is `gtk_text_layout_get_iter_at_position` (see G11). GtkSourceView's own `snapshot_layer` calls it | Don't chain up to GtkSourceView's `snapshot_layer`. Before using these, audit them for calls to this API: GtkSourceCompletion, hover providers, gutters, space drawing, `GtkSourceSearchContext`, libspelling's menu and word-at-pointer code, the text view's context menu, and drag-and-drop drop positions. Burrow's own popovers (autocomplete, insert menu) are its own `GtkPopover`s. Where a point-to-position lookup is needed, hit-test using G1's API (cursor locations and line y ranges). `get_iter_at_position` is the click path the spike showed safe, but it ends in `gtk_text_layout_get_iter_at_position`, so it is only safe while G11 holds (no bottom margin on a line with hidden text); prefer G1-style hit-testing in product code |
| G3 | A byte index past the end of a line aborts the process | Clamp every position conversion |
| G4 | Overlay children can't be removed (`gtk_text_view_remove` warns "not a child") | Pool overlay widgets and reuse them; hide the ones that aren't in use. Share space-reserving tags (one per height) rather than making one per widget; the spike created a new `TextTag` per widget on every rebuild, which grows the tag table without limit, so don't copy that |
| G5 | Overlay children don't receive clicks (the text view takes them) | A capture-phase `GestureClick` on the view hit-tests overlays and routes the click. Keep interactive UI out of overlays (ED-24) |
| G6 | The cursor skips invisible text | Reveal on adjacency (ED-03); redirect entry into collapsed tables (ED-12) and front matter (ED-05) |
| G7 | A line collapses to zero height only if all its characters, including its own newline, are invisible | Hide whole lines including the newline for fences and front matter. For tables and images, keep the last line's newline visible, set a tiny font size on it, and reserve the widget's height with `pixels-above-lines` on that line (G11) |
| G8 | Replacing heavily tagged text is pathologically slow (`set_text` over a fully styled 1 MB buffer took 17 s) | Remove all tags before replacing the whole text |
| G9 | Lines GTK hasn't measured yet (after a load, or a restyle that changes their height) count as 0 px tall, so `get_line_at_y` and `get_line_yrange` give wrong lines and positions until its validation idle has run | Don't trust the visible range right after a load: count the first screen from the viewport's height. Don't place overlays at positions read before the lines are measured: hide them and position after GTK's validation idle |
| G10 | `scroll_to_iter` doesn't wait for line heights, so on a long note it lands short | Scroll with `scroll_to_mark`, which scrolls once the lines are measured |
| G11 | A line with hidden text and a bottom margin aborts the process when a pixel in that margin is mapped to an iter. `gtk_text_layout_get_iter_at_position` passes the line's *raw* byte count to a function that counts only *visible* bytes, so the walk runs off the line (`Byte index 20 is off the end of the line`). Click press, drag-select, drag-and-drop, PageUp/PageDown, long-press and AT-SPI all go through it, so filtering pointer events can't fix it. The top margin is safe | Never set `pixels-below-lines` on a line that can hold hidden text; put the space above the next line instead. Burrow totals each line's space in `Inner::space_around` and `own_space` (heading, block padding, the line before's heading or block padding, an image's or table's room) and applies one shared `pixels-above-lines` tag. Exceptions: a revealed image whose line holds no hidden text keeps its room *below* the source (board R1); a fully hidden line (fence, front matter) has no height and GTK drops its space, so that space moves to the next line that shows; the model emits `Style::HeadingAfter` and `Style::BlockAfter` on the line after. The fidelity runner sweeps every pixel of the visible lines through `iter_at_location` |
| G12 | `GtkTextView`'s minimum width is `left_margin + right_margin` plus its overlay children's size requests. Centring the column through margins, or sizing overlays to the column, makes the minimum follow the last allocation up, so the window can't shrink again | `LiveView` overrides `measure` to report a small horizontal minimum (the narrow-mode margins). Wrapped text needs no width, and overlays are resized to the column on every allocation (ED-09) |
| G13 | An unfocused `GtkText` keeps its selection and draws it as a grey box | The note title clears its selection (keeping the cursor) when focus leaves it (ED-24) |
| G14 | The buffer's last line, when empty, has no character, so no tag reaches it | Its space above (a block's bottom padding, a heading's space below) goes below the last line that shows before it instead, but only when that line holds no hidden text (G11); otherwise it's dropped. A block's box ending right before the empty last line draws no bottom padding of its own (`LiveView::block_span`): it moved below the block's last line already, or it was dropped (a quote's or callout's last line holds hidden text), and the box stops at that line's bottom, so the cursor on the empty line never overlaps it. Only the last couple of lines compute this (`TAIL_REACH`). The incremental restyle also refreshes that line whenever a span reaches the last line. When that line is an unclosed block's code, the view's own left margin (which only that line uses) takes the code's inset (§20, 2026-12-01) |
| G15 | Removing or moving a row in a `GListStore` under a `GtkTreeListModel` drops its `GtkTreeListRow`, so that folder and every folder under it collapse | Each sidebar keeps its own set of expanded folder paths and re-applies it after any structural change (NAV-01) |
| G16 | Application accelerators run before the focused widget's key controllers, even capture-phase ones | A key that is both window-wide and widget-local (F2) is a bubble-phase `GtkShortcutController` on the window, never an app accelerator (NAV-03) |
| G17 | A fresh `GtkTextView`'s first layout is slow when its buffer already holds long text (about 200 ms for 1 MB) | Attach the editor empty and load the note after the first `after-paint` (PERF-03). Once loaded, GTK measures the lines from idles that outrank `G_PRIORITY_DEFAULT_IDLE` (seconds on a huge note), so anything the first content frame depends on, such as the top margin reserving the note header's room (ED-24), is queued at `HIGH_IDLE` or the text paints under the header until they finish |
| G18 | A `GtkPopoverMenu` closes before the clicked item's action has run, and one unparented in its `closed` signal no longer finds the window's `win.*` actions: the click does nothing. Disposing the row it is parented to while it is still parented crashes ("Finalizing GtkTreeExpander, but it still has children") | Unparent the menu from an idle after `closed`; the row that owns it keeps it in `Anchored` until then, so a row that goes in between (Move to Trash) dismisses it (NAV-02) |
| G19 | A `GtkPopoverMenu` opened with nothing else changing in the window keeps the height of its first layout, which is short of its natural height (the D5 menu got 166 px of 179 px, so its last item was cut off). A menu opened on a row escapes this only because selecting the row causes another layout | After `popup()`, from an idle, `queue_resize()` and `present()` the popover while it is still open |
| G20 | A top-margin change makes GtkTextView re-measure every line and keep in place the line it last recorded as first on screen. With zero-height hidden lines above (front matter), that is a body line even at the top, so the view moves by their height when they show; on a short note the adjustment can't follow and the text draws out of step with GTK's idea of where it is | After a margin change with the header in view, put the scroll value back after GTK's validation idles, and emit `value-changed` if it is unchanged |
| G21 | In the app's own CSS provider (`relm4::set_global_css`), `@media (prefers-color-scheme: dark)` doesn't follow `AdwStyleManager`'s scheme: with a forced dark scheme (`ADW_DEBUG_COLOR_SCHEME=prefer-dark`) the light rule applies. libadwaita's own stylesheets switch; the app's media query doesn't | Choose the dark variant in code from `AdwStyleManager::is_dark()` (a CSS class, set again on `notify::dark`) or draw with the palette (THEME-01) |
| G22 | In a list factory's `bind`, the list item's row widget (its child's parent) may not be in the list yet, so it still holds its floating reference. gtk-rs's `parent()` sinks that reference, and dropping the result disposes the row, which takes the list item's child with it | Never ask a bound child for its parent inside `bind`; touch the row widget from an idle, once the list has placed it |

### 6.2 Performance (MUST)

All targets are measured **in-process, in a release build, on Ben's
machine**:
- **Fixture:** a generated vault (`burrow-core` test fixture generator, 5,000
  notes: 80% 1–3 KB, 19% 10–50 KB, 1% 200 KB–1 MB, with links and tags
  between them).
- **Note fixture:** a 5,000-line note made of repeated R1 content.
- **Tolerance:** the median meets the target, and p95 stays within 1.5×.

**PERF-01 Typing.** For a non-structural edit in the 5,000-line note, the time
from `buffer.insert` to the end of the high-priority idle restyle is ≤ 16 ms.
A non-structural edit is one that doesn't change the block structure after
the edited block.
- **Strategy:** re-parse the whole note (about 4 ms at 5,000 lines in the
  spike). Diff the new model against the old one. Restyle the changed blocks
  plus the visible region synchronously, at `glib::Priority::HIGH_IDLE`
  (before paint).
- **Structural edits** (for example typing ```` ``` ````): the visible region
  is restyled within 16 ms, and the rest of the note in idle chunks of at
  most 8 ms each, finishing within 250 ms.
- **If parsing ever exceeds 8 ms** on the fixture, re-parse per top-level
  block instead.

**PERF-02 Overlays.** Overlay widgets are positioned for the visible region
only, and only when the layout changed (the spike's full repositioning cost
8 ms per frame).

**PERF-03 Opening.** Opening a 1 MB note shows its first screen, styled,
within 200 ms. The rest is styled in idle chunks.

**PERF-04 Cursor moves.** A cursor move (reveal or hide) completes in under
1 ms.

**PERF-05 Indexing and search.** The fixture vault indexes in under 3 s, and
search returns in under 150 ms.

## 7. Properties

**PROP-01 The block.** Front matter (a YAML map between `---` lines at the
very top) is shown as the properties block in the note header (ED-24; boards
**A1**, **B1**, **B2**).
- **Rows:** each row has the type icon, the key, then the value.
- **Key display:** keys are shown with only their first character uppercased.
  The stored key is unchanged, so `ordered parts` shows as "Ordered parts".
- **Adding:** **Add property** sits under the rows. With no front matter, the
  block is replaced by a faint **Add property** row that appears when the
  title field or the header is hovered or focused.
- **Row menu:** right-clicking a row (or using its context menu) offers
  **Rename Property…** and **Remove Property**.
- **Narrow windows:** the block collapses to a summary row (**G1**) that
  expands when tapped. The summary shows up to the first three non-empty
  values, in order, joined by " · ":
  - text as written
  - lists as "N tags" or "N items"
  - dates in the short format
  - checkboxes as their key when true.

**PROP-02 Types** (Obsidian's):

| Type | Icon | Editor | Display |
|---|---|---|---|
| Text | lines | inline entry | as written |
| List | bullets | chips with an entry for adding | chips |
| Number | 12 | entry that accepts numbers | as written |
| Checkbox | check-square | checkbox | checkbox |
| Date | calendar | the date picker popover (**B2**), plus Clear and Today | locale medium date ("14 Nov 2026") |
| Date & Time | clock | date picker plus a time entry | locale medium date and short time |

- **Special keys:** `tags` and `aliases` are always lists. Tags render as
  chips and feed the tag index.
- **Inferring a type** when none is stored:
  - `true`/`false` → Checkbox
  - a YAML number → Number
  - `YYYY-MM-DD` → Date
  - `YYYY-MM-DDTHH:MM[:SS]` → Date & Time
  - a sequence → List
  - anything else → Text.

  An inferred type is never written.
- **Mismatched values:** a value that doesn't fit its stored type shows as
  raw text with a warning icon, and the tooltip "Doesn’t match the type
  Date" (or whichever type it is).

**PROP-03 Where types are stored.** Obsidian's format is
`{"types": {"due": "date", …}}`, with the values `text`, `multitext`,
`number`, `checkbox`, `date`, `datetime`, `tags` and `aliases`.
- When "Use Obsidian Property Types" is on (the default) and
  `.obsidian/types.json` exists, Burrow reads and writes it.
- Otherwise it uses `.burrow/types.json`.

**PROP-04 Adding a property** (**B1**). A popover with:
- a name entry, autocompleted from property names used elsewhere in the vault
- a type list, defaulting to the type that name already has in the vault, or
  Text
- an **Add** button. Enter is the same as Add.

The new property is added as the last key, with an empty value, and its
editor gets focus. A property's type can be changed later by clicking its
icon.

**PROP-05 Editing is surgical.** Changing a value rewrites only that key's
line(s) in the front matter. Comments, key order, quoting style and other
keys are preserved byte-for-byte.
- **Scalars:** written plain when that's safe YAML, otherwise double-quoted.
- **Lists:** an existing list keeps its style (flow `[a, b]` or block
  `- a`). New lists are written in block style.
- **Dates:** written as `YYYY-MM-DD`, and date-times as `YYYY-MM-DDTHH:MM`.
- **The first property** on a note without front matter inserts
  `---\n<key>: <value>\n---\n` at the very start (after a BOM), using the
  note's line ending.
- **Values Burrow can't edit safely** (nested maps, multi-line strings,
  anchors and aliases) are shown read-only, with a tooltip pointing to Show
  Markdown Syntax.

**PROP-06** Front matter that isn't valid YAML shows as raw text, with a
warning icon in the header, and is never rewritten.

## 8. Links, backlinks and tags

**LINK-01 Resolution** follows Obsidian.
- **Matching:** a wikilink target matches note and image filenames
  case-insensitively. A target without an extension means `.md`.
- **Ambiguity:** if several files match, prefer one whose whole
  vault-relative path is the target (so `[[A]]` means the root `A.md` from
  every folder), then one in the linking note's folder, then the shortest
  path, then the alphabetically first.
- **Explicit paths:** `[[folder/Note]]` matches by vault-relative path, or by
  any trailing part of it on a folder boundary (`[[b/Note]]` finds
  `a/b/Note.md`). `[[./A]]` and `[[../x/A]]` resolve against the linking
  note's folder, and a leading `/` anchors at the vault root. Burrow never
  writes either form.
- **Headings:** `#Heading` is matched against the note's headings, and
  following the link scrolls to that heading.
- **Aliases:** a note's `aliases` property also resolves.
- **Block references** (`#^id`) are plain text in v1.

**LINK-02** Markdown links to `.md` files resolve relative to the note (with
URL-decoding). If nothing is there, they resolve like a wikilink: by vault
path, then by name, with the LINK-01 tie-break, never outside the vault.
Other Markdown links are web links or file links (ED-10).

**LINK-03 Backlinks** (boards **B4**, **G5**).
- **Header button:** a link icon plus the count, shown when the count is above
  0. It opens a popover listing each linking note, with the linking line as a
  snippet (the link highlighted) and the linking note's folder.
- **Navigating:** clicking an entry opens that note scrolled to the link.
- **Narrow windows:** the popover becomes an `AdwBottomSheet` (**G5**).
- **Shortcut:** Ctrl+Shift+B.

**LINK-04 Tags.** Tags come from inline `#tags` and the `tags` property.
- **Grammar** (`burrow_core::markdown`, already implemented):
  - `#` preceded by the start of a line, whitespace or `(`
  - followed by Unicode letters, digits, `_`, `-` and `/`
  - purely numeric names (`#123`) aren't tags
  - the tag ends at the first other character, so trailing punctuation is
    excluded.
- **Where tags aren't found:** inside code, links (including link text),
  wikilinks (`[[a#b]]`), URLs, and front matter as text.
- Tags in table cells are found (they feed the index and tag filter) but
  aren't drawn as pills inside the grid.
- **Matching:** case-insensitive, keeping the first-seen case for display.
- **Nesting:** `#a/b` counts as `a/b`, and also under `a` for filtering.

**LINK-05** Unresolved links are tracked in the index. They resolve live when
a matching note is created.

**LINK-06 Link writing rule.** This applies whenever Burrow writes a link:
autocomplete, Copy Link, rewriting on rename or move, and
"Create note “…”".
- **Wikilinks:** `[[Name]]` when the name resolves uniquely to the target from
  the linking note; otherwise `[[folder/Name]]`, using the shortest
  vault-relative path that does. The heading and alias are kept.
- **Markdown links:** relative paths from the linking note, URL-encoded.

## 9. Sidebar and navigation

**NAV-01 Sidebar** (board **A1**), 272 px wide.
- **Header:** the sidebar toggle (F9), the vault switcher, the search toggle,
  and New Note.
- **Tree:**
  - folders first, then notes, each sorted with natural sort,
    case-insensitively
  - folders expand and collapse, and their state is remembered
  - the open note is selected
  - loose notes sit at the root.
- **Tags:** a "Tags" section below the tree lists tags with their note
  counts, alphabetically.

**NAV-02 Context menus.**
- **Note** (**D1**): Open in New Window (Shift+Enter), Copy Link (copies the
  link per LINK-06, relative to the vault root), Rename… (F2), Move To…, Show
  in Files, Move to Trash (Delete).
- **Folder** (**D2**): New Note, New Folder, Rename…, Move To…, Show in Files,
  Move to Trash.
- **Empty sidebar space** (**D5**, vault root): New Note (Ctrl+N), New Folder,
  Show in Files.

**NAV-03 Keyboard.** The tree is fully navigable with the arrow keys. Enter
opens, Shift+Enter opens in a new window, F2 renames, and **Delete trashes.
Delete works only while the tree has focus**; it's never a window-wide
shortcut.

**NAV-04 Quick switcher** (Ctrl+O, board **C1**).
- **Layout:** a dialog with an entry and fuzzy-matched notes (match
  highlighted, folder shown). Below is **Create note “…”** (Ctrl+Enter), and
  a footer lists the key hints.
- **Ordering:** with an empty query, recently opened notes.
- **Keys:** Enter opens, Shift+Enter opens in a new window, Esc closes.

**NAV-05 Search** (Ctrl+Shift+F, board **C2**).
- **Entry:** the sidebar's search toggle swaps the tree for a search entry and
  results. Searching runs as you type, debounced by 150 ms.
- **What's searched:** note titles, body text, and front-matter values.
- **Matching:** case-insensitive. Every word must appear in the note, and
  "quoted phrases" match exactly.
- **Results:** "N results in M notes", grouped by note (title, folder).
  - Each snippet is the matching line, trimmed and shown as plain text with
    the match highlighted. Title matches come first.
  - The first result is selected.
- **Opening a result:** the note opens scrolled to the match. Every match in
  it stays highlighted until the search closes or the note is edited.
- **No results** (**C4**): a status page, "No Results" / "No notes contain
  “…”".
- **Closing:** Esc clears the search and returns to the tree.

**NAV-06 Tag filter** (**C3**).
- **Opening it:** clicking a tag in the sidebar, or an inactive tag in a note.
- **Contents:** the sidebar shows a back button, the tag pill, and "N notes",
  then the notes using the tag, each with a snippet of the line containing it.
- **Closing:** Back or Esc returns to the tree.

**NAV-07 History.** Within a window, Alt+Left and Alt+Right move back and
forward through the notes opened in it. There are no buttons in v1.

## 10. Windows and layout

**WIN-01 One window per note.**
- **Opening a note:** this replaces the window's current note (after
  saving).
- **A note can be open in only one window.** Opening it anywhere else focuses
  the window that already has it, and moves that window to the front.
  (A GTK buffer has a single cursor, so two windows can't safely share one.)
- **New Window** (Ctrl+Shift+N) opens a window on the most recently viewed
  note that isn't open, or on the empty state.
- **Open in New Window** (and Ctrl+click) opens the chosen note in a new
  window, unless it's already open.

**WIN-02 Header bar.**
- **Left:** the folder breadcrumb: the note's full folder path from the
  vault root, starting with the vault name and joined with " / " ("Notes /
  Projects / 2026"; just the vault name for root notes). Plain dim text, not
  clickable yet. When the window is narrow it drops whole leading folders
  (the vault name first) behind "… / " ("… / 2026"); if the last folder
  alone doesn't fit, it is ellipsized at its end. The full path is its
  tooltip.
- **Right:** the backlinks button, the main menu, and the window controls.
- **Hidden sidebar:** a sidebar toggle appears at the start.

**WIN-03 Main menu** (**D4**):
- New Window (Ctrl+Shift+N) and Show Markdown Syntax (Ctrl+M, a toggle that
  shows a checkmark)
- Insert… (Ctrl+/), Rename Note… (F2) and Move Note to Trash (no shortcut)
- Preferences (Ctrl+,), Keyboard Shortcuts (Ctrl+?) and About Burrow.

**WIN-04 Adaptive layout.** It uses `AdwNavigationSplitView` with an
`AdwBreakpoint` at 600 sp:
- **Below 600 sp,** the sidebar and the note are separate pages (**G3**,
  **G1**), with a back button in the note header.
- **Below 500 sp,** backlinks use a bottom sheet and properties collapse to a
  summary row.
- **Minimum size:** 360 × 360.

Narrow side windows ("a little notebook") are a primary use case and must
feel complete, not cramped.

**WIN-05 Empty vault** (**E5**): the sidebar says "No notes yet". The editor
area is a status page: "No Notes Yet" / "Notes are plain Markdown files in
<path>." with a **New Note** button and the hint "or press Ctrl + N".

## 11. Toasts, banners and dialogs (summary)

| Event | UI | Board |
|---|---|---|
| Rename/move updated links | Toast "Updated links in N notes" [Undo] | E2 |
| Note or folder trashed | Toast "“Name” moved to trash" [Undo] (high priority) | E3 |
| Folder with files trashed | Alert dialog, destructive confirm | E4 |
| No trash on this filesystem | Alert "Delete “Name” Permanently?" | — |
| Conflict with an outside change | Error banner [Keep Mine] [Reload (destructive)] | E1 |
| Note deleted outside Burrow | Error banner [Keep Mine] [Close Note] | — |
| Not valid UTF-8 | Error banner, read-only | — |
| Too large (> 10 MB) | Info banner, read-only | — |
| Save failed | Persistent toast "Couldn’t save “Name”" [Retry]; dialog on leaving (FILE-04) | — |
| Link rewrite failed | Toast "Couldn’t update links in “Name”" | — |
| Vault folder missing at launch | Welcome window (F3) with an error banner | — |

## 12. Preferences (boards F1, F2)

An `AdwPreferencesDialog` with two pages:

- **Editor** (app-wide, in GSettings):
  - Use System Font (on)
  - Editor Font (insensitive while Use System Font is on, as drawn)
  - Line Width (Narrow, Medium, Wide, Full)
  - Spell Check (on)
  - Show Markdown Syntax (off)
- **Vault** (per vault, in `.burrow/settings.json`):
  - Location (a path, with a Show in Files button)
  - Create New Notes In (Current Folder or Vault Root)
  - Attachment Folder (folder chooser, default `attachments`)
  - Use Obsidian Property Types (on)

Light and dark follow the system style (there's no theme setting).

## 13. Theming

**THEME-01** No colour in the UI or the editor is a literal in widget code.
- **UI:** uses libadwaita's styles and named colours.
- **Editor colours** (text tags and `snapshot_layer` drawing) come from one
  Rust palette module that has a light and a dark table, selected by
  `AdwStyleManager::is_dark()`. GTK has no API for reading CSS custom
  properties, so this can't be done through CSS.
- **Accent:** these follow `AdwStyleManager::accent_color_rgba()` (the
  system accent colour):
  - links and wikilinks
  - the tag-pill tint and text
  - checkboxes
  - the cursor
  - the text selection.
- **Live updates:** the editor re-applies its tag colours and redraws its
  decorations when `dark` or `accent-color` change.

**THEME-02** The palette's values come from the mockup generator
(`design/generator/components.py`: the `.t-light` and `.t-dark` blocks in
`CSS`), for callout tints, code backgrounds, highlight and quote boxes.

**THEME-03** Fonts: the system UI font (Adwaita Sans) for text, and the
system monospace font (Adwaita Mono) for code and raw syntax. The base editor
size is 12 pt.

## 14. Keyboard shortcuts

| Shortcut | Action | Scope |
|---|---|---|
| Ctrl+N | New note | Window |
| Ctrl+Shift+N | New window | Window |
| Ctrl+O | Quick switcher | Window |
| Ctrl+Shift+F | Search vault | Window |
| Ctrl+F | Find in note | Editor |
| Ctrl+G / Ctrl+Shift+G | Next / previous find match (ED-21) | Editor |
| Ctrl+/ | Insert menu | Editor (overrides GtkTextView's select-all binding) |
| Ctrl+M | Show Markdown Syntax | Window |
| Ctrl+Shift+B | Backlinks | Window |
| F9 | Toggle sidebar | Window |
| F2 | Rename note | Window |
| Ctrl+B / Ctrl+I / Ctrl+E / Ctrl+K | Bold / italic / inline code / link | Editor |
| Ctrl+Shift+X / Ctrl+Shift+H | Strikethrough / highlight | Editor |
| Ctrl+Enter | Toggle task | Editor |
| Alt+Enter / Ctrl+Alt+Enter | Follow the link or tag at the cursor / in a new window | Editor |
| Tab / Shift+Tab / Enter / Ctrl+Shift+Enter / Esc | Table navigation (ED-14) | Editor, inside tables only |
| Tab / Shift+Tab | Indent / outdent a list item | Editor, outside tables |
| Enter / Shift+Enter / F2 / Delete | Open / open in new window / rename / trash | Sidebar tree only |
| Alt+Left / Alt+Right | Back / forward | Window |
| Ctrl+, | Preferences | Window |
| Ctrl+? | Keyboard shortcuts | Window |
| Ctrl+W / Ctrl+Q | Close window / quit | Window |

- **Shortcuts window:** use `AdwShortcutsDialog`.
- **Binding audit** (part of milestone 2): list GtkTextView's and
  GtkSourceView's built-in key bindings (for example Ctrl+/, Ctrl+. for
  emoji, Alt+arrows, and Ctrl+Shift+arrows for selection) and confirm each
  Burrow shortcut either doesn't clash or overrides deliberately in the
  capture phase.

## 15. Copy and language

- **Capitalisation:** GNOME HIG style. Header capitalisation for buttons and
  menu items ("Move to Trash", "Open Folder as Vault…"), sentence case for
  body text.
- **Punctuation:** real ellipses (…) and typographic quotes (“ ”).
- **Translation:** all strings go through gettext. The source language is US
  English; prose in this document is British.

## 16. Architecture (guidance)

- **`burrow-core`:**
  - `markdown`: parse text into Burrow's render model. It's milestone 1, and
    done in the plan.
  - `links`: parsing, resolution, the writing rule (LINK-06) and rewriting.
  - `title`: auto-title derivation and validation. Milestone 1.
  - `frontmatter`: surgical YAML edits and types.
  - `vault`: the file tree, an index of links, tags, headings, properties and
    titles, and search.
  - `fs`: atomic writes and line endings (milestone 1), plus trash with a
    delayed commit, and content hashing.
- **`burrow`:**
  - Relm4 `AppModel`: the vault service, windows and GSettings.
  - A `Window` component per window: sidebar, header, note header (ED-24) and
    editor.
  - The editor is a plain GTK widget (`LiveView`, plus a `LiveEditor`
    controller, as in the spike) wrapped by a Relm4 component.
  - Dialogs are Relm4 components.
  - Indexing and file watching run on worker threads, sending messages back.
- **The editor controller owns:**
  - the previous and current models, for diffing (PERF-01)
  - the active element set
  - the overlay pools and their space-reserving tags (G4)
  - the deferred-reveal state for mouse presses (ED-04).

## 17. Testing

**TEST-01** `burrow-core` has unit tests and property tests.
- **Already in milestone 1:** parser positions, including multi-byte text,
  front matter, a BOM, CRLF, a lone CR and U+2029, with marker ranges for
  every element in **R1**; title derivation and validation; atomic writes
  and line endings.
- **Later milestones add:**
  - link resolution, including ambiguity
  - the link writing rule
  - rename and move rewriting, including folders and code exclusion
  - front-matter surgical edits, with byte-identical round-trips
  - search
  - the delayed trash.

**TEST-02 Fidelity tests**, run headless:
- open, reveal/hide sweep, and save; the result is byte-identical
- typing then undoing gives the original text
- a checkbox toggle changes exactly one character
- copying a rendered line gives its raw Markdown
- moving through a table without editing it changes nothing.

**TEST-03** Performance checks for PERF-01 to PERF-05, as in §6.2 (the
spike's `--bench` pattern).

**TEST-04 GUI checks** run in a throwaway container with Xvfb. See
`docs/spike/scripts/` and `AGENTS.md`. **Never launch a GUI build on Ben's
desktop session and then kill it.** Ben runs the app himself for feel
testing.

**TEST-05** Each milestone ends with a manual checklist that Ben runs: feel,
dark mode, narrow windows, and, from milestone 2, Orca and IME input.

## 18. Risks and open questions

| Risk | Plan |
|---|---|
| G2: another GtkSourceView or libspelling feature calls the aborting API | The audit list in G2; prefer Burrow's own popovers; disable or replace anything that does |
| The note header (ED-24) can't be kept in step with scrolling smoothly | Milestone 2 starts with a spike. The fallback is a header that's always visible above the editor, rather than scrolling with it |
| Screen readers and invisible text (AT-SPI exposure unknown) | Test with Orca in milestone 2; if markers are read out, raise it with Ben before going further |
| IME input with hidden text | Test with ibus (Japanese or emoji input) in milestone 2 |
| Restyle cost for structural edits on long notes | PERF-01's visible-first, then time-sliced strategy; measure it |
| v2 typed tables need interactive grids (G5) | A separate spike before v2 |

## 19. Mockup index

| Board | Shows | Requirements |
|---|---|---|
| A1 / A2 | Main window, light / dark (cursor inside bold) | NAV-01, WIN-02, ED-03, ED-07, PROP-01, ED-24 |
| A3 | New note with an auto title | NOTE-02, NOTE-03 |
| B1 | Add a property | PROP-04 |
| B2 | Date picker | PROP-02 |
| B3 | Wikilink autocomplete | ED-16 |
| B4 | Backlinks popover | LINK-03 |
| B5 | Insert menu | ED-13 |
| B6 | New table with key hints | ED-14 |
| B7 | New callout with the type picker | ED-15 |
| C1 | Quick switcher | NAV-04 |
| C2 | Search | NAV-05 |
| C3 | Tag filter | NAV-06 |
| C4 | No search results | NAV-05 |
| D1 / D2 / D5 | Note / folder / root context menus | NAV-02 |
| D3 | Vault switcher | VLT-05 |
| D4 | Main menu | WIN-03 |
| E1 | Conflict banner | VLT-08 |
| E2 | Rename toast | NOTE-05 |
| E3 | Trash toast | NOTE-07 |
| E4 | Delete folder dialog | NOTE-07 |
| E5 | Empty vault | WIN-05 |
| F1 / F2 | Preferences | §12 |
| F3 | First run | VLT-03 |
| G1–G5 | Narrow: note (light, dark), sidebar, search, backlinks sheet | WIN-04 |
| R1 / R2 | Editor element reference, light / dark | ED-03, ED-07, ED-11, ED-12, PROP-05 |

Mockup sample data uses Inter and JetBrains Mono as stand-ins for the system
fonts.

## 20. Decision log

**Editor:**
- **Live preview reveals per element.** It's the Typora model, chosen over
  per-line reveal (Obsidian), true WYSIWYG, and styled source.
- **GtkSourceView with tags and overlays.** This was proven by the spike; web
  views were ruled out.
- **Lists and tasks reveal at their marker,** not for the whole line. This
  matches A1 and the spike; R1 was updated to match.
- **The note header lives outside the text view** (ED-24), because overlays
  can't take focus (G5).
- **Keyboard link activation is Alt+Enter,** so Enter always inserts a
  newline.
- **Table re-alignment happens only after an edit;** editing inside the grid
  waits for v2. Tables and callouts are created through the insert menu,
  with keyboard helpers.

**Compatibility:**
- **Obsidian-compatible by design:** syntax, link resolution, `types.json`,
  and the attachment folder.
- **Image embeds and size hints are in v1;** note and PDF embeds are v2.
- **Pasted images use note-relative links;** remote images aren't fetched.

**Layout and windows:**
- **Layout B1:** the sidebar tree and editor, properties inline under the
  title, and backlinks behind a header button.
- **One window per note.** Tabs are v2.
- **Desktop-first and adaptive.** Narrow side windows are a primary use case.

**Notes and vaults:**
- **Titles follow the first line** only for notes created with New Note,
  until renamed or linked.
- **"Vault" is the UI term.**
- **Conflict banner:** red, shown only on a real conflict. Keep Mine saves
  immediately.
- **Deleting is a delayed trash with Undo;** folders with files ask first.
- **Delete is a sidebar-only shortcut.**

**Identity:** the name is Burrow, and the icon is interim (a green notebook
with rabbit ears, in `design/icon/`).

**Decided after milestone 1 (2026-11-08):**
- **Line endings are made consistent on save:** an LF file's stray CRLF lines
  become LF, and a CRLF file's stray LFs become CRLF, as most editors do.
- **Auto-title derivation:** syntax-only lines (`---`, `**`) are skipped and
  the next line with text gives the title; only real emphasis delimiters are
  stripped (`snake_case` keeps its underscores); derived titles are capped at
  80 characters and 240 bytes so they always validate.
- **Front matter matches comrak:** it opens with `---` on the first line
  (after one BOM) and closes only on a later `---` line (not `...`, never the
  immediately following line).
- **Tags in table cells count;** tags in link text don't.
- **Consecutive image lines each render as an image.**
- **List and task items reveal only at their marker;** the ED-03 ancestor rule
  doesn't extend to them (bold inside an item doesn't reveal its `-`).
- **Notes whose file permissions are read-only (e.g. 0444) are still
  autosaved:** the atomic rename replaces the file whatever its mode.
- **A NUL byte makes a file read-only,** with the same banner as invalid
  UTF-8.

**Decided while planning milestone 2 (2026-11-08):**
- **Line Width means the width of the text itself:** Medium is 760 px of
  text (Narrow 640, Wide 960), slightly wider than A1 shows.
- **Show Markdown Syntax keeps checkboxes and images,** shown beside or
  under their raw source; tables show only their raw text (the grid hides,
  so the content isn't shown twice).
- **A revealed table uses the body colour,** in monospace, as R1 draws it,
  not the dim syntax colour.
- **Typing in very large notes may exceed 16 ms:** PERF-01 is measured on
  the 5,000-line note. A 1 MB note re-parses in about 50 ms per keystroke;
  that's accepted for v1, and per-block re-parsing is logged for v1.x.
- **GtkSourceView's Alt+Up/Down (move line) is kept.**

**Decided in milestone 2 (editor):**
- **The note header spike passed (ED-24).** The header is an overlay child of
  a `GtkOverlay` that wraps the editor's `ScrolledWindow`, placed through
  `get-child-position` at the vertical adjustment's offset; the view reserves
  its height as top margin. Tab from the last header field moves to the body
  through a `focus()` override, because GTK sorts Tab order by position.
- **Screen readers get the rendered text.** GTK 4.24 leaves invisible text
  out of a text view's accessible text, so hidden Markdown markers aren't
  read (probed over AT-SPI under Xvfb; Orca itself is on Ben's checklist).
- **Copy and cut always take the raw Markdown, including hidden markers and
  front matter** (Ruling 17, milestone 2 final review). GTK copies only
  visible text, so the editor handles the view's `copy-clipboard` and
  `cut-clipboard` itself; a cut is one undo step and goes through the
  front-matter guard (ED-05).
- **Task 20's AT-SPI result doesn't cover IME.** The probe reads the
  accessible text only; pre-edit and commit next to hidden markers are
  checked by hand, on Ben's milestone 2 checklist.

**Decided at milestone 2's checklist (2026-11-10):**
- **Line height is tightened to match R1:** body lines 1.3, with item, task
  and callout-title gaps set from R1's measured pitch (ED-08).
- **A checkbox click doesn't focus the editor,** and that's right.
- **The 1 MB note's overlays appearing about 0.6 s after it opens is fine.**
- **Shift+Tab from the body does nothing; Ctrl+Shift+Tab moves to the
  header.** The Tab order title, then properties, then body stays (ED-24);
  Shift+Tab becomes list outdent in milestone 7 (ED-17).
- **Ben won't test Orca or IME himself.** They're covered by the AT-SPI
  probe only, and otherwise left until milestone 8's accessibility pass.
- **Enter continuing a list is milestone 7** (ED-17); Ben asked about it at
  the checklist; it's milestone 7 (ED-17).
- **Vertical spacing that meets on one line sums** (for example a heading
  after a heading). It doesn't take the larger value, because summing keeps
  the old layout.
- **A block that ends the note adds no trailing scroll space** (it used to
  add 12 px).
- **A revealed image keeps its picture below its source line** when that
  line holds no hidden text, and puts it above otherwise. Board R1 needs
  source above picture, and G11 only applies while text is hidden.
- **Pill padding and the gap between pills come from letter-spacing** on the
  neighbouring visible character, plus a first-line indent for pills at the
  start of a line. The buffer is never changed.
- **Nested list items keep the top-level item gap.**
- **An empty code block draws as a one-line empty code box,** its opening
  fence kept as a transparent line (ED-08, §6.1 G14). The closing fence
  stays hidden, and revealing shows both fences as text. A fenced block's top
  padding now sits above its opening fence, so a revealed block has even
  padding. (Since 2026-12-01 an unclosed fence followed only by the note's
  empty last line, `` ```js `` and Enter, is a block with that line as its
  code, not an empty block: see "Code blocks while typing".)

**Decided while planning milestone 3 (2026-11-11):**
- **Controls for later milestones are left out until they're built** (Ben).
  That covers the backlinks button, Insert…, Preferences, Keyboard
  Shortcuts, Move to Trash, the context menus D1, D2 and D5, New Folder, and
  the sidebar's Tags section. Milestone 3's main menu has New Window, Show
  Markdown Syntax, Rename Note… and About Burrow.
- **Show Markdown Syntax (Ctrl+M) is per window and isn't remembered** (Ben).
  The `show-markdown-syntax` preference only sets what a new window starts
  with.
- **Static UI (window shells, menus, status pages) is declared with Relm4's
  `view!`; hand-built GTK only for dynamic parts** (Ben).
- **Ben checks milestone 3 on a generated test vault** with edge cases
  (`cargo run -p burrow-core --example test_vault`).
- **NOTE-03's "fixed when another note links to it" waits for the index** in
  milestone 4, as does NAV-01's Tags section.
- **A vault you switch away from stays alive while a window of it is still
  open** (a final save failed and you kept the window). Ctrl+Q still asks
  about it. Switching back to that folder brings the kept window forward
  rather than opening the folder a second time. Once its note is settled
  and the window closes, the folder opens normally.
- **Symlinked notes don't follow outside edits live** (known limit, v1.x).
  Claims and the watcher use the link's path, so an outside edit to the
  target doesn't reload the note, and the link and its target can be open
  in two windows. The FILE-02 hash check still turns the next save into a
  conflict banner, so nothing is lost.
- **The attachments folder is left out of the sidebar tree while it holds no
  `.md` files** (Ben, 2026-11-15; built with ED-18 in milestone 7). If notes
  are kept there, it shows.
- **The breadcrumb shows the note's full folder path from the vault name**,
  trimmed at the start when narrow (Ben, 2026-11-15).
- **A folder selected in the tree keeps its highlight when focus leaves the
  tree**, since it is where New Note creates notes (NOTE-02); a selected
  note returns to the open note (Ben's M3 feedback, 2026-11-15).
- **F2 focuses the title field with its text selected.** In the sidebar tree,
  F2 first opens the row's note.
- **Content hashes are in-process only** (`DefaultHasher`), for own-write
  recognition and the pre-write check.
- **`state.json` holds:**
  - the 50 most recently viewed notes
  - the windows (note, size, sidebar shown)
  - one vault-wide set of expanded folders, which new windows start from.
- **Each note opens in a fresh editor,** loaded after the first frame (G17).
- **Welcome window errors:** "Create a Vault" is a save dialog suggesting
  `Notes` in `~/Documents`. If the folder can't be made, the banner says
  "Couldn’t create the folder at {path}." If the chooser itself fails (not
  merely dismissed), it says "Couldn’t open the folder chooser." A dismissed
  dialog is silent. Neither reuses the missing-vault message.
- **A window with no note, in a vault that has notes** (New Window with every
  note open, or a note closed) shows a status page "No Note Open" /
  "Choose a note in the sidebar, or create a new one." with the **New Note**
  button and no Ctrl+N hint. E5 ("No Notes Yet") is only for a vault with no
  notes (Ben, 2026-11-12).
- **The sidebar tree:** a note shows by its stem, and rows sort by what they
  show (folders first, then natural order). A folder remembers what was open
  under it when it closes. The vault-wide expanded set is replaced by the
  window that changed it (last change wins), saved with `state.json`.
- **Switching vaults** opens the chosen vault's own restored windows and
  closes every window of the old vault (each saves first), rather than
  re-using the current window. The switcher lists recent vaults whose folder
  still exists, and the open one.
- **F2 and Rename Note…** are live from milestone 3 (they focus the title
  field) and rename, from Task 10. The menu item shows "F2". F2 with a
  folder row selected does nothing (renaming folders is M4's).
- **Notes in windows (Task 9, milestone 3).** Choices where §5 and §11 are
  silent:
  - **Leaving a note whose save failed.** Opening another note in the same
    window (the tree, Back or Forward) counts as leaving: it saves first,
    and if that fails it asks the same Unsaved Changes question as closing
    (FILE-04), so a failed save never loses text by a plain click.
  - **Conflict or deleted before Task 11's banners.** A save that finds the
    file changed or gone doesn't write and logs. Leaving then asks the
    Unsaved Changes question too, since the edits aren't on disk.
  - **A note over 10 MB** (VLT-01) opens in a plain monospace read-only text
    view under the info banner. It is never parsed or styled.
  - **Switching vault or quitting asks per note,** each note that couldn't be
    saved in turn. Nothing is discarded unless every question was answered
    without Cancel. Cancel keeps the old vault and all its windows.
  - **New copy:** a note that can't be read shows a toast "Couldn’t open
    “Name”", and the window keeps its current note.
- **Titles (Task 10, milestone 3).** Choices where NOTE-01 to NOTE-04 are
  silent:
  - **Taken names are flagged as you type** (error state and tooltip), not
    only on Enter. Enter on a taken name stays in the field; focus leaving
    with a taken or invalid name reverts it. Enter on an invalid name
    reverts it.
  - **Enter on a title that hasn't changed fixes it** (an explicit
    commit); focus leaving without a change doesn't.
  - **Auto-title runs after any save that wrote the file** (autosave, leaving
    the note, closing, quitting) and never when nothing was written.
  - **An empty note is deleted only if the file on disk is empty too,** so a
    failed save can't take content with it.
  - **A refused character's tooltip stays until the next edit,** and a
    short toast says the same thing (“/” can't be used in a note title), for
    keyboard and screen-reader users. A new toast replaces the last.
  - **The taken-name error state is also exposed to assistive technology**
    (invalid, described as "A note with this name already exists").
  - **A rename never overwrites:** it uses `renameat2(RENAME_NOREPLACE)`, and
    a name that appeared since the check counts as taken. A folder that
    can't be read refuses the rename. Surrounding whitespace is trimmed from
    a committed title. Auto-titling follows the text last written to disk.

- **Outside changes (Task 11, milestone 3).** Choices where VLT-08 and FILE-04
  are silent:
  - **Leaving with an unresolved conflict asks.** A note with unsaved edits
    behind the changed-on-disk or deleted banner counts as unsaved: closing,
    switching note or vault, and quitting show Unsaved Changes ("“Name”
    couldn’t be saved."), because the user's text isn't on disk. Try Again
    can't help there (saving again hits the same banner), so it keeps the
    window open with the banner showing, as Cancel does. A deleted note
    nobody edited leaves silently.
  - **Own writes are recognised by hash alone.** The record of what Burrow
    last wrote is dropped once an outside change is passed on, so a later
    outside change back to that text is still noticed.
  - **A note deleted outside Burrow keeps its window's claim** until that
    window closes it (Close Note, or opening another note), so no second
    window can open the missing path. It leaves the tree, the recent list
    and every window's history at once. Keep Mine re-creates it, and the
    watcher puts it back in the tree.
  - **Keep Mine on the deleted banner writes even a note nobody edited,**
    since the user asked for the file back. It is not offered for a note
    Burrow can't write (not UTF-8, or too large).
  - **Close Note** shows the most recent note that exists and isn't open in
    another window, or the empty state.
  - **A rename over another note** (`mv a b`, b exists) isn't followed: the
    window on `a` gets the deleted banner and the window on `b` the changed
    one. Several renames in one batch move through temporary names, so a swap
    works. Nested renames in one batch (a folder and a note inside it) have
    no single answer; if that leaves an open note missing, the vault is
    rescanned, and the note then shows the deleted banner.
  - **Reload (E1) is one undo step,** so Ctrl+Z brings the replaced text
    back; the note is clean against the disk after Reload, and dirty again
    after the undo. A silent reload drops the undo history instead.
    Known limit: if the disk version's line ending differs from the
    buffer's, Ctrl+Z restores the text converted to the disk's ending.
  - **The banner is its own widget** (an `AdwBanner` holds one button): the
    same error tint as the welcome window's, 60 px high, Reload in solid
    destructive red.
- **History and syntax (Task 12, milestone 3).** NAV-07 and ED-06:
  - **Back and Forward skip what can't show.** A note that no longer exists
    is dropped from the history. A note open in another window is skipped
    without presenting that window (WIN-01's "focus the other window" is for
    opening, not for stepping), and stays in the history, in order, for when
    that window lets go of it. Alt+Left and Alt+Right claim their keys in the
    capture phase, ahead of GtkSourceView's `move-words`.
  - **An unreadable note stays in the history** as skipped, and its
    "Couldn’t open" toast shows each time Back or Forward reaches it, since
    it may become readable again.
  - **Nothing to go to, nothing happens.** With no existing, free note in
    that direction (or while a leave confirmation is open) Back and Forward
    do nothing: the note isn't saved and no Unsaved Changes dialog appears.
  - **Show Markdown Syntax is per window.** Ctrl+M and the checkmark in the
    main menu follow the window's own state. The `show-markdown-syntax`
    setting only seeds a new window and is never written back.

**Decided while planning milestone 4 (2026-11-15):**
- **Folder rename and New Folder are a popover on the tree row**, as in
  GNOME Files (Ben). The popover holds a name entry and a Rename or Create
  button, and shows errors inline. For New Folder, a placeholder row stands
  where the folder will go.
- **Move To… is a filterable folder list** (Ben): an `AdwDialog` with a
  filter entry over every folder by path. "Vault root" comes first, and the
  item's current folder is dimmed.
- **NAV-01's Tags section and tag clicks move to milestone 6**, with the tag
  filter (C3) (Ben). Milestone 4 indexes tags, so they're ready.
- **Wikilink resolution matches Obsidian**: an exact vault path wins over the
  same-folder preference, so `[[A]]` means the same note everywhere (Ben).
- **Markdown links fall back like Obsidian**: relative first, then by vault
  path and name (Ben).
- **Relative wikilinks** (`[[./A]]`, `[[../x/A]]`) resolve against the note's
  folder; a leading `/` anchors at the root. Burrow never writes either form.
- **Milestone 4 is drafted from real code, as milestone 3 was**, with the
  `burrow-core` tasks in parallel worktrees (Ben).
- **Moves protect other links**: a link that a move would make resolve to a
  different note is rewritten to keep its target (Ben).
- **Wikilinks in quoted front-matter strings are links** (backlinks,
  rewriting) (Ben).
- **Backlinks and NOTE-03's fixed-when-linked count block-reference links and
  note embeds.**
- **Backlinks are grouped by note, and the count counts notes** (Ben, Task 8).
  A note that links twice is one entry with a snippet per link. The button's
  accessible label is the popover's header, "Linked from {n} note" / "Linked
  from {n} notes" (`ngettext`).
- **Shift+Enter on a backlink row opens it in a new window** (Ben, Task 8),
  the same as Ctrl+click: the keyboard route, as in the tree.
- **An unresolved wikilink with a path creates that path** (Ben, Task 6):
  `[[Projects/Plan]]` makes `Projects/Plan.md` and any missing folders, as
  Obsidian does; a bare name still goes to the new-note location. `./` and
  `../` targets resolve against the note's folder, and one that would land
  outside the vault is refused with a toast. A target with an extension
  other than `.md` gets a "Couldn’t find" toast and creates nothing.
- **Ctrl+click and middle-click follow a link even when it is active**
  (WIN-01): they open it in a new window. A plain click on an active link
  still only places the cursor (ED-10).

**Decided while building rename and move (Task 9A, 2026-11-16):**
- **One operation does every rename and move** (`Vault::move_item`). Closed
  notes and the rename go into one `fs::apply_batch`, each write guarded by
  the hash of the bytes it was computed on. **Open notes are never in the
  batch:** their edits go into the buffer (one undo step) only after the
  batch has succeeded, so a failed batch leaves every buffer untouched, and
  the autosave writes them (NOTE-05). Every open note is looked at, not only
  those the index lists, since a link typed but not yet saved isn't in the
  index.
- **Never rename without rewriting links.** While the index is building, an
  explicit rename is refused ("Burrow is still reading the vault. Try again in
  a moment."), and the typed title stays in the field with that message
  inline. If the index worker failed, the move starts one new build and is
  refused the same way; if there is still no index: "Couldn’t read the
  vault’s links, so “Name” wasn’t renamed" (a move says "wasn’t moved").
  There is no "Rename Anyway". Auto-title renames never rewrite and never
  toast (NOTE-03).
- **The disk work runs on a worker** (review of Task 9A): planning and the
  open notes' snapshots on the main thread; reading closed notes, `rewrite`
  and `apply_batch` on a thread; bookkeeping (`path_renamed`, the index,
  `note_written`, the toast) back on the main thread. A second move while one
  runs is refused ("Still updating links. Try again in a moment."), and after
  half a second an "Updating links…" toast shows until the result replaces
  it. **Saves are held only for the panes the move affects** (the moved item
  or anything under it, and the open notes whose links it rewrites; every
  other pane autosaves normally): the batch renames files, so an autosave to
  the old path would recreate a note or raise the deleted banner. A held save
  is `SaveOutcome::Held` and counts as unsaved everywhere (`needs_decision`,
  the leave confirmation, Close), never as clean. While a move affects a
  pane, closing its window is refused with "Still updating links. Try again
  in a moment.", checked again after every await in the confirmation. Quitting,
  switching vaults and closing the last window are refused for as long as any
  move runs, even with nothing unsaved, and the application is held until it
  ends so the process can't exit mid-batch. Every closed note the batch may
  write is held too, in case a window opens it meanwhile. The autosaves are
  re-armed when the move ends.
  Watcher batches that arrive during a move are queued and replayed after it,
  so a rename is never applied twice. If the user typed in an affected
  open note while the worker ran, its edits are computed again from the
  buffer as it is then. `fs::apply_batch` fsyncs each folder once per batch.
- **Open panes Burrow never saves** (read-only, such as a note that isn't
  valid UTF-8, or one whose changes were discarded) are skipped and not
  counted, like closed notes Burrow doesn't edit (FILE-01).
- **E2 counts only notes whose edits landed.** Undo is refused ("Couldn’t
  undo the move") if what is at the target is no longer the item that was
  moved (same device and inode, or a note holding what Burrow last wrote
  there, since an autosave replaces the file), and is void once any later
  rename touched the item's old or new path (another note may own the name
  now). A rewritten link found again by Undo
  must be a real link in the note's current text, never the same characters in
  a code span or plain text.
- **Failure copy.** A note that can't be written, or that changed on disk
  since it was read: "Couldn’t update links in “Name”" (the rename is
  reverted). If the rollback itself failed for some file: "Couldn’t update
  links in “Name”. The vault may be partly changed." (10 s instead of 5). A
  refused rename on its own: "Couldn’t rename “Name”"; if undoing the earlier
  steps failed too: "Couldn’t move “Name”. The vault may be partly changed."
- **Undo toast copy.** "Updated links in N note(s)" stays up 10 s. Undo skips
  a note whose rewritten links no longer read as they did, and says
  "Undone. Links in N note(s) had changed since, so they were left as they
  are." Notes in a window are reverted in their buffer, as another undo step.
- **Not rewritten:** a note over `LARGE_NOTE_BYTES` or not valid UTF-8
  (FILE-01: Burrow doesn't edit them). An open note whose edits are stuck
  behind a disk banner or that hasn't loaded yet fails the move with
  "Couldn’t update links in “Name”" if the index says it links to the item.
- **Copy Link** (`win.copy-link`) copies `[[…]]` per LINK-06 from the vault
  root and shows no toast. Until the index is built it copies the vault path.
- **Row actions have fixed names** for the menus (Task 10): `win.rename-folder`,
  `win.move-to`, `win.new-folder`, `win.copy-link`, each with one string
  parameter, the item's vault-relative path (empty: the vault root, or for
  `copy-link` the open note).

**Decided while building folder rename, Move To… and drag and drop (Task 9B,
2026-11-16):**
- **The folder popover is on the row.** Rename… and New Folder show a
  popover over the row (a name entry and a Rename or Create button, Enter
  commits, Esc cancels). Errors show inline under the entry as you type, with
  the same rules as a note title (NOTE-04: no `/`, control characters, leading
  dot, trailing dot or space; 250 bytes) and a case-insensitive taken check
  against every file and folder name in the parent. The entry doesn't strip
  forbidden characters (a note's title does); it names the one it found.
  Refusals that come back from the vault (a busy move, a name taken since)
  show in the same place.
- **New Folder's placeholder row is per window.** It is in the shared tree
  store, so it stays put while other windows rename folders around it, but
  each sidebar filters out the ones other sidebars made: only the window that
  asked sees it. It sorts first among the folders, reads "New Folder" and has
  no expander. It goes when the popover closes, however it closes; a
  successful Create selects the new folder (where the next New Note goes,
  NOTE-02). The parent folder opens in that window to show it.
- **A popover can't outlive its row.** If its row is bound to another widget,
  scrolled out or removed (another window renamed or removed the folder), the
  popover closes, and a New Folder placeholder goes with it. The user starts
  again.
- **Move To… (`app/move_dialog.rs`).** An `AdwDialog` titled “Move “Name””, a
  filter entry (every word, any case, matched against the path), and the
  folders by path with "Vault root" first. The item's current folder is
  dimmed and can't be chosen; a folder's own folder and everything under it
  aren't listed. Down and Up in the filter move the choice. Enter or Move
  confirms. If the chosen folder already holds a name that matches in any
  case, the dialog says "“Folder” already has an item with this name" and Move
  stays off.
- **Drag and drop (NOTE-06).** Notes and folders drag; folder rows and the
  tree's empty area (the vault root) take drops. The row under the pointer is
  tinted and outlined; the empty area outlines the list. A drop is refused (no
  highlight) onto the item itself, below itself, or into the folder it is in. A drop onto a collapsed folder opens it in the window that
  dropped (GtkTreeExpander also opens a folder you hover on).
  Only drags within Burrow are accepted (the payload is a row, not text).
- **Every mutating operation checks the running move.** New Folder is
  refused ("Still updating links. Try again in a moment.") while a move runs;
  the others go through `move_item`, which refuses itself.
- **Failures** of a folder rename, Move To… or a drop use the same toasts as
  Task 9A (§11).
- **A drop on a note row goes into that note's folder** (Ben, review of Task
  9B), as in Obsidian and GNOME Files. The note's folder's row is highlighted
  if it is showing, the list for the vault root. A drop into the folder the
  item is in already is still refused. This replaces "onto a note row" in the
  refusals above.
- **Folders opened by hovering during a drag stay open and are remembered**
  (Ben): that is GtkTreeExpander's behaviour, kept.

**Decided while building delayed trash, folder delete and the context menus
(Task 10, 2026-11-17):**
- **Hidden means out of the vault, not off the disk.** Move to Trash queues the
  path (`TrashQueue`) and rescans it as absent: the tree, `entries`, the index
  (link resolution, autocomplete, backlinks, so nothing filters at the reader),
  the recent list and every window's history lose it, as if deleted from
  outside. Undo takes it out of the queue and rescans, which brings it all
  back, together with the recent, auto-titled and expanded entries it took
  with it. A window's back history isn't restored; the window that showed the
  note reopens it if it still shows the note it moved on to.
- **The watcher ignores hidden paths** (a pending item exists on disk the
  whole time), so the tree never flickers it back; an outside rename of a
  pending item, or of its folder, remaps the queue. Moves and folder renames
  also remap it.
- **One rule for names.** A pending item's name counts as free in every taken
  check (new note, New Folder, title rename, Move To…, the folder popover), and
  everything that then creates that name commits the pending trash first
  (`commit_conflicting`): New Note, New Folder, a note made from a link, a
  rename and a move. If the trash can't take it, the item comes back and the
  operation fails with its usual error.
- **Committing.** The timer (6 s) and a second deletion trash with
  `gio::File::trash` asynchronously, holding the application until it ends. Only
  a name conflict and quit commit blocking (they need the name free, or the
  process is ending). Quit and leaving the vault commit everything pending (`close_all`, and the last window closing); a trash the
  location refuses at that point leaves the item where it is: nothing is
  deleted for good without the question.
- **No trash.** `access::can-trash` is asked first: a location without one goes
  straight to "Delete “Name” Permanently?" with no toast. If the trash call
  itself later says "not supported", the same question is asked then (Cancel
  keeps the item). Any other failure (permissions, full disk) brings the item
  back with "Couldn’t move “Name” to the trash". A folder is deleted
  recursively. `BURROW_TRACE_NO_TRASH=1` makes every location look trashless,
  for checking the dialog where no such filesystem exists.
- **E4 counts every file** at any depth (not folders, not following links)
  with `ngettext`; an empty folder or one holding only folders is trashed
  without the question. E4 asks for libadwaita's wide layout so the two
  buttons sit side by side, as in the mockup.
- **Deleting the open note.** The window shows its most recently viewed other
  note (its history, then the vault's recent list), or No Note Open. Unsaved
  edits are discarded silently. Other windows showing a note in the deleted
  item do the same.
- **Undo during a move waits for it.** Undo of a trash asked for while a move
  runs is remembered and runs when the move is over (after the queued watcher
  batches), and the timer holds the trash back meanwhile, so the item is never
  trashed under a pending Undo. Undo after the six seconds says "already on its
  way to the trash" while the trash runs and "already in the trash" once it is
  done.
- **The answer is for the item that was asked about.** E4 and "Delete
  Permanently?" remember the item's device and inode; if something else is at
  the path when the user answers, a toast says so and nothing is done. The
  question for a trash the location refuses is asked in the window that deleted
  the item.
- **After a trash started from the tree nothing is selected** until the user
  picks a row, so a second Delete (or key repeat) can't trash the note that
  just showed. A hidden note is never written back into the index or the
  watcher's own-write record by a save that raced the delete. A refused move
  commits no pending trash; the name is committed only once every refusal is
  behind it.
- **A move's Undo token is void once a trash touched its paths** (the trash is
  logged in `renames`), and Undo of a trash and a new trash are refused while a
  move runs; a move waits (Busy) while an item is on its way to the trash.
- **Context menus (`app/context_menu.rs`)** are built per row with the path as
  each action's string target (`win.open-in-new-window`, `win.copy-link`,
  `win.rename-item`, `win.move-to`, `win.show-in-files`, `win.trash`,
  `win.new-note-in`, `win.new-folder`). Right click selects the row first, as
  Files does (so Delete and the menu act on what is highlighted), where the
  mockup keeps the open note's highlight. The Menu key and Shift+F10 open the
  selected row's menu (D5 near the top when nothing is selected). Accelerators
  are shown, not bound: GTK shows Shift+Return where the mockup says
  Shift+Enter. Show in Files uses `GtkFileLauncher` (the portal's `ShowItems`).
- **Delete is the tree's key only**: a capture-phase controller on the list,
  and only while focus is on the list or one of its rows (never in a row's
  popover entry or the editor). §6.1 G18 records the popover-menu edge found.
- **A drag only counts within its own vault's tree.** A dragged row must be
  the same object as the row in the sidebar it is dropped on, not only the
  same path: an old vault's window can stay open (`App::retiring`), where the
  same path is another file. Move To… is refused with the busy toast while a
  move runs, like rename and New Folder; the drag icon is a still picture;
  starting a popover closes any other; the dimmed current folder in Move To…
  says "Current folder" in its tooltip and accessible description.
- **Not built (concerns):** the list doesn't auto-scroll while a drag is held
  near its edge.
- **Final review fixes (2026-11-17).**
  - A link whose folder path has a hidden part (`[[.git/Notes]]`,
    `[[.burrow/Plan]]`, `[[Projects/.drafts/X]]`) never makes a note, whether
    the folder exists or not: following it says "Couldn’t create a note", like
    any title NOTE-04 refuses, and the autocomplete's create does nothing. A
    folder the link would make follows NOTE-04's rules too. Such a note would
    be open but invisible in the tree, and inside `.burrow/` it would break
    VLT-02.
  - While a move affects a pane (it renames the note, or rewrites its links in
    the buffer) the pane can't be left and its window can't be closed, saved or
    not: "Still updating links. Try again in a moment." If an open note's
    rewrite still can't land, a toast says "Links in N open notes couldn’t be
    updated"; nothing is dropped silently.
  - New note, a note made from a link or the autocomplete, and the auto-title
    rename are refused (or, for the retitle, wait) while a move runs. An empty
    auto-titled note left during a move is deleted once it is over.
  - Undo of a move follows a rewritten note through renames made since; a
    rewritten note that is gone counts in "Links in N notes had changed since".
  - An item waiting for the trash can't be moved or renamed (a stale Move To…
    dialog): "Couldn’t move “Name” there".
- **Ben's checklist round (2026-11-17).**
  - **Tab completes in place (ED-16, Ben's ruling).** Tab fills the selected
    result's target (LINK-06) in where the typed part was, and leaves the
    cursor at its end, still inside `[[…]]`, with the popover open: the user
    can type `#` for the headings, `|` for an alias, or press Enter. On an
    alias result it fills `Target|alias` with the cursor after the alias; on
    a heading result it fills the heading. On "Create note “…”" Tab leaves
    the typed text as it is and creates nothing. Each Tab is one undo step.
    Enter keeps inserting, stepping past `]]` and closing. This replaces the
    original "Enter or Tab inserts". **New copy:** the hint row reads "↑↓
    Choose · Tab Complete · Enter Link · | Add alias" (`Tab`, `Complete`).
    The popup is about 410 px wide to fit it, against B3's 330 px (Ben).
  - **Editing a link opens the autocomplete (ED-16, Ben's ruling).** Typing
    or deleting inside the target part of a link that is there already
    (between `[[` and the first `#`, `|` or `]]`) opens the popover, the
    query being the target up to the cursor; inside the heading part it
    lists that note's headings. Moving the cursor or clicking into a link
    opens nothing; only an edit does (a character, Backspace or Delete, not
    paste or undo). A choice replaces the whole part (the target up to `#`,
    `|` or `]]`; or the heading), keeping what follows; Enter then moves past
    the link's `]]`. Edits in the alias part, in code, or in a link without
    its `]]` open nothing; embeds `![[…]]` count as links. Esc closes it and
    leaves the text, and further edits in that same link leave it closed
    until the user edits somewhere else. An alias result chosen for a target
    that already has a `#heading` writes the target only, since
    `[[Target|alias#Heading]]` would not be a link.
  - **Backlinks popover (B4).** It shares the autocomplete's measurements:
    6 px around the list, rows that touch with 8 × 10 px of room and an 8 px
    radius, and the header on the rows' text edge. No row is selected when
    it opens (the list has no selection; hover and keyboard focus show the
    row). The snippet is in the palette's dim text colour, and the link sits
    on a chip of the accent at 16 % (light) or 38 % (dark), B4's `--mark`, in
    the snippet's own colour, with a narrow no-break space either side as
    its padding.
  - **The right-click menu hangs from the row (NAV-02).** It points at the
    row's bottom edge under the pointer, as the keyboard's menu points at
    the whole row, so it no longer covers the row it belongs to. Its arrow
    is at the pointer, 32 px in from the menu's left edge as in D1, D2 and
    D5, never on the rounded corner. A right click in the gap between two
    rows opens nothing; D5 is for the empty space below the rows.
  - **One drop highlight (NOTE-06).** GTK's own square `:drop(active)`
    outline is off on the tree's rows and list; Burrow's folder highlight is
    the only one, also when the pointer is on a note row. The vault root
    takes a drop only over the empty space below the last row (not the gaps
    between rows), and its highlight tints and outlines the tree with the
    rows' rounded corners.


**Decided while planning milestone 5 (2026-11-18):**
- **Rename Property… changes this note only** (Ben). Other notes keep their
  key.
- **A wikilink in a property value is a clickable link** (Ben). It is styled
  resolved or unresolved, and follows LINK-01. A click on the link opens it;
  a click beside it edits the value as text.
- **The narrow summary row (G1) moves to milestone 8** (Ben), with the other
  narrow layouts. Until then the full block shows at every width.
- **List chips suggest values from the vault** (Ben): existing tags for
  `tags`, and values other notes use for that key elsewhere.
- **A property edit is an edit of the note's text.** It goes into the buffer
  as one undo step and is saved by autosave, so Ctrl+Z undoes it and the
  FILE-02 conflict rules apply unchanged.
- **Text and number values commit on Enter or when the field loses focus,**
  and before the note is left. Esc restores the value.
- **A property's type belongs to its key, across the vault** (as in
  Obsidian's `types.json`). Changing a type never rewrites any note: a value
  that doesn't fit shows PROP-02's warning. A type the user chooses is stored;
  an inferred type never is.
- **An empty value is written `key:`,** with nothing after the colon, for
  every type.
- **Removing the last property removes the whole block,** unless comments
  remain in it (PROP-05 never drops them).
- **A key given twice** shows every occurrence read-only, with PROP-05's
  tooltip.
- **Invalid front matter (PROP-06)** stays visible as raw text in the editor,
  where the user can fix it by typing. Burrow's own controls never touch it.
  Front matter that is valid YAML but not a map is treated the same way.
- **"Use Obsidian Property Types" counts as on** until the Preferences dialog
  exists (milestone 8).
- **A list with a comment inside it is read-only** (PROP-05), with the same
  tooltip as other values Burrow can't edit. That covers a comment before the
  first item, between items, before a flow list's `]`, and on a block list's
  last item's line, because a comment must never end up beside a different
  item. A comment after a flow list's `]` stays where it is, and the list
  stays editable.
- **Rare forms count as invalid (PROP-06):** a top-level flow map (`{a: 1}`),
  a block closed by `...`, a tab after a key's colon, and a block holding
  U+2029. A new key or a changed value could break them, so they stay raw.
- **Removing one occurrence of a key given twice is allowed.** It is how the
  user resolves the duplicate from the row menu; the other occurrence then
  becomes editable.
- **Front matter being typed in stays visible and unguarded while the cursor
  is inside it.** ED-05's hiding applies only once the cursor has left the
  block, and validity is never judged again in the middle of an action, so a
  keystroke that makes the block valid can't send the next one into the body.
- **Refused property edits say why in a toast, and the note isn't touched**
  (PROP-05, §15):
  - The note changed under the row: "This property has changed, so the edit
    wasn’t made".
  - A value Burrow can't edit: "Burrow can’t edit this value. Use Show Markdown
    Syntax to change it."
  - A key it can't rename: "Burrow can’t rename this property. Use Show
    Markdown Syntax to change it."
  - An edit that fails the safety check: "Burrow couldn’t make this edit
    safely, so the note wasn’t changed".
  - An invalid number when focus leaves: "“{value}” isn’t a number, so {key}
    keeps its value".
- **A read-only value's key can be renamed** (PROP-01), because only the key's
  bytes change. A key given twice and a complex key can't be: which entry the
  name means isn't clear.
- **A value that doesn't fit its type is edited as the file writes it,** so
  quotes are read as YAML's, and `true` or `12` become a boolean or a number. A
  list that doesn't fit stays display-only: typing over it would replace the
  list with one string.
- **The autosave timer doesn't commit a value being typed.** Only Enter, focus
  leaving, or leaving the note does, so a pause while typing adds no undo step.
- **A value being typed when the file changes outside Burrow counts as an
  unsaved edit.** It goes into the buffer and FILE-02's conflict banner decides.
- **A value holding an escaped NUL or line break is read-only** (PROP-05,
  FILE-03). It shows as written and is edited in Show Markdown Syntax. A list
  holding such an item is read-only too, and a key holding one is a complex key.
- **A field commits only after the user has changed its text,** so leaving a
  note never writes a row nobody touched (FILE-03).
- **`<<` can't be a property name.** YAML 1.1 readers take it as a merge.
- **Right-clicking in a text field keeps GTK's Cut, Copy and Paste** (PROP-01).
  Rename Property… and Remove Property are a section of the same menu.
  Right-clicking a row's icon, key or empty part opens the row menu.
- **Read-only and display-only values are keyboard stops** (PROP-01, ED-24).
  This replaces skipping them. Tab lands on the value, which reads its key,
  value and why it can't be edited, and the Menu key and Shift+F10 open the row
  menu there.
- **A list's chips are one keyboard stop, the entry after them** (PROP-02),
  as in GNOME's tag entries. Left at the entry's start, or Backspace in the
  empty entry, moves onto the last chip; Left and Right move between chips;
  Backspace or Delete removes the chip with focus; Enter on a chip that is a
  link follows it. Tab and Shift+Tab from the entry leave the row; from a
  chip, Tab goes to the entry first. A click on a chip beside its link
  selects it; chips aren't edited in place.
- **Nothing is preselected in a list's suggestions** (Ben). Down selects
  the top row and Up the bottom one, and from there they wrap (R6, below);
  Up from the top no longer clears the selection. Enter adds the
  text as typed unless the user arrowed to a suggestion; Tab takes the
  arrowed one, else the top one. A new tag that partly matches an existing
  one never silently becomes it. Focus leaving the row adds what was typed.
- **In `tags`, a space ends a tag like a comma** (Ben): tags can't hold
  spaces. Other lists split only on a comma or a line break (and Enter).
  Neither splits inside a `[[…]]`.
- **A refused add keeps the typed text in the entry** (Ben), marked as an
  error. **An item already in the list is a refused add** (Ben): the text
  stays, the existing chip is highlighted for a moment, and a screen reader
  hears "“{item}” is already in the list". Tags compare without `#` and
  without case, as the tag index does; other items compare exactly.
- **A list edit is made against the list the row showed.** If the note's
  list changed meanwhile (an outside reload or an undo not yet shown), the
  edit is refused as stale, so it can't undo the other change.
- **A chip's remove button shows on hover and on keyboard focus,** and the chip
  widens by the button while it shows.
- **Only wikilinks are links in a property value** (§20 above). A Markdown link
  and an embed stay text. A link shows its alias, or its target as written
  (with any `#heading`), as the editor shows it.
- **A text value with a link, at rest, gives the click to the link** (PROP-01).
  So right-clicking it opens the row menu, not GTK's Cut, Copy and Paste
  (there is nothing selected to cut), and a click beside the link edits the
  raw text with the cursor at its end, not where clicked. Once editing, the
  field's right-click is GTK's menu as for other fields.
- **Suggestions for `tags` include the parents of nested tags** (`project`
  for `project/burrow`), as Obsidian's do.
- **The date picker is a grid of buttons, not a `GtkCalendar`** (PROP-02,
  B2). B2 puts the month and year between one pair of arrows, and every day
  must be a focusable, named widget: the grid is one keyboard stop, the arrow
  keys move the day, PageUp and PageDown the month, Enter picks, Esc closes
  unchanged. A day reads as its full date, with "Selected" and "Today" as its
  description. The week starts on the locale's first weekday, Monday where the
  locale has none (C, POSIX).
- **Picking a day keeps the time; with none it is 09:00** (PROP-02). A value
  with seconds keeps them when only the day changes; changing the time writes
  `HH:MM`. The time entry reads `HH:MM`, `H:MM` and, on a 12-hour clock,
  `h:mm am/pm`; it commits on Enter or focus leaving, and invalid text marks
  the entry and writes nothing. An empty Date opens on today with nothing
  selected, and Clear writes an empty value (`key:`).
- **Clear, Today and a picked day are one edit each** (PROP-02). A time typed
  and not yet committed goes into that edit (Clear drops it). A pick while the
  typed time isn't a time writes nothing: the entry stays marked, with its
  text, and the picker stays open. Retyping the time a value already has
  changes nothing, so its seconds stay. A valid time typed into an empty
  Date & Time row, then left, writes today's date with that time. Year 0000
  isn't a date (`fits` and the picker agree).
- **The faint Add property row takes room while it shows** (PROP-01; Ben,
  2026-11-24, replacing "floats over the body"). A note with no properties
  has no gap under its title (A3). The row shows between the title and its
  divider while the pointer or focus is in the header, and goes a moment
  after both have left. The text jumps down for it, with no animation, so
  the row has even space above and below. A valid block with no keys shows
  it the same way. Tab from the title reaches it. A note Burrow won't
  change, and front matter that isn't valid (PROP-06), have no Add property.
- **Add property keeps a type the user chose** (PROP-04). The list starts on
  the name's type (stored, else the notes') and follows the name until the
  user picks one. `tags` and `aliases` show List and can't be changed. A type
  is stored unless the vault stores it already or the key would show it
  without: an empty value reads as Text, and the other notes' values as what
  they infer. So a new Text property in a vault with no other use of the key
  writes no types file, but a Text pick on a key other notes use as a number is
  stored. A types file that can't be read stops the add: the popover stays
  open, with the name and the reason under it. When Burrow first changes a
  types file it writes it in Obsidian's own format (two-space JSON); only that
  entry's value changes, and other members, unknown types and the order stay. Enter in
  the name is Add; Enter on a suggestion the user arrowed to takes it; the
  type list is one Tab stop between the name and Add. When the new row is a
  date, its button takes the focus and the picker stays closed.
- **A property's type icon is its menu** (PROP-04). On a note Burrow can
  change, a click, Enter or Space on the icon opens the six types with the
  current one checked (not for `tags` and `aliases`). The icon is a keyboard
  stop named "Property type: Text".

- **Burrow's own edits never count as typing** (final review). An edit from
  the properties block or a NOTE-05 link rewrite hides front matter as
  usual and updates the block at once, even if the user was typing in raw
  front matter. Cost: in that rare case the raw text closes under the user.

**Decided from Ben's milestone 5 checklist (2026-11-23):**

- **Invalid front matter has no block** (PROP-06, Ben). Its YAML shows as
  text straight under the title's divider, with the warning icon after the
  opening `---` (PROP-06's tooltip). The icon follows validity live, even
  while the cursor is in the YAML. This replaces the empty block with only a
  warning between two dividers.
- **Show Markdown Syntax keeps the top of the note in view** (ED-06, Ben).
  With the header in view, Ctrl+M keeps the scroll position, clamped to the
  start of the text; with text at the top, the first visible line stays
  (§6.1 G20).
- **The scroll wheel scrolls the note over the header and properties block**
  (PROP-01, Ben), with GtkScrolledWindow's wheel step and touchpad coasting.
- **The faint Add property row has even space above and below** (PROP-01,
  Ben). That needs room, so the text moves down while the row shows (see
  "takes room while it shows" above).
- **Typing `[[` in a Text value or a List's entry opens ED-16's link popup**
  (Ben). Not in Tags, Aliases, Number, Date, a mismatched value or Add
  property's name. Tab completes in place as in the editor. In a Text value,
  Enter on a result writes the link and the next Enter commits the value; in
  a List, Enter on a result adds the item. `[[` auto-pairs, `]` steps over
  only the `]]` that `[[` added (R6, below) and Backspace removes an empty
  `[[]]`, as in the editor. `[[#`
  lists no headings in a value, since the block isn't in the note's text.
- **A Date & Time picker stays open after a day click** (PROP-02, Ben), with
  focus in the time entry. Enter there, Today, Clear, Esc or a click outside
  closes it. Today keeps the typed time. A Date picker still closes on a day
  click.
- **Times follow GNOME's Time Format setting** (PROP-02, Ben):
  `org.gnome.desktop.interface clock-format`, else the locale. In 12-hour
  mode times show as `4:45 PM`, using the locale's am/pm words, or
  translatable "AM"/"PM" when it has none. Either mode accepts `16:45`,
  `4:45 pm`, `4:45p` and `4 pm`; an hour alone needs am or pm. There is no
  AM/PM toggle. The file always stores 24-hour time. The setting is followed
  live.
- **Property names that differ only in case are taken** (PROP-04, Ben). Add
  property and Rename refuse a name equal to another key of the note ignoring
  case, and Add property's suggestions leave such names out. Changing only the
  case of a key by renaming it is allowed. Notes that already hold both keep
  them.

**Decided while planning milestone 6 (2026-11-24):**

- **A match in front matter highlights its property row** (Ben). When the
  properties block shows, a search result whose match is in a front-matter
  value opens the note scrolled to the block, with that value's row
  highlighted, and find in note (ED-21) counts such matches and steps onto
  the row instead of revealing the YAML. With Show Markdown Syntax on, the
  front matter is text and matches are highlighted in it as anywhere else.
- **The quick switcher matches aliases** (Ben), as the link popup does
  (ED-16): the row shows the alias, with "Title · folder" under it, and
  opens the note.
- **A search word matches anywhere in a word** (Ben): case-insensitive and
  accent-folded substring matching, so "rest" finds "restic" and "forest",
  and "cafe" finds "café". A quoted phrase matches the same way, as one run.
- **Front-matter keys aren't searched,** only values (NAV-05). Titles are
  file names (NOTE-03).
- **Search keeps the vault's text in memory on a worker thread** (VLT-07,
  PERF-05; one copy, see below). It is filled by its own read of the vault at open and kept
  current from the same changes the index gets. Queries carry a generation;
  stale results are dropped.
- **Every matching note is listed, with up to five matching lines each.**
  "N results in M notes" counts every match. A note with more matching
  lines ends with a "{n} more in this note" row that opens the note at its
  sixth matching line. A line with several matches is one snippet with each
  highlighted. Notes whose title matches come first, then the rest in path
  order.
- **The switcher's empty query lists recently opened notes** (VaultState's
  recent list, newest first), leaving out the note open in this window.
- **Tags are listed flat** (LINK-04's counts): `a/b` is its own row and also
  counts under `a`. Filtering by `a` lists notes with `a` or `a/…`.
- **A click on a tag chip in the properties block opens the tag filter,** as
  an inactive tag in the body does (ED-10). A click beside the chip's text
  still selects the chip, and Enter on a focused tag chip opens the filter.
- **Ctrl+F with text selected starts with that text** (one line only), as in
  GNOME Text Editor.
- **Find in note is unavailable in a note opened read-only as plain text**
  (over 10 MB): the action is insensitive there.
- **The quick switcher shows one row per note** (NAV-04): its best match,
  the title or one alias. Its entry's placeholder is "Go to a note". Shift+Enter
  or a middle click opens in a new window, and Shift+Enter on the Create row
  (or Ctrl+Shift+Enter) creates the note in a new window. It is an
  `AdwDialog`, so GNOME centres it and dims the window, rather than hanging
  it near the top as C1 does (a platform convention).
- **While the index builds, Create in the switcher opens an existing note of
  that name** (any folder, ignoring case) instead of making a second one.
- **A read-only front-matter value is searched by its text only** (nested
  values, block text, list items), never its inner keys or comments.
- **Opening a search result keeps focus in the results** (NAV-05). The
  note's cursor goes to the match's start, which reveals its element's
  syntax; Esc in the search then puts focus in the note.
- **While the search is open, any note shown in that window highlights the
  query's matches.** After an edit they come back only when the query
  changes or a result is chosen, so an autosave's re-run never re-highlights
  an edited note.
- **Highlights in another window last until the search that made them
  closes or changes its query,** or that note is edited or replaced.
- **Ctrl+Shift+F with the search open focuses the entry and selects its
  text;** the toggle closes it.
- **Search snippets are plain text** with Markdown markers dropped, cut to
  about 120 characters around the first match. A line in a code block shows
  in the normal font (C2 shows it monospace): results don't say which lines
  are code.
- **The search entry's placeholder is "Search notes".**
- **A front-matter match tints its whole value cell** in the properties
  block.
- **The tag filter's Back and Esc always return to the tree.** Opening the
  filter while the search is open closes the search and clears its
  highlights. Opening it moves focus onto its first row, even from a click
  in a note.
- **Every click on a body tag opens the filter in this window** (ED-10),
  Ctrl+click and middle click included, which are claimed so a middle click
  doesn't paste. Ctrl+Alt+Enter is the same as Alt+Enter.
- **The tag pill under a filter row hugs its text** (C3 draws a full-width
  bar), and it shows the filter's tag even for a note listed through a
  nested tag.
- **The Tags section is part of the sidebar's list,** after the tree. Down
  from the tree's last row, or Tab in the tree, reaches the first tag; Up
  goes back. A strip at least one row tall between the tree and the Tags
  heading stays the vault root's empty space (D5, NOTE-06).
- **Tag filter copy:** an empty filter says "No Notes" / "No notes are
  tagged “#x”."; its list is "Notes tagged #x"; a tag row reads "Tag
  homelab, 3 notes"; a tag chip's description is "Tag. Press Enter to show
  its notes, or Delete to remove it."
- **Tag chips show their name as plain text,** not as a link.
- **Find in note (ED-21) follows GNOME Text Editor:**
  - The current match is orange, in the text and on a property row; the
    others are yellow.
  - Typing goes to the first match at or after where the cursor was when the
    bar opened. The entry waits GTK's usual 150 ms.
  - While the properties block shows, only front-matter values count, not
    keys, fences or comments.
  - Stepping onto a property row drops the text selection; Esc with a row
    current puts focus in the note.
  - The count reads "N of M", or "M matches" when an edit removed the
    current match, and is blank before anything is typed.
  - The bar keeps its text when closed, and Ctrl+F searches it again from
    the cursor. With the bar open, Ctrl+F with a new one-line selection
    takes that text; otherwise it refocuses the entry.
  - Esc closes the bar from its entry only. The bar has a close button.
  - While the bar is open, the sidebar search doesn't paint its highlights
    in that note.
  - Ctrl+F works anywhere in the window, the sidebar included (§14 lists
    it under Editor), but not while a dialog is open. Ctrl+G and
    Ctrl+Shift+G step the matches, after any focused search entry.
- **Find in note matches as vault search does** (Ben, 2026-11-26): case- and
  accent-folded, so "cafe" finds "café" in both. It uses Burrow's own
  matcher, not `GtkSourceSearchContext`; this replaces ED-21's original
  wording.
  Find's text is one phrase exactly as typed, quotes and spaces included
  (not trimmed), as in GNOME Text Editor; only vault search splits words and
  reads quotes.
- **Search and find match across formatting marks** (Ben, 2026-11-26). The
  markers of bold, italic, strikethrough, `==highlight==`, inline code and a
  heading's `#`s don't count when matching, so "Some bold" finds
  `Some **bold**`, and a highlight covers just the visible text. Links stay as
  written: a wikilink's target and alias, and a Markdown link's text and URL,
  are all searchable. Typing the markers themselves ("**bold**") doesn't
  match. Front matter isn't affected.
- **Search keeps one copy of the vault's text** (Ben, 2026-11-26). It matches
  the original text case-insensitively, and only notes whose text folding
  changes beyond ASCII case (accented and other non-ASCII letters) also keep
  a folded copy. Results are unchanged. This replaces keeping a folded copy
  of every note.

**Decided while planning milestone 7 (2026-11-28):**
- **Ctrl+K makes a Markdown link** (Ben). It wraps the selection as
  `[text]()` with the cursor between the parentheses; with nothing selected
  it inserts `[]()` with the cursor between the brackets. Notes are still
  linked by typing `[[` (ED-16).
- **Enter continues a quote or callout** (Ben). A new line starts with the
  same `>` prefix, nesting kept, and Enter on an empty `>` line ends the
  quote, as lists do (ED-17).
- **Files that aren't images are attached too** (Ben). Dropped or pasted, they
  follow ED-18's folder rules (copied from outside the vault, linked in place
  inside it) and are linked as `[name](<path>)`, not `![](…)`.
- **Spell check starts in the system language** (Ben). The language list in
  the editor's right-click menu (libspelling's) switches it, and the choice is
  remembered app-wide. With no saved language (or one no longer installed)
  it starts in the system language if a dictionary exists for it, else an
  installed dictionary of the same language (`en_AU` → `en_US`; a plain
  dictionary before a variant such as `en_US-large`, then by name), else
  libspelling's default (controller, 2026-12-01: `en_AU` has no hunspell
  dictionary on Ben's machine, so nothing was checked until he chose one). The `spell-check` setting works now; its
  switch in Preferences comes with milestone 8.
- **Code blocks over 150 lines stay monospace-only** (ED-20, controller). A
  block is highlighted in one idle callback, and a dense 300-line block costs
  about 14 ms to re-highlight, over PERF-01's 8 ms idle chunk; 150 lines
  keeps it within. A block that grows past 150 lines loses its colours.
  v1.x may lift the cap by highlighting in slices.
- **Where attachment links go** (controller, Task 5 review). Images go on
  lines of their own, so they render (ED-11): on a blank line in place (from
  column 0, unless the line before is a list item), at the start of a line
  with text before it, anywhere else on a new line after it, as the insert
  menu does (ED-13). Links to other files are inline Markdown, so they go in
  at the drop point or the cursor like typed text, and a paste over a
  selection replaces it in place. Several files go one per line; a set with
  an image in it is placed as images are. A dropped URI that isn't a local
  file (a link dragged from a browser) goes in as text. After front matter
  that ends the note with no line break, a link starts a new line, so the
  closing `---` stays a fence. `[`, `]`, `\` and `|` in a file's name are
  escaped in the link text, so the link holds in a table cell.
- **Never inside a table or a code block** (Ben, 2026-11-30, final review
  I1, ED-18). An image pasted or dropped with the point in a table or a
  code block (fenced or indented) goes after that block's last line, placed
  as the insert menu places a block (ED-13: a blank line between, and one
  after if text follows); in a table it would be a row that never renders.
  A link to any other file stays inline in a table cell, but inside a code
  block it goes after the block too, since a link there is plain code. A
  paste over a selection still replaces the selection; the links go after
  the block. Several files go together, placed as the set's type says.
  Known limit: when that block is itself inside a quote or a list item,
  the image goes at column 0 after it, so it ends the quote or list (it
  still renders; carrying the container's prefix is left for later).
- **A paste, drop or Image… finishing after a reload** (Ben, 2026-11-30,
  final review C2, ED-18, ED-17, VLT-08). If the note's text was replaced
  (a load, a silent reload, Reload on the conflict banner) while a paste,
  drop or Image… was still finishing (the clipboard read, the PNG encode,
  the copy, the file chooser), the attachment still goes in: its links go
  at the cursor in the reloaded note, placed as a fresh drop or paste there
  would be (the rules above), and nothing is deleted. Pasted text likewise
  goes in at the cursor, as it is. Before this, the place collapsed with
  the reload and the whole note was replaced by the link.
- **Copies get Windows-safe names** (controller, Task 5 review). A file copied
  in from outside keeps its name with `\ / : * ? " < > |` and control
  characters made `-`, leading dots and trailing dots and spaces removed, and
  `_` after a reserved stem (`CON`, `nul`, …). Files linked in place are never
  renamed.
- **A taken name gets Obsidian's suffix** (controller, Task 5 review):
  `Pasted image 20261128093000 1.png`, `Photo 1.jpg`.
- **Image data pastes as an image only when no text is offered**
  (controller, Task 5 review). A spreadsheet's cells offer both and paste as
  text; a screenshot pastes as an image. File URIs on the clipboard win over
  text.
- **"URL-encoded" in ED-18 is LINK-06's encoding** (controller, Task 5
  review): spaces, `%()<>[]#?\"|` and control characters are encoded inside
  `<…>`; other non-ASCII text stays readable.
- **The sidebar hides only the vault's fixed attachments folder**
  (controller, Task 5 review): the one the vault preference or Obsidian's
  setting names, not per-note `./` folders or the vault's top folder. The rule
  is read when the vault opens. A folder setting naming a hidden folder
  (`.burrow/…`, `.trash`) is ignored (VLT-02).
- **What spell check covers, and its menu** (controller's rulings on the Task 6
  review, ED-22):
  - **A right-click moves the cursor** to the word under the pointer while
    checking is on and the note can be edited, so the menu's suggestions are
    for that word. A selection is left alone. The cursor move's reveal waits
    for the release (ED-04).
  - **"Check Spelling" isn't in the menu.** Checking is switched by the
    `spell-check` setting, whose switch is milestone 8's Preferences.
  - **Skipped:** code, front matter, syntax markers, bare URLs, tags,
    wikilink targets (a plain `[[Note]]` shows its target, so it is skipped
    whole) and `![[…]]` embed targets. **Checked:** a wikilink's alias.
  - **Table cells aren't checked:** the grid is a widget, and the table's
    text is all syntax markers.
  - **PERF-01 holds right after a load too:** typing while spell check's
    first pass over a note is still landing its results is judged like any
    other typing (the bench has a line for it).
  - **Burrow draws the misspelling underline itself** (`LiveView`, in
    `@error_color`): libspelling's underline is a tag style, and GTK counts
    any underline as changing line sizes, so each result re-measured the
    lines it touched and kept GTK busy for ~90 ms after a long note opened.
- **Enter on an empty nested item outdents it one level** (Ben, 2026-11-29,
  ED-17). Nested means under a parent item, not merely indented: an item
  written with a few leading spaces and no item above it is top-level. Only
  an empty top-level item ends the list (its marker goes and no line is
  added). An empty `>` line in a nested quote likewise drops one `>`
  (`> > ` → `> `), and only an empty first-level `>` line ends the quote. An
  empty top-level item inside a quote keeps the `>` (`> - ` → `> `).
- **An empty nested item shows as an empty list item, not a setext
  underline** (Ben, 2026-11-29). A line that is only a list marker (`-`,
  `*`, `+`, `1.`, `1)`, with optional trailing spaces), indented to a list
  item's text (columns counted with tabs expanded, as CommonMark does), is
  an empty nested item: CommonMark reads `- a` / `  - ` as a
  heading `a`, and `  * ` or `   1. ` as the item's text. Display only; the
  file isn't changed. A setext heading outside a list (`a` / `---`, `a` /
  `-`) is still a heading.
- **List indent and outdent** (controller, Task 4 review, ED-17):
  - **Tab** nests an item under the item above at its level: by a tab when
    the list is indented with tabs, else by that item's marker and the space
    after it (`- ` 2 columns, `1. ` 3, `10. ` 4). An ordered item that
    becomes the first at its new level is renumbered to 1 (keeping its
    delimiter, and its width when written with leading zeros), since
    CommonMark only lets an ordered list start inside an item's text at 1.
    The first item of a list has nothing to nest under: Tab is taken and
    changes nothing.
  - **Sub-items move with the item:** indent and outdent take the lines below
    that are deeper than the shallowest selected line, continuation lines
    included. A selection moves every item in it.
  - **Shift+Tab** moves an item to its parent's indentation (or none). The
    old sibling that ends up as the last moved item's first sub-item (one or
    several items selected) is renumbered to 1 if it is ordered (and the
    lists around the move are renumbered, see "Ordered lists are
    renumbered"). On a top-level item Shift+Tab is taken
    and changes nothing; off a list it is GtkSourceView's unindent, as
    before.
- **Ordered lists are renumbered** (Ben, 2026-12-01, ED-17). After Enter
  (a new item), Tab and Shift+Tab, every ordered list the edit touched is
  renumbered in order from its first item's number, at each level touched:
  the list a new item joins, the list a moved item joins, and the list it
  left. A list is the items at one indentation, with one delimiter, under
  one parent (a bullet or another delimiter below starts another list; a
  quote's list is its own). Delimiters stay (`1)`), and a first number
  written with leading zeros sets the width (`08.` → `09.`, `099.` →
  `100.`). The rule that an ordered item first at its new level starts at 1
  stays (CommonMark). Splices for all of it are one undo step with the
  edit. Lists that the edit did not touch keep their numbers. This replaces
  "Later items aren't renumbered". The renumbering reads 400 lines either
  side of the cursor (of the edited lines, below). A list written with
  every item `1.` is renumbered 1, 2, 3 by Enter, Tab and Shift+Tab (the
  whole-list rule, Ben 2026-12-01). **Plain edits renumber too** (Ben,
  2026-12-02, replacing "Not done: deleting an item's line does not
  renumber"): any user edit that adds or removes a line break renumbers, by
  the same rules, the ordered lists on the lines it changed and the lines
  just above and below them: Backspace or Delete joining two lines, a
  selection deleted, cut, typed or pasted over, text with line breaks
  pasted or dropped, and an item deleted so its sub-items join the item
  above. The splices are in the edit's own undo step, and the cursor stays
  by the text it was at. An edit that deletes a list's first item(s)
  keeps the list's start (Ben, 2026-12-02): its new first item takes the
  old first item's number, width and delimiter, and the rest count on
  (`1. a`, `2. b`, `3. c` without `1. a` is `1. b`, `2. c`; a sub-list
  that loses `1. x` starts at `1.` again and stays a sub-list). This is for
  deletions only; Enter, Tab and Shift+Tab keep their rules. Only the
  list that lost its first item(s) and still has an item afterwards keeps
  the start: a list deleted whole gives it to no other list (a later list
  numbered `5.`, `6.` stays so), and a `1.` line in code, front matter or
  a table is no list's first item. Two lists joined by deleting what was
  between them keep the upper list's start.
  GtkSourceView's move-lines and join-lines commands renumber the same
  way. Dragging text within the note goes through the
  same path but isn't checked headless. Not renumbered: undo and redo
  (one Ctrl+Z brings back the old text and numbers exactly), loading or
  reloading a note, Burrow's own edits (link rewrites, property edits),
  and edits within one line, so a number typed by hand stays until a later
  edit that adds or removes a line break next to it. Only lines the parser
  reads as list items change: never a line in code, front matter or a
  table, nor a line that only looks like an item (a `2.` line straight
  after paragraph text, which CommonMark reads as that paragraph's text,
  or a line in an HTML block), except a kept-start list's lines that read
  as an item's text straight under it (the sub-list case above).
  Known limits (review): a kept-start sub-list with a blank line before
  its new first item isn't renumbered (it reads as text, as before); and a
  deletion in the same main-loop turn as an earlier edit, before the
  re-parse, finds no start to keep, so that list counts from its new
  first item. One undo restores either.
- **Enter continuing a list** (controller, Task 4 review, ED-17): Enter in
  the middle of an item splits it (the spaces after the cursor go). Numbers
  keep their delimiter (`9.` → `10.`, `1)` → `2)`) and, with leading zeros,
  their width (`07.` → `08.`). Later items are renumbered (see "Ordered
  lists are renumbered"). A done task
  continues as an open one (`- [ ] `).
- **Formatting keys** (controller, Task 4 review, ED-17): over text already
  wrapped in its marker (just outside the selection, or as its first and
  last characters), a key takes the markers off; at a cursor between an
  empty pair (`**|**`) it removes the pair. Bold and italic go by run length
  (`***x***` is both). The markers must open a span (runs of the marker
  before them on the line pair up, counted after the line's list or quote
  prefix, so a `*` bullet doesn't count), the text between them
  mustn't hold the marker, and `_` doesn't count inside a word. Ctrl+K never
  unwraps. Spaces at the selection's ends stay outside the markers, and code
  around backticks gets a longer, padded fence. A selection over several
  lines is left alone (the key is still taken, so Ctrl+Shift+X never reaches
  GtkSourceView's `change-number`); emphasis across a soft line break is
  valid Markdown, so this is a v1 limit.
- **A pasted URL** (controller, Task 4 review, ED-17) is one word starting
  `http://`, `https://` or `ftp://` (and more), or `mailto:` with an
  address, with no spaces, control characters, `<` or `>`. Over selected
  text it makes `[text](url)`, with `<…>` around a URL whose parentheses
  don't balance. It pastes verbatim when the selection is itself a URL,
  spans lines, is in code, has unbalanced brackets or ends in `\`, and when
  nothing is selected. A web address copied as a URI list counts too.
- **A URL pasted over a selection in front matter is plain text** (Ben,
  2026-11-30, final review M3, ED-17). Front matter is YAML, so it is
  treated like code: the URL replaces the selection as it is.
- **Where Enter and Tab stay plain** (controller, Task 4 review, ED-17): in
  code blocks (Enter; Tab there is four spaces since Ben's 2026-12-01
  ruling, below), front matter and tables (ED-14's keys come first there), on
  lines the parser doesn't call list items (`- - -`), with Shift held (Shift+Enter
  is a plain line break), with the cursor in a marker or the indentation,
  for Enter with a selection, and while an input method composes. Ctrl+Tab
  and Ctrl+Shift+Tab still move focus.
- **Enter stays cheap** (controller, Task 4 review, PERF-01): Enter reads
  the cursor's line first and re-parses only on a list, quote or table
  candidate, so a plain Enter costs nothing more.
- **Table cells split at every unescaped pipe, code included**
  (controller, Task 2 review, ED-14). The table helpers divide cells as GFM
  and comrak do, so they agree with the grid (ED-12): `` `a|b` `` in a cell
  is two cells. Cost: a pipe inside code in a table cell must be written
  `\|`, as in GFM.
- **Table helpers** (controller, Task 2 review, ED-14):
  - **A visit** runs from the cursor coming into a table to it leaving, by a
    key (Esc, an arrow), a click (after the release, ED-04) or any cursor
    move. Re-alignment happens when the table's text on leaving differs from
    its text on coming in, so typing and undoing back changes nothing. A
    load, a reload (VLT-08) or Burrow's own edit (a link rewrite) starts a
    fresh visit. Losing focus, switching notes and closing the window don't
    count as leaving and don't re-align. An autosave during a visit saves the
    unaligned text, and the re-alignment on leaving is a later save. A
    deleted table's visit ends; it doesn't pass to a table that moves up onto
    its line.
  - **Re-alignment:** each column is as wide as its widest cell (at least 3),
    padded as the delimiter row's colons say (left, centred, right). The
    delimiter row is dashes across the slot, colons kept (`|:----|`), as on
    board B6. A short row gets empty cells; a long row keeps its extra cells.
    What comes before a row (a list marker, `>` markers, indentation) is
    kept, and a table in a list item starts at the column the model gives.
    An aligned table isn't touched.
  - **Width** is counted in monospace columns: one per grapheme cluster, two
    for an East Asian wide or fullwidth character or an emoji shown as emoji
    by default. A symbol made emoji with U+FE0F counts one.
  - **Moving:** Tab and Enter select the target cell's text (an empty cell
    gets a cursor one space in). The delimiter row counts as the header.
    Shift+Tab in the first cell is taken and does nothing (no unindent in a
    table). Only cells written in the text are visited.
  - **New rows** have the header's cell count, each as wide as its delimiter
    cell, and the last row's prefix. **A new column** has an empty header and
    5-wide cells, in the rows that have the cursor's cell; leaving fits it.
  - **Modifiers:** the keys are taken only as listed in ED-14. Shift+Enter
    still breaks the line (it can split a row), and Ctrl+Tab still moves
    focus. A row without a `|` doesn't take the keys.
  - **Raw mode** (Ctrl+M) keeps the helpers: ED-14 is about the cursor being
    in a table, whatever the display.
  - **The hint bar** shows for the whole visit, of any table (Ben,
    2026-12-01: not only one just inserted), until the visit ends or the
    view loses focus; it returns when focus does. It sits under the table's last line, its arrow under the
    first column; after an insert the view scrolls once to make room for it,
    and it hides rather than cover the table when there is none.
- **Inserted blocks at the top of a note** (controller, Task 2 review,
  ED-13): a block whose first line is a dash rule (`---`, the divider) gets a
  blank line before it on the note's first line, or it would open front
  matter. A table or callout can start the note.
- **Callout insertion and the type picker** (controller, Task 3 review,
  ED-15, ED-23):
  - **The title follows the type** only while it is the old type's default
    title in the user's language ("Note" → "Warning"), or reads as the
    written type, ignoring case (`[!info] Info` → `[!tip] Tip`). Any other
    title is kept, an empty one stays empty, and a fold marker (`[!tip]-`)
    and the spacing stay.
  - **A callout's current type** is the kind its written type is a name or
    alias of (`[!success]` is a tip), so choosing it changes nothing
    (FILE-03). A type that isn't one of the four (`[!abstract]`, `[!todo]`)
    renders as a note: the picker selects Note, its Esc hint reads "Close",
    and any row chosen rewrites the type, Note included.
  - **Undo:** the insertion and a choice in the picker are an undo step each.
  - **Enter and Tab on a callout's header** (Ben, 2026-12-01, ED-15,
    ED-17): with the cursor anywhere on the header line, or its title
    selected (as a new callout leaves it), Enter and Tab keep the title and
    move the cursor to the start of the body's first line, after its `> `.
    A callout with no body line gets `> ` added. The header is never split
    and the rest never becomes a plain quote. Shift+Tab is not taken. While
    the Callout Type picker is open, Enter is still the picker's.
  - **The keyboard way in** is Ctrl+Enter on a callout's first line, as
    Ctrl+Enter toggles a task; it is tried after the task toggle. Elsewhere
    Ctrl+Enter is still ignored.
  - **Keys:** while the picker shows, Up and Down (wrapping), Enter and Esc
    are its own. Modifier keys leave it open. Any other key closes it,
    changing nothing, and goes on, so typing after an insert replaces the
    selected "Note". A cursor move, a click elsewhere, an edit that isn't
    Burrow's, a load or reload, and focus leaving close it the same way.
    While its line is scrolled out of view it hides, and a key closes it.
  - **The Esc hint names the callout's type** when the picker is reopened
    ("Keep Tip"): one string, "Keep {type}", of which B7's "Keep Note" is the
    Note case.
  - **After a choice,** a callout just inserted keeps its new title
    selected; a reopened one leaves the cursor where it was. A click on the
    icon gives the editor the focus, so the keys reach the picker, and closes
    the link popup and the table hint bar.
  - **Where the picker points:** at the title after an insert (B7), at the
    icon after a click, and at the `[!type]` text after Ctrl+Enter.
  - **The icon's click area** is the 16 px icon and 3 px around it, less than
    the 8 px gap to the title, so a press on the title is the text's.
  - **Colours:** the picker's icons use libadwaita's colours (THEME-01): the
    standalone form of `--accent-blue` for Note, and `--success-color`,
    `--warning-color` and `--error-color`.
  - **Danger keeps the editor's existing icon**, the filled
    `dialog-error-symbolic`, in the picker as in the text (ED-07), not B7's
    outlined "!".
  - **Read-only views** insert no callout and open no picker.
- **The insert menu** (controller, Task 1 review, ED-13, §14):
  - **Where `/` opens it:** on a blank line (empty, or only spaces and
    tabs), except in a code block, a table or the front matter, shown or
    hidden. The `/` is always typed as usual; the menu opens once it is in
    the text.
  - **The query** is the rest of the `/`'s line. The menu closes when the
    `/` goes, the cursor leaves the `/query` (moving within it keeps it
    open), focus leaves, or the note loads or reloads.
  - **Nothing matching** shows a "No matches" row that can't be chosen;
    Enter then closes the menu and makes its line break, and typing on can
    bring matches back.
  - **Filtering** keeps B5's order and group captions, and selects the
    best match. A callout type is offered (after Callout) only when its own
    name matches, so `/call` lists Callout alone.
  - **Ctrl+/ and Insert…** open it at the cursor with nothing to filter:
    "Type to filter" is hidden, and any key but Up, Down, Enter and Esc
    closes it and goes on, as the Callout Type picker does. Where no block
    can go (a code block, a table, the front matter, a read-only note) they
    open nothing and ring the error bell; Ctrl+/ is still taken, so it never
    selects all.
  - **Ctrl+/ isn't an application accelerator** (§14 scopes it to the
    editor): Insert… shows it, as Rename Note… shows F2, and in an entry
    Ctrl+/ still selects all. Ctrl+KP_Divide and a shifted `/` count.
  - **Code Block** inserts an opening and a closing fence with the cursor
    on the info string. **Divider** inserts `---` and a line after it with
    the cursor; between two paragraphs that leaves the cursor's line and a
    blank line before the next one, so the typing there stays apart from
    it (an empty cursor line stays if nothing is typed).
  - **Icons:** Adwaita's for the lists, Task List, Callout (B5's triangle)
    and Image…; Burrow's own for Heading, Quote, Table, Code Block and
    Divider. A callout type the filter offers has the editor's icon for it,
    in its colour.
  - **Image…** chooses one file or several, in a chooser titled "Insert
    Image" with an Insert button, offering **images first and all files as
    a second filter** (Ben: other files are attached too). Cancelled, the
    `/query` stays. The files are attached as ED-18 says (copied in from
    outside the vault, linked in place inside it), but **the links are a
    block like the menu's others**: they replace the `/query` with ED-13's
    blank lines around them, or go on a new line after a line with text,
    whatever the files' type. Drops and pastes keep ED-18's placement.

- **Ben's milestone 7 checklist, round 1, batch A** (2026-12-01; ED-13,
  ED-14, ED-15, ED-16, PROP-04):
  - **Popover arrows** (Ben: "a persistent issue we seem to reintroduce
    with each context menu"): every popover with an arrow is pointed through
    `popover_anchor` (`point_at`, `point_span`, `point_rect`), which aligns
    it to the start and keeps the arrow's tip 32 px in from the start edge,
    at least 20 px (the corner radius and the arrow's half-width), whatever
    the width of what it points at. This replaces the per-menu offsets
    (`-12`, `-6`) that left the editor popovers' arrows on the corner. A
    unit test reads the sources and fails on a `set_pointing_to` or an
    explicit arrow outside that module, and a fidelity check measures the
    insert menu's, the Callout Type picker's and the hint bar's arrows
    against their surfaces. Arrowless popovers (the link popup, the
    suggestions) go through `point_plain`.
  - **Callout types in the `/` filter** (controller): a type is offered when
    its name or its alias matches ("info" for Note, "success" for Tip,
    "error" for Danger, as the picker lists them), so `/info` finds Note
    Callout. The alias isn't translated.
  - **Table hint bar** (Ben): shows whenever the cursor is in a table, not
    only a table just inserted, and goes when the cursor leaves it (ED-14;
    supersedes the entry above that tied it to an insert). It hides under
    another popover (the link popup, the insert menu, the callout picker)
    and returns when that closes with the cursor still in the table, and it
    never shows in a view that can't be edited, as the keys it lists do
    nothing there (controller, review).
  - **Popover guards** (controller, review): arrowed popovers are also
    audited at run time, and a popover can only be built in a file listed in
    the guard test; a menu popped up with no anchor points at the middle of
    its parent, and the folder-name popover's arrow points 48 px along its
    row.

- **Ben's milestone 7 checklist, round 1, batch B: code blocks while typing**
  (2026-12-01; ED-08, ED-13, ED-17, ED-20, PERF-01):
  - **An unclosed fence takes the note's empty last line.** CommonMark runs an
    unclosed fence to the end of the note; when the note ends in a line
    break, the empty line after it is where the next code line is typed, so
    the parser makes it the block's last code line (not in a quote or list,
    whose fence that line isn't part of). The cursor there reveals the
    block, its box reaches it, `/` doesn't open the insert menu, and Enter
    and Tab are code's. That line has no character for a tag (§6.1 G14), so
    the view's own left margin, which no other line uses (every line has
    the body tag, whose margin is the text column), takes the code's inset
    while the note ends in a top-level unclosed fence, whether its last line
    is empty yet or not. Setting the view's margin re-lays out the whole
    note, so it changes only when such a fence opens or closes, never per
    keystroke (review I3: toggling it per keystroke cost 75 ms a key on a
    5,000-line note).
  - **A new code line has the code's inset on its own frame.** A closed
    block's code style runs through its last code line's line break, so an
    empty last code line (Enter at the end of the last line) is styled as
    code before GTK paints it.
  - **Revealed fences line up with the code** (`Style::CodeFence`: the
    code's inset on each fence line, nothing else). Not on a fence that
    shares its line with a list marker (`` - ```js ``): the inset would move
    the bullet.
  - **Tab in code is four spaces** (Ben). On a code line (not a fence) Tab
    puts four spaces at the cursor, over a selection on one line, or before
    each line of a selection over several; Shift+Tab takes up to four
    leading spaces, or one leading tab, off the cursor's or each selected
    line (taken even when there's nothing to take). One undo step each. A
    list-like line in code is code, not a list. In a list item or a quote
    both work after the container's prefix (the item's indentation, the
    `>` markers, up to the fence's column) and never touch it, so the block
    stays in its container. A selection whose ends are in different blocks
    isn't code's (GTK's Tab). A selection running onto the next line's start
    indents its one line. Fenced blocks only: an indented code block's
    indentation is what makes it code, so Tab there stays GTK's.
  - **A tab shows four columns wide** (Ben for code; controller for prose,
    to match): code's tab stops are four characters of the code font,
    measured again when the view's font, scale or the monospace font
    changes; prose uses GtkSourceView's tab width of 4 (it was 8, so a
    tab-indented line in an existing note now sits half as deep).
  - **Typed text takes its token's look on the keystroke's frame**
    (controller, PERF-01). An edit of fewer than four lines inside a
    highlighted block re-highlights those lines in the re-parse before the
    paint: the block's code from its first line down to the edited lines
    goes through the engine (so they have their context, at most 150
    lines and 16 K characters; 2.6 ms p95 measured at the end of a 149-line block in a release
    build), and only the edited lines' tokens change. The whole block's
    pass still follows after the pause.
  - **The insert menu never opens in code,** closed or unclosed, and one
    open closes if its line becomes code or front matter (not a table row:
    a `/` on the line after a table makes it one, and the menu stays, as
    before). "No matches" stays open while
    typing, as ED-13's entry above says.

**Decided while planning milestone 8 (2026-12-02):**
- **Narrow windows use separate pages, as drawn** (Ben, WIN-04, G1, G3):
  below 600 sp the split view collapses into a sidebar page and a note page
  (`AdwNavigationSplitView`); a floating sidebar (`AdwOverlaySplitView`) was
  offered and not chosen. The sidebar collapses on its own, and opening it
  never widens the window (Ben's milestone 3 feedback).
  - Picking a note (tree, switcher, search, tag filter, a link) shows the
    note page. The note header's back arrow shows the sidebar page; F9
    switches between the pages. A window opened narrow shows the note page
    when a note is open, else the sidebar page (controller).
  - Crossing the breakpoint keeps the wide choice: a sidebar hidden with F9
    while wide is hidden again when the window widens; the saved
    `sidebar-shown` is that wide choice (controller).
  - The properties summary row (below 500 sp, PROP-01) opens the full block
    in place when tapped, and stays open for that note until the window is
    wide again or another note opens (controller).
  - Drafting Task 1 (controller; approved by Ben, 2026-12-07):
    - "Wide again" for the summary row means 500 sp and wider. Going back
      below 500 sp folds it again. These open a folded block:
      - a find-in-note match in a property;
      - narrowing while a value is being edited (its editor stays in view).
    - The summary row's text (controller, fix round 1):
      - A date says its property name, then the date: "Due 14 Nov", with
        the key shown as its row shows it. G1 sets this; PROP-01's wording
        ("dates in the short format") doesn't mention the key, and the
        mockups set copy.
      - The year shows only when it isn't this year ("Due 14 Nov 2024").
      - A multi-line value folds to one line.
      - Values that are all empty make "N properties".
    - The narrow note page puts the breadcrumb in the header's middle, as
      G1 draws it, and keeps WIN-02's text: "Notes / Homelab" where it
      fits (G1 shows "Homelab"). The wide header is unchanged.
    - A narrow window has no sidebar toggle buttons (G3, G1). F9 still
      switches pages. Opening the search or the tag filter while narrow
      shows the sidebar page and leaves the saved wide choice alone.
    - Picking the note that is already open, Rename Note… or F2, New Note,
      find in note (Ctrl+F), and an Alt+Left or Alt+Right step all show the
      note page. A narrow
      window left with no note (the note trashed or closed) shows the
      sidebar page. Opening another note after a trash stays on the page
      that was showing.
    - The collapsed sidebar page uses libadwaita's own background, not
      G3's sidebar grey (platform convention). The back button is
      Adwaita's chevron, not G1's arrow.
    - The backlinks button stays a menu button. Below 500 sp it has no
      popover: it opens the sheet and shows as checked while the sheet is
      open, as G5 draws it.
    - The find bar's entry shrinks in a narrow window (28 characters at
      most). Hidden, it held the note page at 526 px, so the window could
      not go narrower than 798 px. A wide window keeps M6's 28-character
      entry, centred.
    - Focus in a narrow window (controller, fix round 1, C1). The note's
      editor never takes the focus while the note page is off screen.
      - Closing the search, the tag filter or the quick switcher with Esc
        (no note chosen) stays on the sidebar page. The focus stays where it
        was on that page, or goes to the file list.
      - Choosing a note still shows the note page and focuses its body.
      - Wide windows are unchanged.
    - The backlinks sheet takes the keyboard focus as it opens (its first
      row), and gives it back where it was when it closes.
    - Crossing 500 sp keeps the focus where it was (controller, last
      minors). libadwaita drops it as the breakpoint applies; the window gives
      it back once the widget is on screen again, unless something else has
      the focus by then.
      - (controller, final review) Each window keeps its own focus: the
        window that crossed, active or not.
      - (controller, final review) Burrow puts the focus in the note body
        only when the widget it gives back stays off screen. The one case is
        the properties summary row, which goes as the window widens past
        500 sp: the note's body takes the focus then. On a narrow window
        showing its sidebar page, the sidebar page's focus as above takes
        it instead. Never a hidden note's body.
      - (controller, final review) Otherwise the shown page's own focus
        stands. Narrowing past 600 sp shows the note page, and libadwaita
        moves the focus into it: to what last had the focus on that page
        (the body, if the note was being edited), or a header button.
        Burrow leaves it there. Typing from the tree was never going into
        the note.
- **Preferences apply at once** to every open window (controller, §12):
  - Editor Font chooses a family and a size; the size is the body size
    headings and code scale from (THEME-03's 12 pt is the default).
  - Location is read-only (with Show in Files); another folder is Open
    Folder as Vault….
  - A new Attachment Folder is for new attachments only: nothing is moved
    or rewritten.
  - Use Obsidian Property Types re-renders open notes' properties.
  - Spell Check off stops checking in every open editor and hides its
    language menu. Show Markdown Syntax is what new windows start with; it
    doesn't change open windows (Ctrl+M stays per window, Ben 2026-11-11).
  - **Drafting Preferences** (controller, Task 2; approved by Ben,
    2026-12-07):
    - Editor Font is an activatable row showing the font and a chevron, as
      F1 draws it, that opens GTK's font chooser (`GtkFontDialog`).
      `GtkFontDialogButton` draws a raised button labelled "Adwaita Sans
      Regular 12" instead. A chosen face (bold, italic) applies as well as
      the family and size. Known limit: with a Bold face, `**strong**`
      text looks the same as the body. The alternative is to apply only
      the family and size.
    - The editor font is the note's text only, tables included. The title
      field, the properties block and the rest of the UI keep the system
      font.
    - With Use System Font on, the insensitive Editor Font row shows the
      font that would apply when it is off: the one chosen, or the system
      font at 12 pt.
    - Attachment Folder must be in the vault and not hidden. Otherwise a
      toast says "The attachment folder must be in the vault" or "The
      attachment folder can’t be a hidden folder", and nothing changes.
      The same goes for a folder whose setting would start or end with
      a space ("The attachment folder’s name can’t start or end with a
      space"): the setting is read trimmed, so files would go to another
      folder. The vault's own folder is stored as Obsidian's `/`, and an
      empty setting (Obsidian's included) shows as `/`.
    - When `.obsidian/app.json` sets the attachment folder (ED-18), the row
      shows Obsidian's folder, is insensitive, and reads "Set in Obsidian’s
      settings".
    - Use Obsidian Property Types off reads and writes `.burrow/types.json`
      (PROP-03). With no file there, properties show their inferred types.
    - If saving `.burrow/settings.json` fails, a toast in the dialog says
      "Couldn’t save the vault settings" and the row goes back to what is
      saved.
    - The dialog is 660 × 700, as drawn. In narrow windows it is
      libadwaita's bottom sheet, with the page switcher at the bottom.
    - Preferences is an app action (`app.preferences`, Ctrl+,). With no
      vault open (the welcome window) it does nothing.
    - (controller, final review) There is one Preferences dialog, over the
      window it opened in. Ctrl+, again, in any window, brings that window
      forward with the dialog on it. The dialog doesn't move to the other
      window and no second one opens: bringing the existing window forward
      is how GNOME apps treat a single app-wide dialog, and it's simpler.
- **Keyboard Shortcuts** (controller, §14): `AdwShortcutsDialog` in sections
  General, Notes, Editing, Tables and Sidebar; a shortcut that works only in
  one place says where. A unit test fails if an accelerator the app sets is
  missing from the dialog.
  - (controller; approved by Ben, 2026-12-07) Built as `win.shortcuts` (a window action, so the
    dialog opens over the window that asked) with `<Control>question`. Titles
    are sentence case, as GNOME's own shortcut dialogs write them; a
    Tables entry ends "(inside tables)", a Sidebar entry "(sidebar only)",
    and the list-indent entries "(outside tables)". The table-key titles
    follow the B6 hints (Next cell, Previous cell, New row, New column; Esc
    is "Leave table"). A second unit test reads §14's table and fails if any
    key in it is missing from the dialog.
  - (controller, fix round) Correction of §14's table: ED-21's Ctrl+G and
    Ctrl+Shift+G (next and previous find match) are real shortcuts, so
    they now have a row (Editor) and a dialog entry under Editing. The
    §14 guard checks each key under its scope (tables, sidebar, other), so a
    key bound in two places needs both rows.
  - (controller, final review) Ctrl+? while the dialog is already shown
    over that window leaves that one; it never stacks a second.
- **Accessibility** (controller, ED-23): an AT-SPI audit under Xvfb is the
  automated gate (names, roles, keyboard reach on every screen); Ben's Orca
  pass on his desktop is on the exit checklist.
  - Drafting Task 4 (controller; approved by Ben, 2026-12-07):
    - The audit (`tools/xvfb/a11y-audit.sh`) opens 48 screens: the window
      wide, 480 and 360 sp wide, its popovers and menus, the dialogs, the
      sidebar's pages, find, both disk banners, a toast and the welcome
      window. A control fails if it has no accessible name or Tab can't
      reach it, and so does an image in the note without a name. Lists the
      arrow keys move in count as reached, and so do the editor's listed
      overlays and popovers (a task's checkbox, the insert menu, the
      callout picker, the link completion), which keep the focus in the
      text; any other control in the text fails. A screen that doesn't
      open its expected root, a crash, or a run that ends early fails.
    - An image's accessible name is its alt text (Markdown) or alias
      (embed), without the size hint; with none, its file name.
    - New accessible names, header-capitalised like tooltips: "Note Text"
      (the editor), "Note Title" (the title field) and "Task" (a task's
      checkbox, read with its state). A tree row is named by its name, and
      a folder row has the description "Folder"; the Tags heading is
      "Tags". Move To…'s filter entry reuses its placeholder ("Filter
      folders"), as the find bar's does, and each folder row is named by
      its label. The existing entry names in sentence case ("Note name",
      "Folder name") are left for the copy review (Task 5).
    - Ctrl+Tab and Ctrl+Shift+Tab leave the editor (GTK's keys): Tab
      indents and moves between table cells, so the editor must never take
      them. The audit checks a plain line, a list item and a table row.
    - Known limits, GTK's or libadwaita's own (the audit lists them, with
      the reason):
      - Every menu item (GTK's `GtkModelButton`, in the main menu, the
        context menus and libspelling's) has an empty accessible name over
        AT-SPI: its label has the presentation role, so the labelled-by
        relation names nothing. Whether Orca reads the item's label anyway
        (it often falls back to a menu item's text) is for Ben's Orca pass,
        which decides before any workaround. Burrow could name each item
        itself after the menu pops up (from the item's text); that is a GTK
        workaround (§6.1), offered and not built, and it could make Orca
        read an item twice if Orca already falls back.
      - The window's close button isn't a Tab stop (Ctrl+W closes).
        GtkSearchBar's close button (find) has no name (Esc closes).
        AdwShortcutsDialog's rows' list items have no name (the row
        content is named). An AdwDialog's own close button (Keyboard
        Shortcuts, Preferences) isn't a Tab stop (Esc).
        AdwComboRow's selected-item display has no name (the combo box is
        named).
    - **The editor's accessible text (ED-23's open question).** GTK 4.24
      leaves invisible text out of the text it gives a screen reader, so
      no hidden marker is read. But its offsets don't agree: the character
      count and whole text are the shown text only (383 characters for
      the sample note's 614), while the caret offset and every offset a
      screen reader passes back are buffer offsets, hidden text included.
      Reading by line works (each line's content is right, hidden-only
      lines are empty). Reading the word or character at the caret
      doesn't: it is taken from the wrong place, shifted by the hidden
      text before it (the probe: after "Fedora", the character read was
      "r", the word "Server**"). `get_text(0, count)` stops short (255 of
      383). What the text doesn't carry: table cells (the table is a
      widget of labels in it), a task's state (only on its checkbox, now
      named "Task"), and images (an image's source is hidden; the image is
      a separate accessible object, named from its alt text or file name,
      that a screen reader meets in flat review but not in line reading).
      On the line being edited the markers show, so they are read there,
      by design (ED-03's reveal). With Show Markdown Syntax (nothing
      hidden) every offset agrees, and the Markdown is read as written.
      No clean fix in Burrow; options for Ben:
      1. Keep it for v1 as a known limit, report it to GTK, and say in the
         help that Preferences → Show Markdown Syntax gives a screen reader
         consistent text in every new window (markers included); Ctrl+M
         does it for one window only (Ben, 2026-11-11).
      2. Burrow implements GTK's `GtkAccessibleText` on its text view:
         the shown text, with one offset space mapped to and from the
         buffer (cached per edit, computed only when a screen reader
         asks), and table cells and task states written into it. Several
         days, and a risk to text fidelity; no cost without a screen
         reader.
      Ben (2026-12-07): option 1 for v1, option 2 later. His Orca pass (exit
      checklist) will show how much it matters.
- **Copy review** (controller, §15; approved by Ben, 2026-12-07):
  - Apostrophes are typographic (’) in every user-visible string, like the
    quotes (“ ”) and ellipses (…); GNOME's HIG uses the Unicode characters.
    The test over `po/burrow.pot` forbids `'`, `"` and `...` in a msgid,
    except for a list of msgids that are code or file syntax shown
    literally (empty today).
  - Casing: a mockup wins where it draws a string. Elsewhere header case
    for button labels, menu items, window, dialog and status-page titles,
    preference row titles, icon-button tooltips and accessible names that
    name a control; sentence case for body text, messages, toasts, banners,
    descriptions, subtitles, placeholders, key-hint labels and full-sentence
    tooltips. Keyboard Shortcuts row titles stay sentence case (Task 3).
    Strings Ben already approved keep their wording: only punctuation and
    casing changed, so no message changed meaning.
  - The accessible names Task 4 left for this review: "Note Name" (the
    quick switcher's entry), "Folder Name" (the folder popover's entry),
    "Link Suggestions" and "Search Results" (lists), and "Property Name"
    (the rename popover's entry, which has no placeholder). The names that
    are also a visible placeholder keep sentence case, as placeholders do:
    "Search notes", "Filter folders", and "Property name" in the add
    popover. "Move To…" stays as
    D1 and D2 draw it.
  - `po/POTFILES` lists every source file that calls gettext; a test
    fails if one is missing (`dev/a11y.rs` was).

**Decided while planning milestone 9 (2026-12-08):**
- **Flatpak only** (Ben, VLT-09, §3): x86_64 and arm64. No AppImage, no
  distro packages in v1.
- **Published to the shared Flatpak repository** at flatpak.benpaulsen.tech,
  beside Punchcard (Ben). The first release is v0.1.0.
- **An interim icon, plus a symbolic variant** (Ben): the shipped app icon
  is the existing one, and `tech.benpaulsen.Burrow-symbolic.svg` is a
  single-colour silhouette of it.
- **No `MimeType=` in the desktop file** (plan ruling): Burrow opens
  vaults, not single files, so "Open With Burrow" on a `.md` file would have
  nothing sensible to do (§4).
- **Burrow never writes `benpaulsen.flatpakrepo`** (plan ruling): that file
  belongs to Punchcard's workflow; Burrow uploads only `burrow.flatpakref`.
- **Publishing guards against an overlapping publish** (plan ruling). The
  bucket is shared with Punchcard, so `upload-repo.sh` has three
  protections: (1) it refuses to run if the bucket's `repo/summary` changed
  after it was downloaded, checking before the content upload and again
  before the summary and refs are replaced; (2) it deletes only keys that
  were in the downloaded snapshot; (3) the snapshot is taken after pruning
  objects no ref reaches, so another publish's in-flight objects, which a
  download can catch, are never counted as ours. The worst case left is a
  concurrent publish rolling the other app's ref back to its previous
  commit; the repository is not left naming a missing object. **Open
  follow-up for Ben:** Punchcard's own upload has no such guard yet, so a
  Burrow publish overlapping a Punchcard publish is safe for Punchcard only
  once Punchcard gets the same guard.
- **Claude never launches the Flatpak, and CI doesn't** (plan ruling):
  automated checks inspect the build's files and libraries; Ben launches it
  on his checklist.
- **Desktop and metainfo strings aren't translated in v1**: they are not in
  the pot, and `po/LINGUAS` is empty. `make install` installs a `.mo` for
  each code `LINGUAS` lists, so adding a language needs no packaging change.

**Decided for the rectification sweep (R1, 2026-12-13):**
- **The dev harness is a default Cargo feature, `dev`.** Release and Flatpak
  builds (`make build`) leave it out; tests, the Xvfb scripts and CI fidelity
  build with it. Every `BURROW_*` variable except `BURROW_LOCALEDIR` exists
  only in dev builds.
- **Dotted wikilinks.** An unresolved target whose last dot is followed by
  1–5 letters or digits, at least one a letter, is a file name with an
  extension, so `[[2026.Q1]]` and `[[Mr.Smith]]` get "Couldn't find" and
  create nothing. Kept on purpose (Ben, 2026-12-13).

**Decided for the rectification sweep (R3, 2026-12-15):**
- **One list marker rule.** Note titles and tag and search snippets treat a
  line as a list or task item exactly when the editor renders it as one
  (CommonMark: 1–9 digits, a space or tab after the marker), so an over-long
  number or a bare `[ ]` is plain text everywhere (Ben, 2026-12-15).
- **Property name length.** Property names over 1,024 characters are refused
  in the popover with a message, matching the editor's rule ("A property name
  can be at most 1,024 characters", PROP-01; Ben, 2026-12-17, who confirmed
  the message).
- **One percent-decoder.** A link or image path with an invalid %-sequence is
  used as written, so a file literally named `%FF.png` still matches and
  captions show what was typed (Ben, 2026-12-16).
- **One name comparison.** Note and folder names, links and tags compare
  case-insensitively and accent-normalised (NFC), so two names that look the
  same clash, and a tag's two spellings are one tag. Existing notes that
  already clash are left alone (Ben, 2026-12-16).
- **No tags inside HTML.** `#word` inside an HTML tag, an HTML comment or an
  HTML block is not a tag, as links there are not links. Text between inline
  tags (e.g. `<b>#x</b>`) still is a tag, as links there are links
  (Ben, 2026-12-13).
- **Tag chips follow the index.** Each chip is a tag name the index reads, and
  a name written twice shows twice; adding or removing a chip changes only
  the list item it touches (Ben, 2026-12-16).
- **One front-matter reader.** For the tag and alias index, a duplicated
  `tags` or `aliases` key reads as its last occurrence, as before. The
  properties block still shows every occurrence read-only (Ben, 2026-12-14).
- **Unreadable front matter adds nothing to the index.** Front matter Burrow
  can't read as properties (a flow-map document, a `...` end, a tab before a
  value) adds no tags or aliases to the index either, so the two always agree
  (Ben, 2026-12-17).
- **The last word is checked.** A misspelling at the very end of a note is
  underlined even with no final line break (Ben, 2026-12-17).
- **Words with an apostrophe are checked whole.** "doesn't" and "should've"
  are one word each, with a straight apostrophe as with a curly one; a
  misspelled one is underlined whole (Ben, 2026-12-23).
- **Front matter can't blow up.** YAML aliases in front matter are shared,
  not copied; a note whose tag and alias text expands past 1 MiB adds no tags
  or aliases to the index, as notes past the old reader's alias limit already
  did (Ben, 2026-12-17).
- **Table cells trim only spaces and tabs.** The table grid trims only spaces
  and tabs at a cell's edges, like table editing, so a non-breaking or
  ideographic space there stays (controller, 2026-12-16).
- **Spell check skips only embeds.** Spell check skips only what renders as
  an embed, so an escaped or malformed `![[…]]` shown as text is checked like
  text (controller, 2026-12-17).
- **Digit-only tags are refused.** A tag made only of digits is refused when
  typed, with "A tag needs at least one letter", since the tag index never
  lists such tags (Ben, 2026-12-17).

**Decided for the rectification sweep (R4, 2026-12-17):**
- **A note with a NUL byte is treated like invalid UTF-8 everywhere.** The
  index and search know it by title only: its links don't count as
  backlinks and don't move with renames, and its text isn't searched. This
  follows FILE-01, and the link rewrite already skipped such notes
  (Ben, 2026-12-17).
- **A search that can't read the vault says so.** If reading the notes for
  search fails, search and the tag filter show a status page in C4's layout,
  "Search Unavailable" / "Burrow couldn’t read the notes for search.", not
  "No Results". The next question starts one new read, as a move starts one
  new index build after a failed build; if that fails too, the page stays
  until the vault is read again (a rescan) (NAV-05, NAV-06; Ben,
  2026-12-17).
- **Search, backlinks and the tag filter show snippets one way:** the
  line's visible text, as the editor shows it with no element active, cut
  to about 120 characters around the first highlight. Every marker the
  editor hides is hidden, so backlinks now also hide bold and code markers,
  and search now also hides single `*` and `_`; the tag filter still leaves
  its tags out of the line (Ben, 2026-12-17). One core routine
  (`burrow_core::snippet`) builds them from the parser's model, and the app
  shows what it is given. In detail:
  - **Some snippets now show more than before** (decided while building
    R4, as a reading of Ben's rule; Ben confirmed it on 2026-12-21). Taking
    "as the editor shows it" literally, what the editor shows as text stays
    in the snippet, where search, backlinks and the tag filter used to strip it:
    an ordered list's number (`12. restic init`), a note embed
    (`![[Note]]`, so a backlink from one now reads `![[Note]]`), an image
    or embed in the middle of a line (`![alt](p.png)`), a block reference
    (`[[A#^blk]]`), and a code block's lines as written (`**` and all).
    Escaped markers stay too. A code fence and a setext underline show
    nothing.
  - Lines the editor draws as something else (an image on its own line, a
    rule, a table row, a callout's header, front matter) show as search
    showed them before: an image as its alt text, a table row with its
    pipes, a callout's header with its `[!type]`, a front-matter line with
    its key.
  - A search match keeps the markers inside it, so no highlight loses text.
    A backlink's link shows as the editor shows it, the highlight on what
    is left.
  - Snippets are built when a row shows them: search and the index keep a
    window of the line (a few hundred bytes either side of the first
    highlight) with what is hidden in it. In the rare line where hidden
    markers or runs of whitespace fill most of that window, the snippet
    shows less around the highlight than the whole line would.
  - Runs of whitespace become one space. The cut puts the highlight first,
    a third of the room left before it, with "…" at each cut. With no
    highlight (the tag filter) the cut centres on the first tag left out
    of the line in the same way: the tag's place first, then a third of the
    room before it. A line cut from its start was R4's first reading; Ben
    chose this on 2026-12-21.

**Decided for the rectification sweep (R5, 2026-12-21):**
- **Show in Files fails the same way everywhere.** The vault switcher's
  and Preferences' Show in Files (the app-level action) used to only log a
  failure. They now say "Couldn’t open Files" in a toast, the same words as
  the sidebar menus' Show in Files, on the window the action came from
  (over Preferences, in its own toast, since that dialog covers the
  window's). A dismissed portal dialog stays silent in all of them. The
  welcome window has no Show in Files, so it has nothing to say. Ben
  decided this for the vault switcher on 2026-12-21; extending it to
  Preferences was decided while building R5, as part of "the same way
  everywhere". Ben confirmed it on 2026-12-22.

**Decided for the rectification sweep (R6, 2026-12-22):**
- **Up and Down wrap in every list** (ED-13, ED-15, ED-16, NAV-04; Ben,
  2026-12-22): wikilink completion, the Insert menu, the Callout Type
  picker, the property link entry, the property and Add property
  suggestions, the quick switcher and Move To…. Down on the last row goes to
  the first and Up on the first to the last. With nothing selected, Down
  selects the first row and Up the last; property suggestions still start
  with nothing selected. This replaces "Up from the top clears the
  selection" for property suggestions, and the quick switcher's and Move
  To…'s stop at either end. Spell suggestions are GTK's menu, so its keys
  are GTK's.
- **Every Enter key does what Enter does** (a defect fix, not a decision;
  ED-16, PROP-04). Return, the keypad's Enter and ISO_Enter act alike in
  every handler, and the keypad's arrows are arrows in every handler Burrow
  reads keys in. Move To…'s list moves with its search entry's own GTK key
  bindings, so there the keypad arrows do what GTK does.
- **Typing `]` steps over only the `]]` Burrow inserted** (ED-16, PROP-04;
  Ben, 2026-12-22): the editor's rule, now in the property link entry too.
  There `]` used to step over any `]]` that ended the link. A `]` typed
  before brackets the user wrote is inserted, and so is one after Esc, a
  choice that failed, `|` or focus leaving the entry ended the list. The
  editor and the entry share one wikilink controller.
- **A text property's edit is refused when its value changed meanwhile.**
  A text field that kept typed text across a change to the note on disk
  used to overwrite the newer value when it committed. It is now refused as
  a list edit is, with "This property has changed, so the edit wasn’t
  made", and the field shows the newer value (PROP-03; Ben, 2026-12-22). A
  checkbox and a date pick are one click, so they have no typed text to go
  stale and are not checked; the Date & Time picker's typed time isn't
  checked either. Decided while building R6, awaiting Ben's confirmation:
  Enter after any refused edit, not only a stale one, shows the newer value
  when the note's value changed meanwhile.

## 21. Revision history

- **Rev 1** (2026-11-08): first complete draft.
- **Rev 2** (2026-11-08): an independent review found seven critical issues
  (shared buffers across windows; interactive overlays; non-UTF-8 files;
  table re-alignment against FILE-03; pasted image paths; Enter on links;
  auto-titling named notes) and about twenty gaps. All are resolved above.
  The main changes:
  - WIN-01: one window per note
  - ED-24: the note header outside the text view
  - FILE-01, FILE-04 and VLT-08: encoding, saves and conflicts
  - ED-03: the reveal-scope table
  - ED-05: front-matter protection
  - NOTE-03 to NOTE-07 and LINK-06: titles, rename, move and delete details
  - §6.2: measurable performance targets
  - G2: the audit list
  - §14: the shortcut scopes and the binding audit.
- **Rev 3** (2026-11-08): decisions after milestone 1 (§20), ED-11 consecutive
  images, LINK-04 table-cell tags.
- **Rev 4** (2026-11-08): decisions while planning milestone 2 (§20): line
  width, raw-mode widgets, revealed table colour, large-note typing.
- **Rev 5** (2026-12-13): §20 decisions from milestones 2–9 and the
  rectification sweep.
