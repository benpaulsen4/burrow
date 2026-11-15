# Working on Burrow: guide for implementing agents

Burrow is a native GNOME notes app for plain Markdown vaults (Rust, Relm4,
GTK 4, libadwaita, GtkSourceView 5). This repository starts as a **work
package**: a spec, a plan, design assets and a spike. Your job is to build v1
from it.

## Read these first, in order

1. `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`: the
   requirements. The source of truth. Requirement IDs (`ED-04`, `VLT-08`, …)
   are referenced everywhere.
2. `docs/superpowers/plans/2026-11-08-burrow-v1.md`: the milestone roadmap,
   and the detailed plan for milestone 1.
3. `docs/spike/FINDINGS.md`: what the editor spike proved, and the GTK sharp
   edges. Skipping this will cost you days. The spike's code in
   `docs/spike/src/` is a working reference for the editor technique.
4. `design/mockups/*.png`: every v1 screen. Board IDs are mapped to
   requirements in spec §19. `R1`/`R2` are the editor element reference.

## How to work

- **One milestone at a time,** in roadmap order.
  - Milestone 1 is planned in full.
  - At the start of each later milestone, expand its outline into a detailed
    plan (the `superpowers:writing-plans` skill, same format as milestone 1),
    commit it to `docs/superpowers/plans/`, then execute it.
- **Branches:** work on a branch per milestone (`m1-core`, `m2-editor`, …) off
  `main`. Ben reviews and merges. Don't push, tag or merge to `main` yourself
  unless Ben asks.
- **Test-driven development** for everything in `burrow-core`.
  - **Editor tests:** use the headless fidelity and benchmark harness (spec
    §17).
  - **Commits:** commit after each task. The message names the requirement
    IDs it implements, e.g. `feat(core): wikilink markers (ED-07)`.
- **If the spec is wrong or silent:** stop and ask Ben rather than guessing on
  anything that changes behaviour the user sees, or risks data. Record the
  decision in the spec's decision log (§20) in the same commit as the code.
- **Follow the mockups for layout, spacing and copy.** GNOME HIG wins over the
  mockups only on platform conventions (for example how a widget behaves);
  note any such deviation in the PR.
- **Declare static UI with Relm4's `view!`** (`#[relm4::component]`). Window
  shells, menus and status pages are declared; hand-built GTK is only for
  genuinely dynamic parts (a widget made per note, a list over a model).

## Rules for this machine (Ben's desktop)

- **Never launch a GUI build on Ben's desktop session and then kill it**
  (`timeout 3 ./burrow`, `kill`, …). That crashed gnome-shell and logged him
  out. For anything that needs a window, use an isolated display:
  - build and run inside a throwaway Podman container with Xvfb
    (`docs/spike/scripts/` has working scripts and a `Containerfile` that adds
    GtkSourceView, xdotool and ImageMagick to a GTK build image)
  - drive the app with `xdotool` clicks. Keyboard input doesn't arrive without
    a window manager, so drive key-dependent behaviour by emitting the
    relevant GTK signals from a test mode, as the spike's `--nav` does
  - capture screenshots with `import` and look at them.
- **Ben runs the app himself** for feel, dark mode, narrow windows and
  accessibility. Ask him to at each milestone's checklist.
- Ben's shell is fish. When you give him commands, write `$HOME`, not `~`,
  inside `VAR=value` assignments.
- Projects live in `~/source/`.

## Definition of done for a milestone

- All tasks committed; `cargo test --workspace` passes; `cargo clippy
  --workspace -- -D warnings` is clean.
- The relevant fidelity and benchmark checks pass under Xvfb.
- The milestone's manual checklist (in the plan) has been handed to Ben, and
  any problems he reports have been fixed or logged.
- The plan's checkboxes are ticked, and any deviation from the plan or spec
  is noted in an "As built" section at the end of that milestone's plan.
