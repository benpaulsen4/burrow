# Burrow spike findings

2026-11-07. This is throwaway code; the answers are what matter.

**Question:** can GtkSourceView render markdown live with per-element syntax
reveal (Typora-style), looking like mockup B1, while the text buffer stays
byte-for-byte identical to the file?

**Answer: yes. Go with approach 1** (GtkSourceView, with tags for styling,
invisible tags for hiding, and overlay widgets for checkboxes, images and
tables). It needs the workarounds below, and the real build must be
incremental. Nothing pushes us to the custom-widget fallback.

Tested on GTK 4.24.1, GtkSourceView 5.22.0, Pango 1.58.2, Relm4 0.11 and comrak 0.59,
under Xvfb (X11, software rendering) in a container.

## Per element

| Element | Result | Notes |
|---|---|---|
| Bold, italic, strike, `==highlight==`, inline code | **Go** | Markers hide and reveal per element. Arrow keys step through markers one at a time. |
| Headings | **Go** | `#` markers hidden; size and weight from tags. |
| `[[Wikilinks]]`, `[[target\|alias]]`, `[links](url)` | **Go** | The alias form hides `[[target\|` and shows only the alias. |
| `#tags`, inline code pills | **Go** | Rounded pills drawn in `snapshot_layer` (TextTag backgrounds can't be rounded). |
| Callouts `> [!warning] Title` | **Go** | Rounded box drawn under the text, title styled, `>` markers hidden. |
| Fenced code blocks | **Go** | Fence lines collapse to zero height; rounded box. No syntax highlighting inside yet (see below). |
| Front matter | **Go** | Collapses fully. A properties widget can sit in its place using the same technique as tables. |
| Task checkboxes | **Go** | Real `GtkCheckButton` overlays. Toggling edits exactly one character, and undo restores it. |
| Inline images | **Go** | `GtkPicture` overlay; space reserved with `pixels-below-lines`; scrolls with the text. |
| Tables | **Go (display) / risk (editing)** | Grid overlay over collapsed source lines; clicking or arrowing in reveals the raw pipes. Editing in the grid itself is a v2 problem (see below). |

## Numbers (release build)

| | 37-line note | 4,800-line note |
|---|---|---|
| Parse (comrak, whole note) | 0.04 ms | 3–5 ms |
| Restyle the whole note | 0.5 ms | 120 ms ❌ |
| Restyle 41 lines around the edit | — | 1.0 ms ✅ |
| Cursor move (reveal/hide) | 0.02 ms | 0.04 ms |
| Position all overlays | — | 8 ms per frame ❌ (should be visible area only) |

**Fidelity checks, all passing:**
- 30 edits then 30 undos give the original file exactly.
- A reveal/hide sweep over every line leaves the text unchanged.
- A checkbox toggle changes exactly one character, and undo restores it.
- Copying a rendered line gives its raw markdown.

## GTK sharp edges found, and the workarounds

1. **`gtk_text_view_get_iter_location` ignores invisible text.** It returns
   x positions shifted right by the number of hidden bytes earlier on the line.
   `burrow-spike --probe` is a minimal repro on a plain `GtkTextView`. The
   **workaround** is `gtk_text_view_get_cursor_locations`, which handles
   invisible text correctly (the cursor itself always draws in the right place).
2. **`gtk_text_view_get_iter_at_location` aborts the process** ("Byte index
   N is off the end of the line") on lines containing invisible text.
   GtkSourceView's own `snapshot_layer` calls it, so the spike does **not**
   chain up to it. We lose only GtkSourceView's current-line highlight and
   background pattern. **This is the main residual risk:** any other
   GtkSourceView feature that calls it (completion popups, hover providers,
   gutter marks) could crash. It must be audited before we rely on such a
   feature. Clicking in the text is fine: it uses a different code path, and
   clicks land on the right character on lines with hidden markers.
3. **Byte indices past a line's end abort the process** instead of returning
   `None`. Every position conversion is clamped.
4. **Overlay children can't be removed** (`gtk_text_view_remove` warns "is
   not a child" and leaves them). Overlays are pooled and reused, which is the
   better design anyway.
5. **Overlay children never get clicks**; the text view takes them.
   Workaround: a capture-phase click gesture on the view hit-tests the
   overlays itself. Consequence: overlays can't have their own hover, focus or
   keyboard interaction without more routing.
6. **The cursor skips invisible text.** Arrowing left into `[[NAS]]` jumped
   over the hidden `]]`. Workaround: reveal an element when the cursor is
   *next to* it, not only inside it. Arrowing down into a collapsed table
   landed on its last row; it is now redirected to the first.

## What this means for the spec

- **The buffer is the file.** Proven: no placeholder characters, no
  reformatting, and saving writes exactly what was typed.
- **Incremental from day one:** re-parse and re-style per top-level block
  around an edit; position overlays for the visible area only, and only after
  the layout changes. Whole-note work is fine up to a few hundred lines and
  too slow beyond that.
- **A newly opened note puts the cursor after the front matter.** Otherwise
  the front matter starts out revealed.
- **v2 typed tables need their own spike.** Display works, but editing
  inside a grid overlay runs into sharp edge 5 (no events or focus). Options
  are routing events properly, a modal or side-panel editor, or a different
  embedding. Flag it in the v2 section.
- **Syntax highlighting inside code blocks** isn't free: GtkSourceView
  highlights a whole buffer in one language, not embedded regions. We'd apply
  tags from our own highlighter (for example tree-sitter or syntect), or skip
  it in v1.
- **Rounded backgrounds and pills** come from `snapshot_layer` drawing, not
  tags. That works well, and it is also how a "current block" highlight could
  be drawn.

## Not tested (needs a real session or real hardware)

- Typing feel and flicker. Restyling runs at `HIGH_IDLE` (before paint), so
  new characters shouldn't flash unstyled, but this is not verified by eye.
  Xvfb can't deliver keyboard input without a window manager.
- IME input, screen readers (how invisible text is exposed to AT-SPI),
  spellcheck (libspelling), completion popup placement, dark mode, RTL text,
  HiDPI, and Wayland.

## Running it

```sh
cargo run -- samples/home-server.md          # Raw toggle in the header
cargo run --release -- --bench samples/long.md
scripts/xshot.sh NAME --cursor 14:19 samples/home-server.md   # Xvfb screenshot
```

Screenshots from the spike are in `shots/`: `first.png`, `bottom.png` and `clk-widgets.png`.
