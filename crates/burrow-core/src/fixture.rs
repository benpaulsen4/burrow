//! Generated notes for the editor's fidelity checks and benchmarks
//! (spec §6.2, TEST-02, TEST-03), and the PERF-05 vault.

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

/// A note of `blocks` python code blocks of `block_lines` dense lines each
/// (3 lines repeat: a def with a type, a comment, a return with a string
/// and a number), with headings and filler between them. The code
/// highlighting stress case (ED-20): `code_note(60, 138)` is about 11,000
/// lines.
pub fn code_note(blocks: usize, block_lines: usize) -> String {
    let unit = "def total(xs: list[int]) -> int:\n    # sum them\n    return sum(x * 2 for x in xs) + 12  # done\n";
    let mut out = String::new();
    for i in 0..blocks {
        out.push_str(&format!(
            "## Part {i}\n\nSome text about part {i} with **bold** text.\n\n```python\n"
        ));
        for _ in 0..block_lines / 3 {
            out.push_str(unit);
        }
        out.push_str("```\n\n");
        out.push_str(&"Filler paragraph.\n\n".repeat(20));
    }
    out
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

/// SplitMix64: a small deterministic generator, so a seed always writes the
/// same vault on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `0..n` (`n > 0`).
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// Uniform in `lo..=hi`.
    fn between(&mut self, lo: usize, hi: usize) -> usize {
        lo + self.below(hi - lo + 1)
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

const WORDS: [&str; 48] = [
    "router",
    "server",
    "backup",
    "snapshot",
    "network",
    "garden",
    "recipe",
    "flour",
    "kitchen",
    "project",
    "meeting",
    "budget",
    "travel",
    "ticket",
    "reading",
    "chapter",
    "journal",
    "idea",
    "draft",
    "review",
    "update",
    "config",
    "container",
    "service",
    "storage",
    "monitor",
    "light",
    "season",
    "morning",
    "evening",
    "weekly",
    "plan",
    "task",
    "list",
    "note",
    "link",
    "folder",
    "vault",
    "search",
    "index",
    "query",
    "result",
    "table",
    "sheet",
    "report",
    "summary",
    "audit",
    "habit",
];
const TOP_FOLDERS: [&str; 6] = [
    "Projects",
    "Journal",
    "Reference",
    "Recipes",
    "Work",
    "Archive",
];
const TAGS: [&str; 24] = [
    "homelab",
    "todo",
    "todo/later",
    "idea",
    "project/alpha",
    "project/beta",
    "project/beta/ui",
    "Recipe",
    "recipe/dessert",
    "journal",
    "work/meeting",
    "work/Review",
    "Reading",
    "reading/book",
    "linux",
    "Linux",
    "podman",
    "backup",
    "travel",
    "budget",
    "habit",
    "draft",
    "review",
    "garden",
];
const IMAGE_COUNT: usize = 12;

/// Where each fixture note goes: its folder and stem. Every 25th note shares
/// one of 8 names with its peers (so the same name sits in several folders),
/// and every 10th has an alias.
fn fixture_notes(n: usize, rng: &mut Rng) -> Vec<(std::path::PathBuf, String)> {
    let mut taken = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut folder = std::path::PathBuf::new();
        // Depth 0 to 3 below a top folder; deeper is rarer.
        let depth = [0, 1, 1, 2, 2, 2, 3][rng.below(7)];
        if depth > 0 || rng.below(10) > 0 {
            folder.push(*rng.pick(&TOP_FOLDERS));
        }
        for level in 1..=depth {
            folder.push(format!("Topic {}", rng.below(4 + level * 3)));
        }
        let stem = if i % 25 == 3 {
            format!("Shared {}", (i / 25) % 8)
        } else {
            format!(
                "{} {} {}",
                WORDS[i % WORDS.len()],
                WORDS[(i / 7) % WORDS.len()],
                i
            )
        };
        let mut path = folder.join(format!("{stem}.md"));
        while !taken.insert(path.clone()) {
            folder.push("More");
            path = folder.join(format!("{stem}.md"));
        }
        out.push((path, stem));
    }
    out
}

/// A paragraph of filler of about `target` bytes.
fn filler(rng: &mut Rng, target: usize) -> String {
    let mut s = String::new();
    while s.len() < target {
        let words = rng.between(8, 14);
        for k in 0..words {
            if k > 0 {
                s.push(' ');
            }
            s.push_str(rng.pick(&WORDS));
        }
        s.push_str(". ");
    }
    s.trim_end().to_string()
}

/// Writes a deterministic vault of `notes` notes into `dir` (PERF-05, spec
/// §6.2): 80% of notes are 1 to 3 KB, 19% are 10 to 50 KB and 1% are 200 KB
/// to 1 MB, in nested folders, with `attachments/` images. The notes hold
/// wikilinks (some to names that exist in several folders, some to nothing,
/// some with headings or aliases, some by folder path), Markdown links,
/// image embeds, inline tags and front matter with `aliases` and `tags`.
/// The same `(notes, seed)` always writes the same bytes.
pub fn write_fixture_vault(dir: &Path, notes: usize, seed: u64) -> io::Result<()> {
    let mut rng = Rng(seed);
    let all = fixture_notes(notes, &mut rng);
    fs::create_dir_all(dir.join("attachments"))?;
    for k in 0..IMAGE_COUNT {
        fs::write(dir.join(format!("attachments/pic{k}.png")), PIXEL_PNG)?;
    }
    for (i, (path, stem)) in all.iter().enumerate() {
        // Exact mix: 1 in 100 large, 19 in 100 medium, the rest small.
        let (lo, hi, para, link_odds) = match i % 100 {
            37 => (200 * 1024, 1024 * 1024, 600, 8),
            38..=56 => (10 * 1024, 50 * 1024, 500, 2),
            _ => (1024, 3 * 1024, 400, 1),
        };
        let target = rng.between(lo, hi);
        let mut text = String::new();
        let has_alias = i % 10 == 0;
        if has_alias || rng.below(10) < 3 {
            text.push_str("---\nstatus: Draft\n");
            if has_alias {
                text.push_str(&format!("aliases: [Alias {i}]\n"));
            }
            if rng.below(2) == 0 {
                let (a, b) = (rng.pick(&TAGS), rng.pick(&TAGS));
                text.push_str(&format!("tags: [{a}, {b}]\n"));
            }
            text.push_str("---\n");
        }
        text.push_str(&format!("# {stem}\n\n"));
        let mut section = 0;
        while text.len() < target {
            let mut chunk = String::new();
            if rng.below(6) == 0 {
                section += 1;
                chunk.push_str(&format!("## Section {section}\n\n"));
            }
            chunk.push_str(&filler(&mut rng, para));
            // Large notes carry few links per byte.
            if rng.below(link_odds) == 0 {
                for _ in 0..rng.between(1, 3) {
                    chunk.push(' ');
                    chunk.push_str(&decoration(&mut rng, &all, path, notes));
                }
            }
            chunk.push_str("\n\n");
            if rng.below(40) == 0 {
                chunk.push_str(&format!("![[pic{}.png]]\n\n", rng.below(IMAGE_COUNT)));
            }
            if rng.below(60) == 0 {
                let pic = std::path::PathBuf::from(format!(
                    "attachments/pic{}.png",
                    rng.below(IMAGE_COUNT)
                ));
                let url = crate::links::markdown_url(path, &pic);
                chunk.push_str(&format!("![]({url})\n\n"));
            }
            // Never past the top of the note's size class.
            if text.len() + chunk.len() > hi {
                break;
            }
            text.push_str(&chunk);
        }
        let full = dir.join(path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(full, text)?;
    }
    Ok(())
}

/// One inline link or tag.
fn decoration(
    rng: &mut Rng,
    all: &[(std::path::PathBuf, String)],
    from: &Path,
    notes: usize,
) -> String {
    let j = rng.below(notes);
    let (target, stem) = &all[j];
    match rng.below(12) {
        0..=3 => format!("[[{stem}]]"),
        4 => format!("[[{stem}|see {}]]", rng.pick(&WORDS)),
        5 => format!("[[{stem}#Section {}]]", rng.between(1, 3)),
        6 => format!("[[{}]]", target.with_extension("").to_string_lossy()),
        7 | 8 => format!(
            "[{}]({})",
            rng.pick(&WORDS),
            crate::links::markdown_url(from, target)
        ),
        9 => format!("[[Missing {}]]", rng.below(500)),
        10 => format!("[[Alias {}]]", rng.below(notes.div_ceil(10).max(1)) * 10),
        _ => format!("#{}", rng.pick(&TAGS)),
    }
}

/// Ends a test that cannot run in this environment (no display, no portal).
/// With `BURROW_STRICT_TESTS` set (CI, `make container-check`) the skip is a
/// failure; otherwise it prints why to stderr and returns, and the caller
/// returns straight after.
pub fn skip_test(reason: &str) {
    if std::env::var_os("BURROW_STRICT_TESTS").is_some() {
        panic!("test cannot run here: {reason}");
    }
    eprintln!("skipped: {reason}");
}

#[cfg(test)]
mod vault_tests {
    use super::*;
    use crate::index::Index;
    use crate::vault;
    use std::collections::HashMap;

    fn files(dir: &Path) -> Vec<(std::path::PathBuf, bool)> {
        let mut v: Vec<_> = vault::scan(dir)
            .unwrap()
            .into_iter()
            .filter(|e| e.kind != vault::EntryKind::Folder)
            .map(|e| {
                (
                    e.path.clone(),
                    matches!(e.kind, vault::EntryKind::Note { .. }),
                )
            })
            .collect();
        v.sort();
        v
    }

    #[test]
    fn fixture_vault_is_deterministic_and_seeded() {
        let (a, b, c) = (
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
        );
        write_fixture_vault(a.path(), 120, 7).unwrap();
        write_fixture_vault(b.path(), 120, 7).unwrap();
        write_fixture_vault(c.path(), 120, 8).unwrap();
        let (fa, fb, fc) = (files(a.path()), files(b.path()), files(c.path()));
        assert_eq!(fa, fb);
        assert_ne!(fa, fc);
        for (p, _) in &fa {
            assert_eq!(
                fs::read(a.path().join(p)).unwrap(),
                fs::read(b.path().join(p)).unwrap(),
                "{p:?}"
            );
        }
    }

    #[test]
    fn fixture_vault_follows_the_spec_mix() {
        let dir = tempfile::tempdir().unwrap();
        write_fixture_vault(dir.path(), 500, 1).unwrap();
        let notes: Vec<_> = files(dir.path()).into_iter().filter(|(_, n)| *n).collect();
        assert_eq!(notes.len(), 500);
        let sizes: Vec<u64> = notes
            .iter()
            .map(|(p, _)| fs::metadata(dir.path().join(p)).unwrap().len())
            .collect();
        let small = sizes
            .iter()
            .filter(|&&s| (1024..=3 * 1024).contains(&s))
            .count();
        let medium = sizes
            .iter()
            .filter(|&&s| (10 * 1024..=50 * 1024).contains(&s))
            .count();
        let large = sizes
            .iter()
            .filter(|&&s| (200 * 1024..=1024 * 1024).contains(&s))
            .count();
        assert_eq!((small, medium, large), (400, 95, 5));
        // The whole of each range is used, not just its middle.
        let smalls: Vec<u64> = sizes.iter().copied().filter(|&s| s <= 3 * 1024).collect();
        assert!(smalls.iter().max().unwrap() > &2800 && smalls.iter().min().unwrap() < &1400);
        assert!(sizes.iter().max().unwrap() > &400_000);
        assert!(notes.iter().any(|(p, _)| p.components().count() >= 4));
        assert!(
            files(dir.path())
                .iter()
                .any(|(p, _)| p.starts_with("attachments"))
        );
    }

    #[test]
    fn fixture_vault_has_every_kind_of_link() {
        let dir = tempfile::tempdir().unwrap();
        write_fixture_vault(dir.path(), 300, 1).unwrap();
        let all = files(dir.path());
        let paths: Vec<_> = all.iter().map(|(p, _)| p.clone()).collect();
        let ix = Index::build(dir.path(), &paths);
        assert!(!ix.unresolved().is_empty(), "unresolved links");
        assert!(
            ix.tags().iter().any(|(t, _)| t.contains('/')),
            "nested tags"
        );
        let mut names: HashMap<String, usize> = HashMap::new();
        let mut aliases = 0;
        let (mut wiki, mut md, mut embeds, mut headings) = (0, 0, 0, 0);
        for (p, _) in all.iter().filter(|(_, n)| *n) {
            let info = ix.note(p).unwrap();
            *names.entry(info.title.clone()).or_default() += 1;
            aliases += info.aliases.len();
            for l in &info.links {
                match l.kind {
                    crate::markdown::LinkKind::Wiki => wiki += 1,
                    _ => md += 1,
                }
                embeds += usize::from(l.embed);
                headings += usize::from(l.heading.is_some());
            }
        }
        assert!(names.values().any(|&n| n > 1), "ambiguous names");
        assert!(aliases > 0 && wiki > 0 && md > 0 && embeds > 0 && headings > 0);
        // Some note is linked to through one of its aliases.
        let via_alias = all.iter().any(|(p, n)| {
            *n && ix.note(p).unwrap().links.iter().any(|l| {
                ix.catalog()
                    .resolve_wiki(p, &l.target)
                    .is_some_and(|r| r.via_alias)
            })
        });
        assert!(via_alias);
        // Images are real files that embeds resolve to.
        let pic = paths.iter().find(|p| p.starts_with("attachments")).unwrap();
        assert!(ix.has_backlinks(pic));
    }
}
