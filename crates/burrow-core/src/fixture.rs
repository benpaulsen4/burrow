//! Generated notes for the editor's fidelity checks and benchmarks
//! (spec §6.2, TEST-02, TEST-03). The 5,000-note vault generator is
//! milestone 4's.

use std::path::Path;
use std::{fs, io};

/// Front matter, as on board R1.
pub const R1_FRONT_MATTER: &str =
    "---\nstatus: In progress\ntags: [homelab, linux]\ndue: 2026-11-14\nordered parts: true\n---\n";

/// Every element on board R1, in its order, as Markdown. No front matter,
/// so it can be repeated.
pub const R1_BODY: &str = r#"# Heading 1

## Heading 2

### Heading 3

Some **bold**, *italic*, ~~struck~~, ==highlighted== and `inline code`.

[[Network notes]] · [[Network notes|the network notes]] · [[Router manual]] · [Podman docs](https://docs.podman.io)

#homelab #todo/later

- Router
- Server
  - Jellyfin
  - Syncthing

1. Back up
2. Update

- [x] Set up Tailscale
- [ ] Move Jellyfin to Podman

> The best time to make a backup was yesterday.

> [!note] Note
> Jellyfin runs as a rootless container.

> [!tip] Tip
> Use a long passphrase for the restic repository.

> [!warning] Warning
> The router forgets DHCP reservations after updates.

> [!danger] Danger
> Never prune without a fresh snapshot.

```bash
restic snapshots --latest 3
```

| Service  | Port |
|----------|------|
| Jellyfin | 8096 |
| Pi-hole  | 53   |

![Network diagram|380](attachments/network.png)

![[network.png|200]]

![Remote](https://example.com/diagram.png)

---

Backups go to the [[NAS]] every night.

A home server earns its keep slowly. The first month is all setup: picking a router that lets you reserve addresses, finding a drive that does not run hot, and deciding which services are worth the trouble. Most of them are not, and the ones that survive are the boring ones that quietly do their job.

Backups are the part people skip until the day they need one. A copy that lives on the same disk as the original is only a convenience, and a copy you have never restored is only a hope. Write down where each snapshot goes, how often it runs, and how you would get a file back at two in the morning.

Updates deserve the same patience. Read the release notes before you apply anything, take a snapshot first, and change one thing at a time. When something breaks, the list of what you touched last is the shortest road to the cause.
"#;

/// Space around headings, blocks and widgets, including a fence directly
/// after a heading or quote (§6.1 G11), and an image after a heading. It
/// ends with a code block and the empty last line after it (§6.1 G14), and
/// has an empty code block mid-note (ED-08).
pub const SPACING_NOTE: &str = "Intro paragraph.

## Heading then fence
```sh
echo one
```

Text after the first block.

> quote then fence
```sh
echo two
```

Text after the second block.

## Heading then paragraph
Plain line right after the heading.

## Heading then image
![alt](network.png)

> ![alt](network.png)

Closing paragraph.

A long highlight that wraps: ==the router forgets its DHCP reservations after every firmware update, so check the lease table and write the addresses down before you apply it== and then a tag #homelab and `some code` after it.

Punctuation: (`code`) and #tag, then `a`,`b` and (#tag).

- [ ] `code` first on a task
- [x] #tag first on a done task

**b**`c` and `d`**e** and #t*f*

> `code` first in a quote

An empty code block:
```
```
After the empty block.

```sh
echo last
```
";

/// Notes ending in a quote and in a callout, then the empty last line: their
/// last line holds hidden text, so the space after them can't go below it
/// (§6.1 G11, G14).
pub const EOF_QUOTE_NOTE: &str = "Intro paragraph.\n\n> quoted line\n> second line\n";
pub const EOF_CALLOUT_NOTE: &str = "Intro paragraph.\n\n> [!note] Title\n> body text\n";

/// The R1 reference note: front matter, then every R1 element once.
pub fn r1_note() -> String {
    format!("{R1_FRONT_MATTER}{R1_BODY}")
}

/// A note of exactly `lines` lines (`lines - 1` line breaks): R1's front
/// matter, then R1's body repeated (PERF-01's 5,000-line fixture).
pub fn long_note(lines: usize) -> String {
    let mut s = build(|_, newlines| newlines >= lines);
    // Cut just before the `lines`-th line break.
    if let Some((cut, _)) = s.match_indices('\n').nth(lines.saturating_sub(1)) {
        s.truncate(cut);
    }
    s
}

/// A note of at least `bytes` bytes, built the same way (PERF-03's 1 MB
/// fixture).
pub fn sized_note(bytes: usize) -> String {
    build(|s, _| s.len() >= bytes)
}

/// Front matter, then body lines (a blank line between copies, so a table
/// or list never runs into the next copy), until `done(text, newlines)`.
fn build(done: impl Fn(&str, usize) -> bool) -> String {
    let mut s = String::from(R1_FRONT_MATTER);
    let body = R1_BODY.split_inclusive('\n').chain(std::iter::once("\n"));
    // Every body piece ends with exactly one line break.
    for (newlines, line) in (s.matches('\n').count()..).zip(body.cycle()) {
        if done(&s, newlines) {
            break;
        }
        s.push_str(line);
    }
    s
}

/// A valid 1x1 PNG (for the test vault's `attachments/pic.png`).
const PIXEL_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xFF, 0xFF, 0x3F,
    0x00, 0x05, 0xFE, 0x02, 0xFE, 0xA7, 0x35, 0x81, 0x84, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// Write Ben's checklist vault into `dir` (M3 manual checks): folders, natural
/// sort names, the R1 and long notes, awkward encodings, a note over the
/// large-note limit, symlinks and hidden entries. Deterministic.
pub fn write_test_vault(dir: &Path) -> io::Result<()> {
    let w = |rel: &str, body: &[u8]| -> io::Result<()> {
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(p, body)
    };
    fs::create_dir_all(dir.join("Empty folder"))?;
    w(
        "Projects/Plan.md",
        b"# Plan\n\nSee [[Network]] and [[Pancakes]].\n",
    )?;
    w(
        "Projects/Homelab/Network.md",
        b"# Network\n\n- router\n- switch\n",
    )?;
    w(
        "Recipes/Pancakes.md",
        b"# Pancakes\n\n- [ ] flour\n- [ ] eggs\n",
    )?;
    for name in ["Note 1", "Note 2", "Note 10", "apple", "Banana"] {
        w(&format!("{name}.md"), format!("# {name}\n").as_bytes())?;
    }
    w("R1 reference.md", r1_note().as_bytes())?;
    w("Long note.md", long_note(5000).as_bytes())?;
    w("CRLF.md", b"# CRLF\r\n\r\nSecond line.\r\n")?;
    w(
        "BOM.md",
        b"\xEF\xBB\xBF# BOM\n\nStarts with a byte order mark.\n",
    )?;
    w(
        "No trailing newline.md",
        b"# No trailing newline\n\nLast line",
    )?;
    w("Not UTF-8.md", &[0xFF, 0xFE])?;
    w(
        "Unicode \u{2014} \u{2713} caf\u{e9}.md",
        "# Caf\u{e9} \u{2713}\n".as_bytes(),
    )?;
    w(".obsidian/app.json", b"{}\n")?;
    w("attachments/pic.png", PIXEL_PNG)?;

    // Huge.md: one byte over the large-note limit, of generated text.
    let want = 10 * 1024 * 1024 + 1;
    let line = "Huge note, generated filler text.\n";
    let mut huge = line.repeat(want / line.len() + 1).into_bytes();
    huge.truncate(want);
    w("Huge.md", &huge)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("Projects/Plan.md", dir.join("Plan link.md"))?;
        symlink("Recipes", dir.join("Recipes link"))?;
    }
    Ok(())
}
