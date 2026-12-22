<div align="center">

<img src="data/icons/hicolor/scalable/apps/tech.benpaulsen.Burrow.svg" width="128" alt="">

# Burrow

**Notes for GNOME, in plain Markdown.**

Obsidian-style linking and organisation, rendered live in a single pane.
Your vault is an ordinary folder of `.md` files, and it stays that way.

</div>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="data/screenshots/dark.png">
  <img src="data/screenshots/editor.png" alt="Burrow with a note open: the sidebar shows the vault's folders and tags, and the note shows its properties, a callout, a task list and a table, all rendered in place.">
</picture>

## Features

- **Live rendering in one pane.** Headings, emphasis, links, tables,
  callouts and task lists render as you type. The Markdown syntax shows only
  around the cursor, and there's no split preview.
- **Your files, untouched.** Burrow never rewrites a file you didn't edit.
  What's on disk is exactly what you typed. Edits made in other apps show up
  straight away.
- **Works with Obsidian vaults.** It uses the same `[[wikilinks]]`, aliases,
  heading links, callouts, front matter and property types, so an existing
  vault opens and just works.
- **Links that keep up.** Backlinks for every note, autocomplete as you type
  `[[`, and links rewritten across the vault when you rename or move a note.
- **Typed properties.** Edit front matter as text, lists, numbers,
  checkboxes, dates and times. Edits touch only the lines they change.
- **Find anything.** A quick switcher (<kbd>Ctrl</kbd>+<kbd>O</kbd>),
  full-text search across the vault (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd>),
  a tag filter, and find in note.
- **Writing helpers.** An insert menu (type `/` on a blank line), table
  editing with <kbd>Tab</kbd>, callouts, list continuation, formatting
  shortcuts, pasted and dropped images, spell check and code highlighting.
- **A proper GNOME app.** Built with GTK 4 and libadwaita. It follows the
  system's light or dark style, adapts down to phone width, and moves
  trashed notes to the desktop trash, with Undo.

Organisation is optional: folders, links, tags and properties are all there
when you want them, and a note can just as well be a loose file at the vault
root.

<table>
  <tr>
    <td width="66%"><img src="data/screenshots/search.png" alt="Searching the vault for “backup”, with matches highlighted in the sidebar and in the note."></td>
    <td width="34%"><img src="data/screenshots/narrow.png" alt="The same note in a narrow window, with the properties folded into a summary line."></td>
  </tr>
  <tr>
    <td align="center">Full-text search</td>
    <td align="center">Narrow windows</td>
  </tr>
</table>

## Install

Burrow is a Flatpak, for x86_64 and arm64. Install it from its Flatpak
repository:

```
flatpak install --user https://flatpak.benpaulsen.tech/burrow.flatpakref
```

The GNOME runtime comes from Flathub, which the `.flatpakref` names, so
Flatpak fetches it on its own if Flathub is set up. Updates arrive through
GNOME Software or `flatpak update`.

You can also download the `.flatpak` bundle for your architecture from the
[releases page](https://github.com/benpaulsen4/burrow/releases) and install
it:

```
flatpak install --user --bundle burrow-x86_64.flatpak
```

Burrow needs access to your home folder, because a vault can be any folder
in it.

## Not in this version

Sync, accounts, plugins, a graph view, and several vaults open at once.
Footnotes, Mermaid diagrams, maths, note embeds (`![[Note]]`) and block
references show as plain text: never mangled, never hidden.

## Build from source

Burrow is written in Rust (edition 2024), with Relm4, GTK 4.24,
libadwaita 1.10, GtkSourceView 5.22 and libspelling, and needs the GNOME 51
platform. Building it on the host needs:

- Rust (stable)
- the development files for GTK 4, libadwaita, GtkSourceView 5 and
  libspelling
- `desktop-file-utils`, `appstream` and `gettext`

```
make                     # build the app
make check               # tests, clippy and the packaging checks
make install             # install under /usr/local (PREFIX= to change)
```

Or skip the setup and use the pinned build image (needs Podman):

```
make container-check     # build and run the checks in the image
make container-fidelity  # the editor's fidelity checks under Xvfb
make container-ui        # those, plus the layout and accessibility checks
```

To build the Flatpak, install `flatpak-builder` and these from Flathub, then
run `make flatpak`:

```
flatpak install --user flathub org.gnome.Sdk//51 org.gnome.Platform//51 org.freedesktop.Sdk.Extension.rust-stable//26.08
```

## How it's made

Burrow was specified before it was built, and the design documents are in
the repository:

| Path | What it is |
|---|---|
| [`docs/superpowers/specs/`](docs/superpowers/specs/) | The v1 requirements and their decision log |
| [`docs/superpowers/plans/`](docs/superpowers/plans/) | The milestone roadmap, and a detailed plan for each milestone with notes on how it was built |
| [`design/`](design/) | Mockups of every v1 screen, and the icon |
| [`docs/spike/`](docs/spike/) | The spike that proved live rendering in GtkSourceView, and its findings |
| [`crates/burrow-core/`](crates/burrow-core/) | The Markdown model, links, properties, search and file I/O, with no GTK |
| [`crates/burrow/`](crates/burrow/) | The GTK app and the live editor |
| [`AGENTS.md`](AGENTS.md) | How to work on Burrow, for people and coding agents |

Most of the code was written by AI coding agents working from the spec and
plans, with every milestone tested and reviewed before it was merged.

## Licence

Burrow is free software, released under the
[GNU General Public License, version 3 or later](COPYING).
