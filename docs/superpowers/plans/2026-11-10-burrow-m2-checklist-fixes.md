# Burrow Milestone 2: Checklist Fixes

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Fix what Ben found running milestone 2's manual checklist
(2026-11-10), on the `m2-editor` branch, before it merges.

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Read §6.1
(the GTK constraints G1–G10) and §6.2 first.

**Base plan:** `docs/superpowers/plans/2026-11-08-burrow-m2-editor.md`. Its
"Global Constraints" and "How the GUI checks run" sections bind this plan
too; read them (lines 41–95), and nothing else of it unless a task points you
there.

## Global Constraints

These are the base plan's, restated:

- The buffer holds **exactly** the file's text (ED-01). Opening, revealing,
  hiding and moving through a note never change it (FILE-03). The fidelity
  runner (`--fidelity`, TEST-02) proves this.
- Never chain up to GtkSourceView's `snapshot_layer` (G2). Never call
  `gtk_text_view_get_iter_at_location` or `get_iter_location` in product
  code (G1, G2). Clamp every `Pos` to `TextIter` conversion through
  `LiveView::iter_at` (G3).
- Overlay children are never removed; pool them and their space tags (G4).
- No colour literals in widget code (THEME-01). Editor colours come from
  `editor::palette`.
- Every GTK workaround cites spec §6.1 in a comment.
- **Never launch the GUI on Ben's desktop session.** Every run that opens a
  window goes through `tools/xvfb/` (Podman + Xvfb). `cargo build`, `cargo
  test` and `cargo clippy` on the host are fine.
- `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D
  warnings` and `cargo fmt --check` pass at every commit.
- TDD for everything in `burrow-core`.
- Commit messages name the requirement IDs, and end with the
  `Co-Authored-By` line your harness specifies.
- Look at every screenshot you take, with the Read tool. Compare with
  `design/mockups/R1-Reference-light.png` (crop it with `magick … -crop`).
- `tools/xvfb/drive.sh` now has a `move X,Y` action (pointer motion with the
  button held, for drags): `down 300,700; move 300,650; …; up`.
- Fixtures: `cargo run -q -p burrow-core --example fixtures -- target/fixtures`
  writes `r1.md`, `long-5000.md`, `big-1mb.md` and friends.

---

### Task 1: The pointer-mapping crash (G11) (ED-04, FILE-03, TEST-02)

**What Ben saw:** drag-selecting upwards in `long-5000.md` reliably aborts the
app: `Gtk-ERROR: Byte index 20 is off the end of the line`.

**Root cause (diagnosed with gdb under Xvfb, GTK 4.24.1 sources):**
`gtk_text_layout_get_iter_at_position` (gtktextlayout.c:2700–2748) finds the
line under the pointer, then:

```c
if (y > display->height - display->top_margin - display->bottom_margin)
    byte_index = _gtk_text_line_byte_count (line);   /* RAW bytes */
else
    pango_layout_xy_to_index (...);                    /* visible bytes */
line_display_index_to_iter (layout, display, iter, byte_index, 0);
   → gtk_text_iter_set_visible_line_index (iter, byte_index);
```

When the pointer is in a line's **bottom margin** (its
`pixels-below-lines` space), GTK passes the line's *raw* byte count to a
function that counts only *visible* bytes. On a line with hidden text the
walk runs past the line's end into the next line's segments, and
`iter_set_from_byte_offset` aborts. Example: `## Heading 2\n` is 13 raw
bytes, 10 visible; the walk lands on byte 20.

Every GtkTextView path that maps a pixel goes through this function: click
press, drag-select, drag-and-drop start and drop, PageUp/PageDown (it maps a
virtual cursor y), long-press, and AT-SPI's offset-at-point. So filtering
pointer events can't fix it. Proven facts:
- a **single click** in the 8 px below `## Heading 2` in `long-5000.md`
  aborts (`tools/xvfb/drive.sh x "click 300,276" --dev-open
  target/fixtures/long-5000.md` → CRASHED). Note the cursor starts at the top
  of that note, so `## Heading 2`'s markers are hidden.
- an upward drag `down 300,700` then `move 300,y` for y from 690 down to
  140 in steps of 6 aborts on the same line.
- below the **last** line of a note there's no crash, even with hidden text
  on it and no trailing newline: the walk runs out of segments and GTK
  clamps. Only a line *followed by more text* is affected.
- the **top** margin (`pixels-above-lines`) is safe: y goes negative, Pango
  maps it to the first visual line, and the index is a visible one.
- the spike's G2 finding ("`get_iter_at_location` aborts on lines with
  invisible text") is this same bug.

**The rule (new §6.1 G11):** a line that can hold hidden text never gets
`pixels-below-lines`. Vertical space that belongs below a line is reserved as
`pixels-above-lines` on the line after it instead.

Today these set `pixels-below-lines` (all must go):
- heading tags: `HEADING_BELOW` in `crates/burrow/src/editor/tags.rs`
- `block_last` (`Style::BlockLast`, emitted by
  `crates/burrow-core/src/markdown/parse.rs` around lines 474 and 516, on the
  last line of a quote, callout or code block)
- the shared space tags that reserve room for image and table overlays
  (`space_tag` in `crates/burrow/src/editor/overlays.rs`, applied on the
  widget's anchor line; see `rooms()` in `editor/mod.rs`). The anchor line's
  characters are hidden except its newline (§6.1 G7).

**Files:** `crates/burrow-core/src/markdown/{model.rs,parse.rs}` (and its
tests), `crates/burrow/src/editor/{tags.rs,overlays.rs,mod.rs,view.rs}`,
`crates/burrow/src/dev/fidelity.rs`, the spec §6.1.

- [x] **Step 1: RED, a pointer sweep in `--fidelity`.** Add a fidelity check
  that, for every line on screen in each reveal state the runner already
  visits (at least: cursor at the start, cursor on a heading, cursor in a
  callout, raw mode), calls `TextViewExt::iter_at_location` (the GTK API that
  goes through the faulty function; allowed here, in a test harness, because
  the point is to prove it's now safe) for every y pixel from the line's top
  to its bottom (`line_yrange`), at three x positions (column start, middle,
  end). Run it with `tools/xvfb/run.sh --fidelity target/fixtures/r1.md` and
  on `long-5000.md` and `docs/spike/home-server.md`: it must abort before the
  fix. Record the abort output in your report.
- [x] **Step 2: Move the spacing.** Implement G11:
  - Heading spacing below → `pixels-above-lines` on the next line.
  - `Style::BlockLast` → replaced by a style on the line *after* the block
    (TDD in burrow-core: the style lands on `last + 1`, and isn't emitted
    when the block ends the note).
  - Space tags → `pixels-above-lines` on the anchor line, so the room sits
    above the collapsed newline instead of below it. Update overlay placement
    (`overlays.rs`) so each widget is placed in the room at its new position.
  - Where two above-spacings meet on one line (a heading after a block, a
    room on a block's first line), the larger must win, not whichever tag has
    priority. Decide how and say so in the report.
  - Make sure incremental restyle (PERF-01, `restyle.rs` and the per-line
    signatures) restyles the following line when a line's kind changes (for
    example typing `## ` at the start of a paragraph, or deleting it). Add a
    fidelity or unit check for that.
- [x] **Step 3: Visual parity.** Screenshot `r1.md` and
  `docs/spike/home-server.md` (with `tools/xvfb/shot.sh`) before (the BASE
  commit) and after. The text, widgets and boxes must sit where they did,
  within 1 px. Compare them with `magick compare -metric AE`, and look at
  both. Explain any difference.
- [x] **Step 4: GREEN.** The sweep passes on all three notes; the click at
  `300,276` and the upward drag above no longer crash; the rest of the
  fidelity run is still 100% on all three notes; `tools/xvfb/run.sh
  --release --bench target/fixtures/long-5000.md` still meets every target.
- [x] **Step 5: Spec.** In §6.1: reword G2 to give the real cause (the
  bottom-margin path of `gtk_text_layout_get_iter_at_position`) and point to
  G11; add the G11 row ("A line with hidden text and a bottom margin aborts
  the process when a pixel in that margin is mapped to an iter" →
  "Never set `pixels-below-lines` on a line that can hold hidden text; put
  the space above the next line"). Add a line to `docs/editor-notes.md`.
- [x] **Step 6: Commit** `fix(editor): no bottom margin on lines with hidden
  text (G11, ED-04, FILE-03, TEST-02)`.

---

### Task 2: Pills, highlight and the code-block label (ED-07, ED-08, THEME-01)

**What Ben saw, against board R1:**
1. `#homelab` has no pill while `#todo/later` has one.
2. Inline code has no backdrop (R1 draws a grey rounded one).
3. Highlights have sharp corners and a slightly different yellow.
4. Tag pills' padding looks uneven.
5. The code block's language label (`bash`) sits too close to the top of the
   block.

**Likely cause of 1 and 2** (verify it): `draw_decos` in
`crates/burrow/src/editor/view.rs` skips a `Deco::Pill` when the cursor
rects at its start and end have different `y` ("a pill split by soft
wrap"). The start is in the pill's smaller font (tags 0.875, code 0.875
monospace) and the end in body text, so Pango gives them different `y` and
the pill is never drawn. `#todo/later` ends the line, so both ends share a
font. Detect a soft-wrap split by display line, not by equal `y` (for
example: split if `b`'s rect starts at or below `a`'s bottom).

**Highlight:** today it's a `TextTag` background (`tags.rs`
`set_background_rgba`), which can't be rounded. Draw it as a rounded deco
like the pills (a new `PillKind::Highlight`, emitted by the parser for
`Style::Highlight` ranges on one line; TDD in burrow-core), and remove the
tag background. Take the radius and colour from R1 (light) and R2 (dark):
sample the pixel colour from the mockups and put it in `editor::palette`.

**Files:** `crates/burrow-core/src/markdown/{model.rs,parse.rs}`,
`crates/burrow/src/editor/{view.rs,palette.rs,tags.rs}`.

- [x] **Step 1:** Reproduce: `tools/xvfb/shot.sh pills --dev-open
  target/fixtures/r1.md`, and crop the inline-styles and tags rows of R1 and
  of the shot side by side.
- [x] **Step 2:** Fix 1 and 2, the highlight (3), and tune the pill padding
  and the gap between adjacent pills to R1 (4). Pills must not overlap each
  other or the neighbouring text.
- [x] **Step 3:** Move the language label down so its spacing from the top of
  the code block matches R1's code block (find it lower down in R1).
- [x] **Step 4:** Shots in light and `--dark` (compare with R2), with the
  cursor away from and inside each element (`--cursor LINE:COL`). Look at
  them next to R1/R2 crops. Fidelity still 100% on `r1.md`.
- [x] **Step 5: Commit** `fix(editor): pills, rounded highlight and code
  label match R1 (ED-07, ED-08, THEME-01)`.

---

### Task 3: Tighter line height, and prose in the fixtures (ED-08)

**What Ben saw:** with real paragraphs, line spacing is too loose (he pasted
lorem ipsum). The fixtures have no wrapped paragraphs, so nobody noticed.
Ben's answer (2026-11-10): tighten it.

- [x] **Step 1:** Add prose to the fixtures generator
  (`crates/burrow-core/examples/fixtures.rs` or wherever the generator
  lives): a section of three or four multi-sentence paragraphs that soft-wrap
  at 760 px, in `r1.md` (at the end, so existing fidelity positions don't
  move; update the fidelity runner if they do) and in the repeated blocks of
  `long-5000.md`. Plain English prose, not lorem ipsum.
- [x] **Step 2:** Measure R1: the baseline-to-baseline distance between
  wrapped lines of one paragraph, and the gap between paragraphs (R1's
  "Inline styles" row wraps; the description column also shows body text).
  Measure the same in a shot of the new prose. Say what you measured and
  how.
- [x] **Step 3:** Tune the body `line_height` (`tags.rs`), and
  `pixels_inside_wrap` (`view.rs`) if needed, so wrapped lines match R1
  within 1 px. Then check the paragraph gap (the `blank` tag), list items,
  tasks and callouts still look like R1, and fix what drifted. Keep G11
  (no `pixels-below-lines` on lines that can hold hidden text).
- [x] **Step 4:** Shots of the prose and the whole of `r1.md`, light and
  dark, next to R1. Fidelity 100% on all three notes; overlays still sit in
  their rooms; bench still meets its targets.
- [x] **Step 5: Commit** `fix(editor): tighter line height to match R1, prose
  fixtures (ED-08)`.

---

### Task 4: The window can't be made narrower (ED-09)

**What Ben saw:** after widening the window, it can't be shrunk back.

**Root cause:** `LiveView::size_allocate` (`editor/view.rs`) sets the text
view's left and right margins to centre the 760 px column, and
`gtk_text_view_measure` (gtktextview.c:4421) reports
`left_margin + right_margin` (plus the overlay children's widths) as its
minimum width. So the minimum grows with every allocation and never comes
back down.

- [x] **Step 1: RED** in Xvfb: open `r1.md`, `xdotool windowsize` the window
  to 1400 wide, then to 360; read the window's and view's allocated widths
  back (`xdotool getwindowgeometry`, or print them from a dev mode). It
  stays wide.
- [x] **Step 2:** Override `measure` in `LiveView` so the horizontal minimum
  doesn't include the centring margins: only the narrow-mode margins
  (ED-09: 18 px each side at 360 px) plus whatever the parent needs besides
  them. Check the overlay children (header, checkboxes, image and table
  slots) don't then force a minimum width either; if one does, fix it so it
  shrinks with the column.
- [x] **Step 3: GREEN:** the window shrinks to 360 px; shot it, and check
  the margins are 18 px and the header, checkboxes, images and tables stay
  in the column (spec ED-09). Widen it again and check the column
  re-centres.
- [x] **Step 4: Commit** `fix(editor): the window can shrink again (ED-09)`.

---

### Task 5: Note header: the grey box, and the spike probe (ED-24)

**What Ben saw:**
1. A small grey box in the header in many situations, for example after
   selecting in the title, and on first launch with `--header-spike`.
   **Cause (reproduced):** the title `GtkText` keeps its selection after
   focus leaves and draws it grey. Ctrl+Shift+Tab into the title selects all
   of it, so tabbing back to the body leaves the box behind
   (`drive.sh x "click 150,110; key ctrl+a; click 400,450"`).
2. With `--header-spike`, focus jumps about on launch and the date popover
   ends up open with focus. **Cause:** `header_spike_probe`
   (`crates/burrow/src/dev/window.rs`) runs on every `--header-spike` launch.
   It focuses the title, tabs through, types " typed" and opens the popover,
   for the Xvfb check. It must only run when asked.
3. Ben's terminal showed `Trying to snapshot GtkGizmo … without a current
   allocation` warnings several times during normal use (not only with the
   spike).

- [x] **Step 1:** Clear the title's selection when focus leaves it (keep the
  cursor position). Check by shot: no grey box after each of: click title →
  Ctrl+A → click body; Ctrl+Shift+Tab → Tab; Ctrl+M twice.
- [x] **Step 2:** Make the probe opt-in: a `--probe` flag (parse it in
  `dev/args.rs`, with a test) that `--header-spike` needs to run the probe.
  Update `tools/xvfb` usage and any docs that run the probe.
- [x] **Step 3:** Find which widget logs the GtkGizmo warning (run with
  `G_DEBUG=` unset and `GTK_DEBUG=` as needed, click and select around the
  header, the checkboxes and a table under Xvfb; a gdb breakpoint on
  `g_log` with the message works). Fix it if the cause is ours; if it's
  GTK's and harmless, say why in the report.
- [x] **Step 4: Commit** `fix(header): no stale title selection; spike probe
  opt-in (ED-24)`.

---

### Task 6: Record Ben's answers and update the docs

- [x] **Step 1:** In spec §20, add a "Decided at milestone 2's checklist
  (2026-11-10)" group:
  - line height: tighten to match R1 (Task 3)
  - a checkbox click doesn't focus the editor, and that's right
  - the 1 MB note's overlays appearing about 0.6 s after opening is fine
  - Shift+Tab from the body does nothing and Ctrl+Shift+Tab moves to the
    header; that's fine. Tab order title → properties → body stays (ED-24)
  - Ben won't test Orca or IME himself: they're covered by the AT-SPI probe
    only, and otherwise left to chance until milestone 8's accessibility pass
  - Enter continuing a list is milestone 7 (ED-17); Ben noticed its absence.
- [x] **Step 2:** In the base plan's "As built", add a "Checklist fixes"
  subsection listing Tasks 1–5 with their commits. Correct "Ben's checklist"
  item 7 (Shift+Tab doesn't insert a tab; it does nothing) and item 6 (Tab
  from the title goes to the properties first; the probe is now `--probe`).
  Note under item 15 that the artefact was the stale title selection.
- [x] **Step 3: Commit** `docs: m2 checklist answers and fixes (§20)`.
