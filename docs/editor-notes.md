# Editor notes

Findings from building the live editor (milestone 2). The spec's §6.1 lists
the GTK constraints found so far (G1–G10). This file records what came out
of milestone 2: the §14 key-binding audit, the G2 audit, and GTK behaviours
measured under Xvfb.

## Key-binding audit (spec §14)

`burrow --bindings FILE` prints every shortcut GtkTextView and GtkSourceView
install on the editor view (run it with `tools/xvfb/run.sh --bindings
target/fixtures/r1.md`). The full list, 132 bindings from GTK 4.24.1 and
GtkSourceView 5.22.0, is at the end of this file. Against Burrow's shortcuts:

| Burrow shortcut (§14) | Built-in binding on the view | Resolution | Milestone |
|---|---|---|---|
| Ctrl+/ (insert menu) | `select-all` (also Ctrl+KP_Divide) | Overridden in the capture phase, first among the editor's keys (`editor/insert_menu.rs`): Ctrl+/ and Ctrl+KP_Divide (with or without Shift, for layouts where `/` is shifted) are always taken, opening the menu or, where no block can go, ringing the bell, so `select-all` never runs; Ctrl+A still selects all. Insert… in the main menu shows Ctrl+/ but isn't an accelerator, so Ctrl+/ in an entry still selects all. Fidelity check "after Ctrl+/, Esc closes the menu …" | 7 |
| `/` on a blank line (insert menu, ED-13) | none (the view types it) | Capture phase, only when the typed character is `/`: never taken, so the `/` is typed as usual; on a blank line outside code, a table and the front matter the menu opens under it | 7 |
| Up, Down, Enter, Esc while the insert menu shows (ED-13) | arrows move the cursor; Enter commits a line break | Capture phase, first among the editor's keys (after the link popup's), only while the menu shows. After a `/`, other keys go on and edit the `/query`; opened from Ctrl+/ or Insert…, any other key closes it and goes on; modifier keys leave it open. With "No matches" Enter closes it and goes on | 7 |
| Ctrl+Shift+X (strikethrough) | GtkSourceView `change-number` (−1) | Overridden in the capture phase (`editor/writing.rs`); always taken, even when it changes nothing, so `change-number` never runs. Fidelity check "Ctrl+Shift+X never reaches GtkSourceView's change-number" | 7 |
| Alt+Left / Alt+Right (back / forward, NAV-07) | GtkSourceView `move-words` (−1 / +1) | The view handles the key before a window shortcut sees it. Claim Alt+Left/Right in a capture-phase controller on the window | 3 |
| Ctrl+Enter (toggle task) | none | Handled by the editor in the capture phase (Task 14) | 2 |
| Ctrl+Enter on a callout's first line (Callout Type picker, ED-15, ED-23) | none | Capture phase (`editor/callout.rs`), after the task toggle: taken only on a callout's first line, so Ctrl+Enter elsewhere is still ignored (§20) | 7 |
| Up, Down, Enter, Esc while the Callout Type picker is open (ED-15) | arrows move the cursor; Enter commits a line break | Capture phase, first among the editor's keys (after the link popup's), only while the picker is open. Any other key closes it and goes on unchanged; modifier keys leave it open | 7 |
| Tab / Shift+Tab (tables, list indent) | Tab inserts a tab; Shift+Tab is GtkSourceView's unindent; Ctrl+Tab and Ctrl+Shift+Tab move focus | Capture phase (`editor/writing.rs`): taken on a table's line (ED-14, `editor/tables.rs`: next and previous cell; Shift+Tab in the first cell is taken and does nothing) and on a list item's line (ED-17), so Tab elsewhere still inserts a tab, Shift+Tab still unindents, and Ctrl+Tab and Ctrl+Shift+Tab still move focus (§20) | 7 |
| Enter, Ctrl+Shift+Enter, Esc in a table (ED-14) | Enter commits a line break; Ctrl+Shift+Enter and Esc: none on the view | Capture phase, on a table's line only (`editor/tables.rs`): Enter moves down a row (or adds one), Ctrl+Shift+Enter adds a column, Esc leaves the table. Shift+Enter and Ctrl+Enter there go on as before. The link popup takes Enter and Esc first while it is open (ED-16) | 7 |
| Enter, Shift+Enter (list and quote continuation) | none (the view commits a line break) | Capture phase: Enter on a list item or quote line only (ED-17, §20); Shift+Enter is always a plain line break | 7 |
| Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K, Ctrl+M, Ctrl+F, Ctrl+N, Ctrl+O, Ctrl+Shift+B, Ctrl+Shift+F, Ctrl+Shift+H, Alt+Enter, F2, F9 | none | No clash (rechecked in milestone 7: no window accelerator uses Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K or Ctrl+Shift+H either) | — |
| Ctrl+G / Ctrl+Shift+G (find next / previous, ED-21) | none on the view; every `GtkSearchEntry`'s own `next-match` / `previous-match` (the find bar's, and Move To…'s folder list steps with them) | A bubble-phase `GtkShortcutController` on the window, as F2: a focused search entry handles them first (§6.1 G16) | 6 |
| Ctrl+F (find in note) while a dialog is open (quick switcher, Move To…, Unsaved Changes) | none | The window ignores `win.find`, `win.find-next` and `win.find-previous` while a dialog shows | 6 |
| Ctrl+Z, Ctrl+Shift+Z | `text.undo`, `text.redo` (also Ctrl+Y) | The same meaning; keep them | — |

Built-in bindings to keep, but know about:
- **Alt+Up / Alt+Down** (`move-lines`) moves the current line, editing the
  text. **Kept, deliberate** (Ben's decision): it's an ordinary undoable
  edit, and it's a useful notes-editing shortcut.
- **Ctrl+Shift+A** (`change-number` +1, and `select-all` false) and
  **Ctrl+%** (matching bracket) are GtkSourceView extras; no clash.
- **Ctrl+Space** (`show-completion`) does nothing, because no completion
  providers are registered. Burrow's own autocomplete is a `GtkPopover`
  (ED-16).
- **Ctrl+. and Ctrl+;** open the emoji chooser. **Shift+F10** and **Menu**
  open the context menu.
- **F7** toggles caret browsing (only matters if the view is made
  read-only).

## G2 audit

`gtk_text_view_get_iter_at_location` aborts on lines with invisible text
(spec §6.1 G2). Status of each feature on the spec's list:

| Feature | Status | How it was checked |
|---|---|---|
| GtkSourceView `snapshot_layer` | Not chained up to (`LiveView`) | Code review; the spike's crash |
| Context menu (right-click, Shift+F10) | **Safe:** opens on a line with hidden markers, no abort, no GTK warning | `drive.sh` with `rclick` on the `==highlighted==` line (r1.md), root screenshot `g2-menu` (milestone 2) |
| Emoji chooser (Ctrl+.) | **Safe:** opens beside the cursor | `drive.sh`, same line, root screenshot `g2-emoji` |
| Completion (Ctrl+Space) | Inert (no providers); process survived | Binding list; `drive.sh`; Burrow uses its own popovers |
| Clicks in text, drag selection | Safe (the spike), and with ED-04's deferral | Spike, `drive.sh` |
| Hover providers, gutters, space drawing | Not used | Never enabled |
| Insert menu (ED-13) | **Burrow's own** `GtkPopover`, pointed at the `/` or the cursor with `cursor_locations` (`LiveView::pos_rect`, G1); its rows take their own clicks, and nothing maps a point to a text position | Fidelity checks "`/` at the start of an empty line opens B5's menu …" and "a click on Divider …" (milestone 7) |
| Callout icon clicks (ED-15) | **Burrow's own:** `LiveView::callout_icon_at` compares the pointer with the drawn icons' rectangles (from `cursor_locations` of each title's start), so a click on the hidden `> [!type]` before the title never reaches a GTK position look-up; the press is claimed before the text view sees it | Fidelity checks "a click on a callout's icon reopens the picker …" and "a press beside a callout's icon … isn't the icon's" (milestone 7) |
| `GtkSourceSearchContext` | **Not used** since 2026-11-27 (find matches with Burrow's matcher, §20). **Safe** (2026-11-26): it walks buffer iterators only; the view's search hooks use `gtk_text_view_get_line_at_y` | Source read and Xvfb run, below (milestone 6, ED-21) |
| libspelling menu and word-at-pointer | **Safe** (2026-11-28): libspelling 0.4.11 calls no `gtk_text_view_*` function; it corrects the word at the cursor. Its sample moves the cursor to a right-click with `get_iter_at_location`; Burrow uses its own hit-test (`LiveView::iter_at_point`) | Source read and Xvfb runs, below (milestone 7, ED-22) |
| Drop positions (drag and drop) | **Files: Burrow's own** (ED-18, 2026-11-28): a capture-phase `GtkDropTarget` for `GdkFileList` maps the point with `LiveView::pos_at` (`line_at_y`, then `cursor_locations` per character), so a file drop never reaches GTK's target. **Text: safe while G11 holds**: GtkTextView's own `G_TYPE_STRING` drop target and its drop-scroll timeout map the pointer with `gtk_text_layout_get_iter_at_pixel`, the click path | Source read and fidelity checks, below (milestone 7) |
| GtkSourceView's colour drop (`gtk_source_view_rgba_drop`) | **Removed** (2026-11-26): it maps the drop point with `get_iter_at_location`. `LiveView::new` removes the view's `GdkRGBA` drop target | Source read (`gtksourceview.c:1578`, `4733`); fidelity check "the view has no colour drop target (G2)" (milestone 6) |

Probe run, in the container (`tools/xvfb/drive.sh g2 "rclick 300,366; wait 1;
shot g2-menu; key Escape; click 300,366; key shift+F10; wait 1; key Escape;
key ctrl+period; wait 1; shot g2-emoji; key Escape; key ctrl+space; wait 1"
--dev-open target/fixtures/r1.md`): the process survived every probe
(`drive.sh` printed `shots/g2.png`, not `CRASHED`). Filtering the log with
`grep -iE 'gtk-(warning|critical)|off the end' shots/g2.log` matched one
line, which is not from the editor: `xdg-desktop-portal-gtk-WARNING: error:
Could not connect: No such file or directory`, the container's missing
portal backend. The screenshots show the context menu (Cut, Copy, Paste,
Delete, Undo, Redo, Select All, Insert Emoji, Change Case) and the emoji
chooser with the cursor inside `==highlighted==`.

## Drop audit (ED-18, 2026-11-28)

**Source (GTK 4.24, `gtktextview.c`).**
- `gtk_text_view_init` adds one drop target, `gtk_drop_target_new
  (G_TYPE_STRING, COPY | MOVE)`: dragged text. Its `enter` and `motion`
  handler (`gtk_text_view_drag_motion`) converts the point to buffer
  coordinates and calls `gtk_text_layout_get_iter_at_pixel` to move its
  `dnd_mark`; `drop` inserts at that mark. A `GtkDropControllerMotion`
  (`gtk_text_view_drop_scroll_motion`) starts a 100 ms timeout,
  `gtk_text_view_drop_motion_scroll_timeout`, which calls the same function
  for any drag over the view, files included, to scroll near the edges.
- `gtk_text_layout_get_iter_at_pixel` is what `get_iter_at_location` calls:
  it ends in `gtk_text_layout_get_iter_at_position`, so it is safe exactly
  while G11 holds (no bottom margin on a line with hidden text), like a
  click or a drag selection. The fidelity runner's pointer sweep maps every
  pixel of the visible lines through it in every reveal state, so these two
  are covered by the same check. They stay: dragging text within a note
  is worth keeping.
- File drops are Burrow's: `editor/attach.rs` adds a `GtkDropTarget` for
  `GdkFileList` in the **capture** phase. Its `accept` handler keeps GTK's
  format and action check (`takes_drop`): overriding `accept` replaces it, and
  without it this target took dragged text too and dropped nothing. So a
  drag offering `text/uri-list` (files, or a browser's link) is Burrow's, and
  dragged text goes on to the text view's bubble-phase string target. It maps
  the point with
  `LiveView::pos_at`: `gtk_text_view_get_line_at_y` (no x position) picks
  the line, and `get_cursor_locations` of each visible character and the
  line's end picks the column (§6.1 G1). Places inside hidden text don't
  count, so a drop never lands in hidden syntax.

**Run.** The fidelity checks (`tools/xvfb/run.sh --fidelity
target/fixtures/r1.md`) assert the file drop target is in the capture phase
and refuses `text/plain` while taking `text/uri-list`, that a point two
characters into a plain line maps to that character, that a point over a
heading's or a highlight's hidden markers maps to a visible place, and
emit drops, pastes of image data and of file URIs, and a failed drop
(`dev/attach.rs`). The process survived; every check passed.

## `GtkSourceSearchContext` audit (ED-21, 2026-11-26)

**Update (2026-11-27): find in note no longer uses `GtkSourceSearchContext`.**
Ben ruled that it matches as the vault search does (spec §20, ED-21), so it
uses Burrow's own matcher (`burrow_core::search`) on the buffer's text and
draws with the match layer. The audit below stays true and is kept for
reference; the fidelity check `find_g2_audit` still exercises the context
and checks that the view has no colour drop target.

Find in note (ED-21) uses `GtkSourceSearchContext`. G2 says to audit it
for paths to `gtk_text_view_get_iter_at_location` and
`gtk_text_layout_get_iter_at_position` first.

**Source (GtkSourceView 5.22.0, `gtksourcesearchcontext.c`, 3,902 lines).**
- The file includes no view or layout header and calls no `gtk_text_view_*`
  function. Finding, scanning and stepping go through
  `gtk_text_iter_forward_search` and `gtk_text_iter_backward_search`, tag
  toggles on its own "found" tag, and `GtkSourceRegion`, all on buffer
  iterators.
- Its scan runs in a `g_idle_add` (default idle priority), 100 lines per
  batch, and notifies `occurrences-count` when the whole buffer is done.
- The view's part (`gtksourceview.c`) is `search_start_cb` and
  `gtk_source_view_ensure_redrawn_rect_is_highlighted`. Both find the
  visible lines with `gtk_text_view_get_line_at_y`, which walks line heights
  and never maps a point to a character. The second returns at once unless
  syntax or search highlighting is on, and runs from `size_allocate` and
  from `snapshot_layer` (which `LiveView` doesn't chain up to anyway).
- Elsewhere in GtkSourceView, `gtk_text_view_get_iter_at_location` is
  called by features Burrow doesn't use or reach:
  - `gtksourcemap.c`, `gtksourceannotations.c`, `gtksourcehover.c`,
    `gtksourcegutter.c` and `gtksourcegutterrenderermarks.c`,
    `gtksourcespacedrawer.c`, and `vim/` (the map, annotations, hover
    providers, gutters, space drawing and Vim emulation): never enabled.
  - `gtksourceview.c:2746`, the background grid pattern: drawn from
    `snapshot_layer`, which `LiveView` doesn't chain up to.
  - `gtksourceview.c:4733`, `gtk_source_view_rgba_drop`: **live** until
    this milestone. The view adds a `GdkRGBA` `GtkDropTarget` in its init
    (`gtksourceview.c:1578`), so a colour dropped from a colour picker onto
    a note was mapped through it, a G2 path over hidden text. `LiveView::new`
    now removes that drop target (§6.1 G2), and a fidelity check asserts
    the view has none while a stock `GtkSourceView` does.

**Two settings matter.**
- `visible-only` defaults to **true** (since 5.12): invisible text isn't
  searched, so a hidden wikilink target or front-matter value is never
  found, and what is found would depend on where the cursor is (ED-03).
  Burrow sets it false.
- `highlight` defaults to true. With no style scheme (the editor has none,
  THEME-01) and no match style, the context warns "No match style defined
  nor 'search-match' style available". Burrow builds the context with
  `highlight` false (a construct property, so the warning never fires) and
  draws the matches itself (`LiveView::set_matches`).

**Run.** The fidelity check `find_g2_audit` (`tools/xvfb/run.sh --fidelity
target/fixtures/r1.md`) builds a context on r1.md with the Adwaita
scheme's `search-match` style and:
- searches `**`, `[[`, `network notes`, `status`, `e` and `---`, with
  highlighting on and off and `visible-only` on and off in turn;
- selects and scrolls to every match, forwards then backwards;
- sweeps every pixel of the visible lines through `iter_at_location`
  with the context's tag applied (five cursor states) and checks G11.

Result: the process survived, `PASS G2 audit: the search context finds and
steps over hidden text`, and its log has no GTK critical or warning from
the search. The log's only warning, `gdk_frame_timings_submitted() called on
submitted frame`, appears among the completion checks, which run before
the find checks; it isn't confirmed to come from them.

**Intermittent, not settled:** stepping through matches into a callout or
a code block (r1, "restic" or "jellyfin") logged `Trying to snapshot
GtkGizmo … without a current allocation` in about 2 runs of 8, half a
second after a step. It is the warning Ben saw in milestone 2 without find
(m2 checklist fixes, item 3, not reproduced then): find adds no widget, so
it looks like a reveal and a scroll in the same frame. To catch the widget,
run the app under `gdb --args` inside the container with
`G_DEBUG=fatal-warnings` (attaching to a running process isn't permitted
there) and step those matches.

## libspelling audit (ED-22, 2026-11-28)

Spell check (ED-22) uses libspelling's `SpellingTextBufferAdapter`. G2 says
to audit its suggestion menu and word-at-pointer code first.

**Source (libspelling 0.4.11, `lib/`).**
- No file in `lib/` calls a `gtk_text_view_*` function or includes a view
  or layout header. The adapter, the engine (`spelling-engine.c`), the job
  (`spelling-job.c`, run on a worker thread with `g_task_run_in_thread`)
  and the cursor helpers work on buffer offsets and iterators, the
  `no-spell-check` tag's toggles and a `GtkBitset`.
- The menu (`spelling-menu.c`) is a `GMenuModel`: a suggestions section
  (`spelling.correct`), Add to Dictionary, Ignore, Check Spelling
  (`spelling.enabled`) and a Languages submenu (`spelling.language`). The
  app puts it in the view with `gtk_text_view_set_extra_menu` and inserts
  the adapter as the `spelling` action group.
- **Word at pointer:** there is none. Suggestions are for the word at the
  *insert mark* (`remember_word_under_cursor`, after a cursor move or
  `spelling_text_buffer_adapter_update_corrections`). The library's own
  sample (`test/test-spelling.c`) moves the cursor on a right-click with
  `gtk_text_view_get_iter_at_location`, the aborting API.
- GTK 4.24's own right-click (`gtk_text_view_click_gesture_pressed`,
  `gtk_text_view_do_popup`) doesn't move the cursor or map the point to a
  position: it only places the popover at the pointer.

**What Burrow does.** A capture-phase right-click (button 3, one press,
spell check on, no selection) moves the cursor with
`LiveView::iter_at_point` and calls `update_corrections` before GTK opens
the menu. `iter_at_point` finds the line with `gtk_text_view_get_line_at_y`,
steps by display lines with `forward_display_line` and
`forward_display_line_end`, and compares the cursor locations
(`get_cursor_locations`, G1) of that display line's characters with the
pointer, skipping hidden ones: the last shown character starting at or left
of the pointer, else the display line's first. With none, the cursor stays
and no suggestions are looked up. A read-only note keeps its cursor. In GTK 4.24 these end in
`gtk_text_layout_get_line_at_y`, `gtk_text_layout_move_iter_to_next_line`,
`gtk_text_layout_move_iter_to_line_end` and
`gtk_text_layout_get_cursor_locations`, which map byte indexes to
positions (`pango_layout_get_cursor_pos`), never a point to an index.

**Runs (Xvfb).**
- `tools/xvfb/run.sh --fidelity target/fixtures/r1.md`: the spell check
  checks sweep `iter_at_point` over every 7 px by 2 px of the visible
  lines in five states (cursor at the start, on a heading, in a table, in
  a callout, raw mode): it never returns a hidden character. The whole
  right-click path (cursor move and suggestions) runs every 60 px along
  each visible line in the same states. Every hidden letter and digit has
  the no-spell-check tag. All pass; no GTK warning or critical from them.
- `drive.sh g2spell` on r1.md: real right-clicks on the hidden-marker line
  (`**bold**`, `~~struck~~`, `==highlighted==`, inline code), the link
  line, tags, list bullets, tasks, the quote, a callout title and body,
  the heading line and the note header's title, each followed by Escape;
  `drive.sh g2table2` (scrolled to line 40): the table's cells and border,
  the code block and its language label, the image placeholders, the rule,
  a link and wrapped prose lines. The process survived every one, and
  `grep -iE 'gtk-(warning|critical)|critical|off the end'` matched only the
  container's missing portal backend.

**libspelling behaviours to know.**
- **A word at the end of a checked run isn't checked.** The job's word
  scan (`find_word_end`) stops one character before each fragment's end,
  so a word that ends exactly there is never checked, yet the job clears
  its tag from the whole fragment and marks it checked.
  - Where a skipped range starts: Burrow leaves the punctuation a skipped
    range starts with unskipped (`Inner::spell_skip`), so each run ends in
    a non-letter (`**wrod**` with the `**` skipped).
  - Every partial re-check: the engine extends a run to be checked
    (`spelling_engine_extend_range`, `spelling-engine.c:89`) back to a word
    start and on to the end of the *next* word, so the word after it is
    the run's last. After a cursor move (`cursor_moved_cb` invalidates the
    word left and the word entered) or an edit, the next word lost its
    underline until it was edited (cursor on "a" in "a mispelt wrod":
    "mispelt" went plain). Re-invalidating that word can't help: its own
    run is extended to the word after, and so on to the end of the note.
    So `editor::spell::check_run_ends` watches libspelling clear its tag:
    when a cleared range ends exactly at the end of a word, that word is
    checked once the main loop is idle (marks keep it in place) and
    underlined if wrong, skipping what libspelling skips (the no-spell-check
    tag, the word at the cursor, checking off). Fixed 2026-12-16 (R3 Task
    2c, ED-22).
  - The note's last word, when no newline follows it, is the last word of
    every run that reaches the end of the note, so libspelling never checks
    it ("see you tomorow" kept "tomorow" plain). `check_run_ends` checks it
    the same way, with the same skips (§20, Ben, 2026-12-17).
  - `check_run_ends` finds words with GTK's word boundaries, not
    libspelling's `extra_word_chars`: a run ending in an extra word
    character, such as `dogs'`, doesn't end at a GTK word end, so its last
    word stays dropped.
  - Words with an apostrophe between letters split at it (found
    2026-12-23, ED-22). GTK's word boundaries stop at a straight `'`, so
    `check_run_ends` checked "doesn" in "doesn't" and underlined it; and
    libspelling's own check underlines part of some ("ve" in
    "should've", "doesnn" in "doesnn't"), the en_US dictionary listing
    only the curly `’` as a word character. `editor::spell::word_at_end`
    joins letters across either apostrophe into one word. `check_run_ends`
    checks that whole word, and when libspelling underlines part of one,
    checks the whole word as well and clears the underline if it's right.
- **A forgotten check's results still land** (0.4.11; found 2026-12-15,
  ED-22). `spelling_engine_invalidate_all` drops the engine's pointer to
  the running job but not the job: when its worker finishes, its callback
  applies the old results and marks that text checked. A language change
  left that text in the old language; Ignore or Add to Dictionary could be
  undone by the word's old underline; turning checking off, editing and
  turning it on put underlines on the wrong letters (the job's offsets
  predate the edit). A job drops results only for text invalidated while
  it is the engine's active one, so `editor::spell::discard_running`
  emits a `remove-tag` of the no-spell-check tag over the whole note, lets
  libspelling's handler invalidate it, and stops the emission before the
  tag is removed. Every whole-note re-check Burrow starts goes through
  `Recheck::run`, which discards first:
  - a language change (the shared checker's `notify::language`, which
    runs before the adapter's own re-check);
  - turning checking on or off: Burrow follows the `spell-check` setting
    itself instead of binding it to the adapter's `enabled`, because
    `g_object_set_property` holds back `notify::enabled` until after the
    adapter's `invalidate_all`;
  - Add to Dictionary and Ignore: libspelling's actions emit nothing
    before their `invalidate_all`, so Burrow's menu points those items at
    its own `spell.add` and `spell.ignore`, which discard and then
    activate libspelling's, and are enabled while libspelling's are.
  libspelling's other `invalidate_all` calls don't apply: the buffer's
  `loading` (Burrow never sets it), the no-spell-check tag being added to
  or removed from the tag table (once, before the adapter exists) and a
  new checker (only when the adapter is made). libspelling's main branch
  ignores a superseded job since b4e1fe04 (unreleased after 0.4.11); with
  it, `discard_running` and `Recheck` can go.
  - Not worked around: a discarded job that lands after the next job has
    started clears the engine's pointer to *that* job
    (`spelling_engine_job_finished` clears `active` unconditionally), so an
    edit before the newer job lands isn't reported to it. That needs an
    edit within one job's run (milliseconds) of a re-check.
- **Every apply or remove of the no-spell-check tag re-checks that text**
  (`invalidate_tag_region_cb`), so the restyle changes the tag only where
  it differs (`Inner::sync_spell_skips`).
- **Any underline makes a tag "size-affecting" in GTK**
  (`_gtk_text_tag_affects_size` counts `underline_set`), so every tag
  libspelling applies or clears re-measures those lines.
  - Its first check of a note lands results across the whole note (about
    130 to 420 ms after loading the 5,000-line note). The re-measuring kept
    GTK's validation idle busy for ~90 ms, so a keystroke then failed
    PERF-01 (p95 ~95 ms in about one bench run in two).
  - Burrow strips the tag's style (`underline-set` false,
    `Spell::plain_tag`; this holds because the buffer never has a style
    scheme). `LiveView` draws the wavy underline in the `AboveText` layer,
    for the visible lines, in `@error_color` (THEME-01): one stroke for all
    of them, kept as a render node until a tag change, an edit, a scroll, a
    width or palette change or GTK re-measuring lines invalidates it. The
    wave scales with the text's cursor height.
  - The bench judges a keystroke during that first check (`PERF-01
    keystroke during the first spell check after a load`) and prints the
    misspellings on screen during the keystrokes.
- libspelling's own style is a fixed `#e01b24` single underline, or the
  style scheme's `def:misspelled-word`; the editor has no scheme.
- **Table cells aren't checked**: a table's lines are all syntax markers
  (the grid is a widget), and markers are skipped hidden or shown.
- **Wikilinks:** an alias is checked; the target is skipped (a marker in
  `[[target|alias]]`; the whole link in a plain `[[Note]]`). `![[…]]`
  embeds are skipped, found in the line's text (the model keeps a note
  embed as plain text).
- The language list groups dictionaries by language (German, English),
  each a submenu of regions, radio items on `spelling.language`.

## GTK behaviours found in milestone 2

These extend spec §6.1: G8 (replacing heavily tagged text), G9 (unmeasured
lines count as 0 px tall) and G10 (`scroll_to_iter` lands short).

- **Keyboard input works under Xvfb** once the window has X input focus
  (`xdotool windowfocus --sync`), even with no window manager. The spike
  thought keys never arrive. `tools/xvfb/drive.sh` relies on this.
- **Overlay children don't follow a top-margin change.**
  `gtk_text_view_set_top_margin` leaves the overlay children's scroll offset
  stale, so they sit off by the change until the next scroll. Workaround:
  emit `value-changed` on the vertical adjustment on `notify::top-margin`
  (`Inner::install_positioning`, `editor/overlays.rs`).
- **Line heights are validated lazily** (G9). Overlays positioned early
  drift as lines above are measured. The adjustment's `changed` signal (its
  upper bound moves) is the cue to re-position.
- **`scroll_to_iter` lands short on long notes** (G10) before the heights
  are known; use `scroll_to_mark`.
- **Collapsed tables are jumped over.** With every table line hidden or
  collapsed (G7), Down from the line above lands *after* the table. The
  editor watches `move-cursor` and redirects into the first row (down) or
  the last row (up) (ED-12).
- **Replacing styled text is very slow** (G8). `set_text` over a fully
  styled 1 MB buffer took 17 s. `remove_all_tags` first brings it to about
  0.3 s. Loading into an editor that already shows a long note is still
  about 2 s for 1 MB, against 69 ms for a fresh editor, so milestone 3
  should open each note in a fresh buffer.
- **Overlays scale badly.** GTK allocates every overlay child on every
  layout. A 1 MB note's thousands of checkboxes, images and grids cost
  0.3 to 0.8 s per re-parse, so overlays are bound only near the screen
  (`overlays.rs`).
- **Pango treats a foreground alpha of 0 as unset.** The `ghost` tag (for a
  bullet's `-`) uses alpha 1/65535.
- **Adwaita's `dialog-information-symbolic` is a light bulb.** Notes use
  `help-about-symbolic`, and tips use `emoji-objects-symbolic`.
- **GtkSourceView's default style scheme paints a fixed light
  background.** The buffer has no style scheme, so the view follows
  libadwaita's light and dark.
- **Invisible text is left out of the accessible text** (ED-23). AT-SPI
  (`tools/xvfb/a11y-audit.sh`, screen "editor text") reports 616 characters
  for a 1,054-character buffer. Hidden markers (`**`, `[[`, `- [`, fences,
  front matter) are absent; revealed ones, like the `# ` of the heading
  under the cursor, are present. Orca and IME across hidden markers are on
  Ben's checklist.
- **…but its offsets are buffer offsets** (ED-23, milestone 8's audit,
  `tools/xvfb/a11y-audit.sh`, screen "editor text"). The character count
  and `get_text(0, -1)` are the shown text; the caret offset, and the
  offsets `get_text` and `get_string_at_offset` take, count hidden text
  too. A line's content comes out right; the word and character at the
  caret are read from the wrong place, and `get_text(0, count)` stops
  short. In raw mode (Ctrl+M) all agree. Spec §20 (milestone 8) has the
  options.
- **An idle that touches a scroll adjustment must check its view is still
  shown.** `note_header::set_margin_keeping_view` resynced the adjustment
  from an idle holding only the adjustment. When the note was switched in
  between (the title focused, in a note with an image), the adjustment
  outlived its text view, and the resync aborted in GTK
  (`gtktextview.c: quantize_value: assertion failed (GTK_IS_WIDGET
  (widget))`, or a segfault). The idle now runs only while the view is
  alive and in a window. Found by the accessibility audit (milestone 8),
  with GTK's accessibility off too.
  `LiveEditor::replace_keeping_position` had the same idle (a reload that
  keeps the position, such as a silent reload from disk, then a note
  switch before GTK's validation idles ran): it now holds the adjustment
  and the view weakly and runs only while the view is in a window. No
  other idle or timeout in product code touches a scroll adjustment.

- **A bottom margin on a line with hidden text crashes the app** (§6.1
  G11). Any pixel in the margin maps through
  `gtk_text_layout_get_iter_at_position`, which mixes raw and visible byte
  counts. Spacing that belongs below a line is `pixels-above-lines` on the
  next one. The fidelity pointer sweep checks it.

## GTK behaviours found in milestone 7

- **`gtk_image_set_from_icon_name` with the same name isn't free.** It
  clears the image and queues a resize, and GTK then looks the icon up
  again, re-checking the icon theme's search folders. Every edit re-binds
  the overlays on screen (`unbind_overlays`), and the image placeholders
  set their icon each time: about 22 icon-name changes a keystroke on
  long-5000 (the bench counts them now, and must see 0). Fixed in
  `overlays::fill` by setting only a changed name or label, and by giving
  each image back the slot that already shows it. Measured: with Burrow's
  icon folder in the search path, three release bench runs had keystroke
  p95 18.8–20.0 ms before; six after the fix, 10.7–11.8 ms.
- **`IconTheme::theme_name` per draw** allocates and reads GtkSettings: the
  callout icon cache is emptied from the theme's `changed` signal instead.

## Popover arrows (A1, 2026-12-01)

A `GtkPopover` with an arrow puts the arrow at the middle of the rectangle
it points to, and with `halign: Start` lines its start edge up with that
rectangle's. Pointing a thin rectangle (a `/`, the cursor, a table's first
column) put the arrow on the popover's rounded corner. Each new menu did it
again, with its own offset, so the rule is now structural:

- **Point every popover through `crates/burrow/src/popover_anchor.rs`:**
  `point_at(popover, x, y, height)` (arrow tip at `x`), `point_span` (at the
  middle of a span), `point_rect` (a rectangle from `menu_anchor`) and, for a
  popover with `has_arrow: false`, `point_plain`. The helper aligns the
  popover to the start and makes the anchor 32 px either side of the tip, so
  the tip is 32 px (never under 20) from the edge, whatever the anchor's
  width.
- **No x offset on an arrowed popover** (`set_offset: (0, dy)`): the helper
  owns the horizontal placement.
- **Guards** (three layers):
  - `popover_anchor::audit(root)` walks a widget tree at run time and
    reports any arrowed popover that isn't start-aligned, has an x offset,
    or is shown pointing at nothing (a popover from a `GtkMenuButton` is
    exempt unless pointed by hand). `dev/popovers.rs` and the property-block
    check in `dev/fidelity.rs` run it, and measure the insert menu's,
    Callout Type picker's and hint bar's arrows against their popup
    surfaces (`gdk::Popup::position_x`; the tip is the pointed-to
    rectangle's middle, a proxy for GTK's own) and fail under 20 px from
    either edge. `point_plain` on a popover that has an arrow points it
    properly instead of trusting the caller.
  - `clippy.toml` bans `set_pointing_to`, `set_has_arrow`, `set_offset`,
    the builder's `pointing_to` and `has_arrow`, and the explicit popover
    constructors (`Popover::new`/`builder`, `PopoverMenu::from_model`/
    `builder`) outside `popover_anchor.rs`, in a `view!` spelling too. A
    site with a reason (an arrowless popover, a y-only offset, a popover a
    `MenuButton` places) carries `#[expect(clippy::disallowed_methods,
    reason = "...")]`, which is where a new popover is read against this
    rule. Clippy does not see `gtk::Popover { .. }` in `view!` (it expands
    to `Default::default()`, which can't be banned for one type) or
    `set_property("has-arrow", ..)`; the next guard and `audit` cover those.
  - The test `no_new_file_declares_a_popover_unread` scans the sources for a
    `gtk::Popover { .. }` in `view!`. A file that declares one must be listed
    in `VIEW_POPOVER_FILES` (in `popover_anchor.rs`), so a new one is read
    against this rule. `audit` still catches an unpointed arrowed popover at
    run time.
- A popover opened from a `GtkMenuButton` is placed by the button and needs
  none of this. A menu popped up with no anchor (`popup_menu`, `None`) points
  at the middle of its parent.
- The far edge: GTK slides a popover left to stay inside the window, which
  can bring the arrow nearer its end corner; the fidelity checks measure at
  the start of a line and the end of a short one, not at a window's right
  edge.

## Rule: re-parse before reading the model in a handler

The model (elements, widgets, front matter) is re-parsed at `HIGH_IDLE`
after each edit. Between an edit and that re-parse it is **stale**: its
positions are the old text's. Key events are dispatched before `HIGH_IDLE`
work, so on a long note a key or click can arrive in that gap (found in the
final review: `x Return Ctrl+Enter` on a 750 KB note toggled a stale position
and wrote `x- [ ] b`).

**A key or click handler that reads the model must re-parse first if
`restyle_pending()`**: call `Inner::reparse_if_stale()` at the top of the
handler. (It re-parses only when a re-parse is scheduled; a non-empty idle
restyle queue leaves the model current, only the styling behind.) Ctrl+Enter
and the overlay click handler do this. Milestone 4's Alt+Enter and
milestone 7's list and table keys must too.

Handlers that can't re-parse (a `delete-range` handler, mid-edit) must not
trust the model's positions while a re-parse is pending: the front-matter
guard keeps the model's range only when every pending edit is below it, and
otherwise reads it again from the buffer's leading lines
(`burrow_core::markdown::front_matter_in_lines`).

## Full binding list

```
<Alt>Down	signal(move-lines) (true,)
<Alt>KP_Down	signal(move-lines) (true,)
<Alt>KP_Left	signal(move-words) (-1,)
<Alt>KP_Right	signal(move-words) (1,)
<Alt>KP_Up	signal(move-lines) (false,)
<Alt>Left	signal(move-words) (-1,)
<Alt>Right	signal(move-words) (1,)
<Alt>Up	signal(move-lines) (false,)
<Control>BackSpace	signal(delete-from-cursor) (1, -1)
<Control>Delete	signal(delete-from-cursor) (1, 1)
<Control>Down	signal(move-cursor) (5, 1, false)
<Control>End	signal(move-cursor) (8, 1, false)
<Control>Home	signal(move-cursor) (8, -1, false)
<Control>Insert	signal(copy-clipboard) 
<Control>KP_Delete	signal(delete-from-cursor) (1, 1)
<Control>KP_Divide	signal(select-all) (true,)
<Control>KP_Down	signal(move-cursor) (5, 1, false)
<Control>KP_End	signal(move-cursor) (8, 1, false)
<Control>KP_Home	signal(move-cursor) (8, -1, false)
<Control>KP_Insert	signal(copy-clipboard) 
<Control>KP_Left	signal(move-cursor) (2, -1, false)
<Control>KP_Next	signal(move-cursor) (9, 1, false)
<Control>KP_Page_Up	signal(move-cursor) (9, -1, false)
<Control>KP_Right	signal(move-cursor) (2, 1, false)
<Control>KP_Space	signal(show-completion) 
<Control>KP_Tab	signal(move-focus) (0,)
<Control>KP_Up	signal(move-cursor) (5, -1, false)
<Control>Left	signal(move-cursor) (2, -1, false)
<Control>Page_Down	signal(move-cursor) (9, 1, false)
<Control>Page_Up	signal(move-cursor) (9, -1, false)
<Control>Right	signal(move-cursor) (2, 1, false)
<Control>Tab	signal(move-focus) (0,)
<Control>Up	signal(move-cursor) (5, -1, false)
<Control>a	signal(select-all) (true,)
<Control>backslash	signal(select-all) (false,)
<Control>c	signal(copy-clipboard) 
<Control>percent	signal(move-to-matching-bracket) (false,)
<Control>period	action(misc.insert-emoji) 
<Control>semicolon	action(misc.insert-emoji) 
<Control>slash	signal(select-all) (true,)
<Control>space	signal(show-completion) 
<Control>v	signal(paste-clipboard) 
<Control>x	signal(cut-clipboard) 
<Control>y	action(text.redo) 
<Control>z	action(text.undo) 
<Shift><Alt>Down	signal(move-viewport) (0, 1)
<Shift><Alt>End	signal(move-viewport) (2, 1)
<Shift><Alt>Home	signal(move-viewport) (2, -1)
<Shift><Alt>KP_Down	signal(move-viewport) (0, 1)
<Shift><Alt>KP_End	signal(move-viewport) (2, 1)
<Shift><Alt>KP_Home	signal(move-viewport) (2, -1)
<Shift><Alt>KP_Next	signal(move-viewport) (1, 1)
<Shift><Alt>KP_Page_Up	signal(move-viewport) (1, -1)
<Shift><Alt>KP_Up	signal(move-viewport) (0, -1)
<Shift><Alt>Page_Down	signal(move-viewport) (1, 1)
<Shift><Alt>Page_Up	signal(move-viewport) (1, -1)
<Shift><Alt>Up	signal(move-viewport) (0, -1)
<Shift><Control>BackSpace	signal(delete-from-cursor) (5, -1)
<Shift><Control>Delete	signal(delete-from-cursor) (5, 1)
<Shift><Control>Down	signal(move-cursor) (5, 1, true)
<Shift><Control>End	signal(move-cursor) (8, 1, true)
<Shift><Control>Home	signal(move-cursor) (8, -1, true)
<Shift><Control>KP_Delete	signal(delete-from-cursor) (5, 1)
<Shift><Control>KP_Down	signal(move-cursor) (5, 1, true)
<Shift><Control>KP_End	signal(move-cursor) (8, 1, true)
<Shift><Control>KP_Home	signal(move-cursor) (8, -1, true)
<Shift><Control>KP_Left	signal(move-cursor) (2, -1, true)
<Shift><Control>KP_Next	signal(move-cursor) (9, 1, true)
<Shift><Control>KP_Page_Up	signal(move-cursor) (9, -1, true)
<Shift><Control>KP_Right	signal(move-cursor) (2, 1, true)
<Shift><Control>KP_Tab	signal(move-focus) (1,)
<Shift><Control>KP_Up	signal(move-cursor) (5, -1, true)
<Shift><Control>Left	signal(move-cursor) (2, -1, true)
<Shift><Control>Page_Down	signal(move-cursor) (9, 1, true)
<Shift><Control>Page_Up	signal(move-cursor) (9, -1, true)
<Shift><Control>Right	signal(move-cursor) (2, 1, true)
<Shift><Control>Tab	signal(move-focus) (1,)
<Shift><Control>Up	signal(move-cursor) (5, -1, true)
<Shift><Control>a	signal(change-number) (1,)
<Shift><Control>a	signal(select-all) (false,)
<Shift><Control>x	signal(change-number) (-1,)
<Shift><Control>z	action(text.redo) 
<Shift>BackSpace	signal(backspace) 
<Shift>Delete	signal(cut-clipboard) 
<Shift>Down	signal(move-cursor) (3, 1, true)
<Shift>End	signal(move-cursor) (4, 1, true)
<Shift>Home	signal(move-cursor) (4, -1, true)
<Shift>Insert	signal(paste-clipboard) 
<Shift>KP_Delete	signal(cut-clipboard) 
<Shift>KP_Down	signal(move-cursor) (3, 1, true)
<Shift>KP_End	signal(move-cursor) (4, 1, true)
<Shift>KP_Home	signal(move-cursor) (4, -1, true)
<Shift>KP_Insert	signal(paste-clipboard) 
<Shift>KP_Left	signal(move-cursor) (1, -1, true)
<Shift>KP_Next	signal(move-cursor) (7, 1, true)
<Shift>KP_Page_Up	signal(move-cursor) (7, -1, true)
<Shift>KP_Right	signal(move-cursor) (1, 1, true)
<Shift>KP_Up	signal(move-cursor) (3, -1, true)
<Shift>Left	signal(move-cursor) (1, -1, true)
<Shift>Page_Down	signal(move-cursor) (7, 1, true)
<Shift>Page_Up	signal(move-cursor) (7, -1, true)
<Shift>Right	signal(move-cursor) (1, 1, true)
<Shift>Up	signal(move-cursor) (3, -1, true)
BackSpace	signal(backspace) 
Clear	action(text.clear) 
Copy	signal(copy-clipboard) 
Cut	signal(cut-clipboard) 
Delete	signal(delete-from-cursor) (0, 1)
Down	signal(move-cursor) (3, 1, false)
End	signal(move-cursor) (4, 1, false)
F7	signal(toggle-cursor-visible) 
Home	signal(move-cursor) (4, -1, false)
Insert	signal(toggle-overwrite) 
KP_Delete	signal(delete-from-cursor) (0, 1)
KP_Down	signal(move-cursor) (3, 1, false)
KP_End	signal(move-cursor) (4, 1, false)
KP_Home	signal(move-cursor) (4, -1, false)
KP_Insert	signal(toggle-overwrite) 
KP_Left	signal(move-cursor) (1, -1, false)
KP_Next	signal(move-cursor) (7, 1, false)
KP_Page_Up	signal(move-cursor) (7, -1, false)
KP_Right	signal(move-cursor) (1, 1, false)
KP_Up	signal(move-cursor) (3, -1, false)
Left	signal(move-cursor) (1, -1, false)
Menu|0x100811b6|<Shift>F10	action(menu.popup) 
Page_Down	signal(move-cursor) (7, 1, false)
Page_Up	signal(move-cursor) (7, -1, false)
Paste	signal(paste-clipboard) 
Redo	action(text.redo) 
Right	signal(move-cursor) (1, 1, false)
Undo	action(text.undo) 
Up	signal(move-cursor) (3, -1, false)
```
