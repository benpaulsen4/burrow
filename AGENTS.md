# Working on Burrow

Burrow is a native GNOME notes app for plain Markdown vaults (Rust, Relm4,
GTK 4, libadwaita, GtkSourceView 5). Version 1 is built: nine milestones,
each with its own plan, and released as a Flatpak. This guide is for anyone
changing it, person or coding agent.

## Read these first

1. `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`: the
   requirements, and the source of truth. Requirement IDs (`ED-04`,
   `VLT-08`, …) are used everywhere. §20 is the decision log: what was
   decided when the spec was silent, and why.
2. `docs/superpowers/plans/2026-11-08-burrow-v1.md`: the roadmap. Each
   milestone has its own plan in the same folder, ending in an "As built"
   section with how it differs from the plan and its known limits. Read the
   plan for the area you're changing.
3. Before touching the editor: `docs/spike/FINDINGS.md` and
   `docs/editor-notes.md`, then spec §6.1. They list the GTK sharp edges the
   live editor works around. Skipping them will cost you days.
4. `design/mockups/*.png`: every v1 screen. Board IDs are mapped to
   requirements in spec §19. `R1`/`R2` are the editor element reference.

## Layout

- `crates/burrow-core/`: pure Rust, no GTK. The Markdown model, titles,
  links and their rewriting, front matter, the vault index, search, trash and
  safe file I/O. Everything here is unit-tested.
- `crates/burrow/`: the GTK/Relm4 app.
  - `src/editor/`: the live editor.
  - `src/app/`: windows, the sidebar, dialogs and the services behind them.
  - `src/dev/`: developer modes for headless testing (`--fidelity`,
    `--bench`, `--nav`, layout and accessibility checks).
- `data/`: the desktop file, metainfo, GSettings schema, icons and
  screenshots.
- `packaging/`: the install and version checks, the pinned CI build image,
  and the Flatpak manifest and repository scripts.
- `tools/xvfb/`: scripts that build and drive the app in a throwaway Podman
  container with Xvfb.

## How to work

- **Branches:** work on a branch off `main`, one per piece of work. Ben
  reviews and merges. Don't push to `main`, merge, tag or publish a release
  yourself unless Ben asks.
- **Plan substantial work first:** write a plan with the
  `superpowers:writing-plans` skill, in the same format as the milestone
  plans, and commit it to `docs/superpowers/plans/` before writing code. End
  it with an "As built" section.
- **Test-driven development** for everything in `burrow-core`.
  - **Editor changes:** cover them with the headless fidelity and benchmark
    harness (spec §17).
- **Commits:** commit after each task. The message names the requirement
  IDs it touches, e.g. `feat(core): wikilink markers (ED-07)`.
- **If the spec is wrong or silent:** stop and ask Ben rather than guessing on
  anything that changes behaviour the user sees, or risks data. Record the
  decision in the spec's decision log (§20) in the same commit as the code.
- **Follow the mockups for layout, spacing and copy.** GNOME HIG wins over the
  mockups only on platform conventions (for example how a widget behaves);
  note any such deviation in the PR.
- **Declare static UI with Relm4's `view!`** (`#[relm4::component]`). Window
  shells, menus and status pages are declared; hand-built GTK is only for
  genuinely dynamic parts (a widget made per note, a list over a model).

## Checks

```
make check               # fmt, clippy, tests, and the packaging checks
make container-check     # the same, in the pinned build image
make container-fidelity  # the editor fidelity checks under Xvfb
```

- **CI:** runs `make container-check` and the fidelity checks on every pull
  request and every push to `main`.
- **Packaging:** a pull request that touches the packaging also builds both
  Flatpaks, without signing or publishing.
- **Releases:** pushing a `v*` tag builds and signs the bundles and drafts a
  release. Publishing the release updates the Flatpak repository.

## Running the app

- **Never launch a GUI build on Ben's desktop session and then kill it**
  (`timeout 3 ./burrow`, `kill`, …). That crashed gnome-shell and logged him
  out. Never launch the installed Flatpak on the host either. For anything
  that needs a window, use the Xvfb container in `tools/xvfb/`:
  - **Developer modes:** `tools/xvfb/run.sh --fidelity FILE` (and `--bench`,
    `--nav`) runs one headless and prints its report.
  - **The real app:** `tools/xvfb/app.sh NAME "ACTIONS" VAULT` runs it on a
    throwaway copy of a vault and drives it with clicks, keys and actions.
    `wshot NAME` saves a screenshot to `shots/`; look at it.
  - **Sample vaults:** `tools/xvfb/vaults/Notes` is the vault the screenshots
    use, and `tools/sample-vault.sh DIR` writes a larger one for testing by
    hand.
- **Ben runs the app himself** for feel, dark mode, narrow windows and
  accessibility. Give him a checklist for anything he should try.
- **Ben's shell is fish.** When you give him commands, write `$HOME`, not
  `~`, inside `VAR=value` assignments.

## Definition of done

- All tasks are committed. `make check` passes, including clippy with
  `-D warnings`.
- The relevant fidelity and benchmark checks pass under Xvfb.
- The work's manual checklist has been handed to Ben, and any problems he
  reports have been fixed or logged.
- The plan's checkboxes are ticked, and any deviation from the plan or the
  spec is noted in its "As built" section.
