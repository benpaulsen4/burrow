# Burrow

A native GNOME notes app for plain Markdown vaults: Obsidian-style linking
and organisation, rendered live in a single pane. Built with Rust, GTK 4,
libadwaita, GtkSourceView and Relm4.

## Install

From the Flatpak repository:

```
flatpak install --user https://flatpak.benpaulsen.tech/burrow.flatpakref
```

The GNOME runtime comes from Flathub, which the `.flatpakref` names, so Flatpak
fetches it on its own if Flathub is set up. Burrow needs access to your home
folder, because a vault can be any folder in it.

Or download the `.flatpak` bundle for your architecture from the
[releases page](https://github.com/benpaulsen4/burrow/releases) and install it:

```
flatpak install --user --bundle burrow-x86_64.flatpak
```

## Build

You need a Rust toolchain and the GTK 4, libadwaita and GtkSourceView 5
development files.

```
make                   # build the app
make check             # tests and clippy
make flatpak           # build the Flatpak bundle
make container-check   # checks in the pinned build image
make container-fidelity  # the editor fidelity checks under Xvfb, in a container
```

## Project layout

- `docs/superpowers/specs/`: requirements (start here)
- `docs/superpowers/plans/`: implementation roadmap and plans
- `design/`: mockups for every v1 screen, and the icon
- `docs/spike/`: the editor feasibility spike and its findings
- `AGENTS.md`: guide for whoever works on it

Licence: GPL-3.0-or-later.
