# Editor spike (reference only)

A throwaway spike from 2026-11-07 that proved Burrow's live-preview editor
technique on GtkSourceView 5. **Read `FINDINGS.md` first.** The spec's §6.1
lists the GTK constraints it found.

The code here is a copy for reference. It isn't part of the build, and it was
written to answer questions, not to ship:

- `src/parse.rs`: comrak to styles, elements, widgets and decorations, with
  (line, byte) positions.
- `src/view.rs`: a GtkSourceView subclass that draws rounded backgrounds in
  `snapshot_layer`.
- `src/live.rs`: the controller.
  - reveal and hide on cursor movement
  - pooled overlay widgets
  - click routing through a capture-phase gesture
  - restyling at `HIGH_IDLE`.
- `src/main.rs`: the Relm4 shell, plus `--bench` (timing and fidelity) and
  `--nav` (arrow keys and copy) modes.
- `src/probe.rs`: a minimal repro of GTK's `iter_location` ignoring invisible
  text.
- `scripts/`: run the spike under Xvfb in a container (`xshot.sh`,
  `xclick.sh`, `xbench.sh`). The `Containerfile` adds GtkSourceView,
  `xdotool` and ImageMagick to a GTK build image.
  - The scripts expect the spike's original layout (`samples/`, `src/`).
    Adapt their paths for the real repo.
- `home-server.md`: the sample note used throughout.
- `screenshot-*.png`: the spike rendering that note.

The original spike repository is `~/source/burrow-spike` on Ben's machine.

## Don't copy these parts

The spike took shortcuts that the spec rules out:

- **Restyling on every keystroke:** it restyles the whole note. Restyle
  incrementally instead (spec PERF-01).
- **Overlay positioning:** it repositions every overlay on every frame.
  Position only the visible ones, and only after a layout change (PERF-02).
- **Space-reserving tags:** it creates a new `TextTag` for each image or table
  on every rebuild, so the tag table grows without limit. Pool those tags with
  their widgets (G4).
- **Colours:** it hard-codes them, which is why dark mode broke. Use the
  palette module (THEME-01).
- **Note header:** it has none. Title and properties live in a header widget
  outside the text view (ED-24).
