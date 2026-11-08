# Burrow design assets

- `mockups/`: every v1 screen, rendered at 1:1 from the design canvas. Board
  IDs (A1, B5, …) match §19 of the spec
  (`docs/superpowers/specs/2026-11-08-burrow-v1-design.md`).
  - A–G are app screens; G are the narrow (phone-width) layouts.
  - R1 and R2 are the editor element reference, light and dark: each element
    rendered, and with the cursor inside. Match the editor against these.
- `generator/`: Python that generates the canvas boards from shared
  libadwaita-style components. `components.py` holds the colour tokens
  (`.t-light` and `.t-dark` in `CSS`), the reference palette for the app's
  own editor colours. To regenerate:

      python3 -I generator/boards.py <canvas project folder>

  The script expects the canvas's `canvas.json` in that folder, and writes one
  `.dc.html` per board.
- `icon/burrow-interim.svg`: the interim app icon (a green notebook with
  rabbit ears). The final icon, and a symbolic variant, are still to come.

The live canvas, private to Ben, is
https://claude.ai/artifact/Xji8eShHimEANbgpHL3Kmt. The PNGs here are the copy
of record for implementation.

Mockups use Inter and JetBrains Mono as web stand-ins for Adwaita Sans and
Adwaita Mono. The app uses the system fonts.
