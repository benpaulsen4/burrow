# Working on Burrow

- **Spec first.** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` is
  the source of truth; requirement IDs (`ED-04`, `VLT-08`, …) are used in
  code, tests and commits. If it's wrong or silent on anything the user would
  see, or that risks data, ask the maintainer instead of guessing, and record
  the decision in its §20 decision log in the same commit.
- **Before touching the editor,** read `docs/spike/FINDINGS.md`,
  `docs/editor-notes.md` and spec §6.1: the GTK sharp edges it works around.
- **Layout, spacing and copy follow `design/mockups/`** (board IDs in spec
  §19). GNOME HIG wins only on platform conventions; note that in the PR.
- **Declare static UI with Relm4's `view!`.** Hand-built GTK only for dynamic
  parts (a widget per note, a list over a model).
- **Tests:** TDD for `burrow-core`. Editor changes need the fidelity harness
  (`make container-fidelity`). `make check` must pass, clippy included.
- **Running the app:** only in the Xvfb container (`tools/xvfb/app.sh`,
  `tools/xvfb/run.sh`), never on a desktop session. Look at the screenshots
  it takes. Feel, dark mode and accessibility need a person: write a
  checklist.
- **Git:** a branch and PR per change; commit messages name requirement IDs.
  Don't push to `main`, merge, tag or publish unless the maintainer asks.
  Substantial work gets a plan in `docs/superpowers/plans/` first, ending
  with an "As built" section.
