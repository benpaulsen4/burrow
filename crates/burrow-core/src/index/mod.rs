//! The in-memory vault index (spec VLT-07, §8, PERF-05).
//!
//! Titles, headings, links, tags and aliases for every note, built from the
//! files on a worker thread and updated per change. Nothing is cached about
//! *resolution*: backlinks, unresolved links and the rest resolve each link
//! through the [`Catalog`] when asked, so a link resolves the moment its
//! target note is created or gets an alias (LINK-05), and a rename or removal
//! can never leave a stale answer.
//!
//! Choices the spec leaves open:
//! - **Large notes** (over `vault::LARGE_NOTE_BYTES`) are not read: they open
//!   read-only or not at all, and a 10 MB parse would stall the whole build.
//!   They count as notes with no info, like unreadable ones.
//! - **Embeds** are links with `embed: true`, found only where the editor
//!   renders them: a standalone `![[x.png]]` or `![](x.png)` line. Inline
//!   image syntax is shown as text (ED-07) and isn't a link. Remote images are
//!   not links at all. A missing embed is an unresolved link.
//! - **Self links** (`[[Self]]`, `[](#heading)`) are never backlinks, but
//!   `linking_notes` includes the note itself, since rewriting its own links
//!   is part of a rename.
//! - **Auto links** (bare URLs) are web links: not in `links`.
//! - **Headings** keep inline markup as written (`## **Bold**`).
//! - **Tags:** a note's list is the `tags` property first, then inline tags,
//!   deduplicated case-insensitively, a trailing `/` trimmed.
//! - **Snippets** longer than 300 bytes are cut to a window around the link,
//!   with `…` at the cut ends.

pub mod front;

use crate::links::{Catalog, ImageTarget, MdTarget, percent_decode};
use crate::markdown::{self, ImageSource, LinkKind, Range, Src, Style, Widget};
use crate::vault::{LARGE_NOTE_BYTES, is_note_path, reprefix};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::{fs, thread};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    pub line: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub kind: LinkKind,
    /// As `markdown::LinkRef`: a wikilink's target without `#heading` and
    /// `|alias`; a Markdown link's URL as written.
    pub target: String,
    pub heading: Option<String>,
    pub line: i32,
    /// In the source note.
    pub range: Range,
    pub embed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteInfo {
    pub title: String,
    pub headings: Vec<Heading>,
    pub links: Vec<Link>,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backlink {
    pub from: PathBuf,
    pub line: i32,
    pub range: Range,
    /// The linking line, trimmed.
    pub snippet: String,
    /// The link, inside `snippet` (byte offsets).
    pub snippet_range: std::ops::Range<usize>,
}

/// A note's info plus what backlinks need, one entry per `info.links`.
#[derive(Clone, Debug, Default)]
struct Stored {
    info: NoteInfo,
    snippets: Vec<(String, std::ops::Range<usize>)>,
    /// The folded, decoded target of each link (see [`link_key`]), so a query
    /// skips most links without resolving them.
    keys: Vec<String>,
}

/// The names a set of target files answers to: what a link's key must end
/// with (or, for an alias, equal) for the link to possibly resolve to one.
struct Names {
    files: HashSet<String>,
    aliases: HashSet<String>,
}

impl Names {
    fn of(index: &Index, targets: &[&Path]) -> Names {
        let mut n = Names {
            files: HashSet::new(),
            aliases: HashSet::new(),
        };
        for t in targets {
            let name = t
                .file_name()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            n.files.insert(fold(&name));
            if is_note_path(t) {
                n.files.insert(fold(&title_of(t)));
            }
            for a in index.note(t).map_or(&[][..], |i| &i.aliases) {
                n.aliases.insert(fold(a.trim()));
            }
        }
        n
    }

    /// False only when the link can't resolve to any of the targets. An empty
    /// key is a link into its own note, which always needs a full look.
    fn may_match(&self, key: &str) -> bool {
        key.is_empty()
            || self.files.contains(key.rsplit('/').next().unwrap_or(key))
            || self.aliases.contains(key)
    }
}

/// What a link's target is called, folded: the target as the catalog will
/// see it (trimmed; a Markdown URL without its `#fragment` or `?query`, and
/// percent-decoded).
fn link_key(link: &Link) -> String {
    let t = link.target.trim();
    let key = match (link.kind, link.embed) {
        (LinkKind::Wiki, _) => t.to_string(),
        (_, true) => percent_decode(t),
        _ => percent_decode(&t[..t.find(['#', '?']).unwrap_or(t.len())]),
    };
    fold(&key)
}

/// What a link points at right now.
enum Res {
    To(PathBuf),
    Missing,
    /// A web URL: neither a backlink nor unresolved.
    External,
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    catalog: Catalog,
    /// Every file, for folder operations.
    files: BTreeSet<PathBuf>,
    notes: BTreeMap<PathBuf, Stored>,
}

impl Index {
    /// Reads and parses every note in `files` (vault-relative, as
    /// `vault::scan` lists them) under `root`, on as many threads as the
    /// machine has cores. Unreadable, non-UTF-8 and large notes are notes with
    /// no info.
    pub fn build(root: &Path, files: &[PathBuf]) -> Index {
        let threads = thread::available_parallelism().map_or(1, usize::from);
        Self::build_with_threads(root, files, threads)
    }

    /// [`Index::build`] on exactly `threads` threads (at least one).
    pub fn build_with_threads(root: &Path, files: &[PathBuf], threads: usize) -> Index {
        let note_paths: Vec<&PathBuf> = files.iter().filter(|f| is_note_path(f)).collect();
        let threads = threads.clamp(1, note_paths.len().max(1));
        let chunk = note_paths.len().div_ceil(threads).max(1);
        let parsed: Vec<Vec<(PathBuf, Stored)>> = thread::scope(|s| {
            let handles: Vec<_> = note_paths
                .chunks(chunk)
                .map(|paths| {
                    // Generous stacks: the Markdown parser recurses with
                    // the document's nesting.
                    thread::Builder::new()
                        .stack_size(8 << 20)
                        .spawn_scoped(s, move || {
                            paths
                                .iter()
                                .map(|p| ((*p).clone(), read_note(root, p)))
                                .collect::<Vec<_>>()
                        })
                        .expect("spawn index worker")
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("index worker panicked"))
                .collect()
        });
        let mut ix = Index {
            catalog: Catalog::new(files.iter().cloned()),
            files: files.iter().cloned().collect(),
            notes: BTreeMap::new(),
        };
        for (path, stored) in parsed.into_iter().flatten() {
            ix.catalog.set_aliases(&path, stored.info.aliases.clone());
            ix.notes.insert(path, stored);
        }
        ix
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    pub fn note(&self, path: &Path) -> Option<&NoteInfo> {
        self.notes.get(path).map(|s| &s.info)
    }

    /// A created or changed note. Anything that isn't a note is added as a
    /// plain file.
    pub fn update(&mut self, path: &Path, text: &str) {
        if !is_note_path(path) {
            self.add_file(path.to_path_buf());
            return;
        }
        self.catalog.insert(path.to_path_buf());
        self.files.insert(path.to_path_buf());
        let stored = analyze(path, text);
        self.catalog.set_aliases(path, stored.info.aliases.clone());
        self.notes.insert(path.to_path_buf(), stored);
    }

    /// A file that exists: an image, or a note whose text isn't known yet (it
    /// becomes a note with no info, until `update`).
    pub fn add_file(&mut self, path: PathBuf) {
        self.catalog.insert(path.clone());
        self.files.insert(path.clone());
        if is_note_path(&path) && !self.notes.contains_key(&path) {
            let stored = Stored {
                info: NoteInfo {
                    title: title_of(&path),
                    ..NoteInfo::default()
                },
                ..Stored::default()
            };
            self.notes.insert(path, stored);
        }
    }

    /// A file, or a folder and everything under it.
    pub fn remove(&mut self, path: &Path) {
        for f in self.files_under(path) {
            self.catalog.remove(&f);
            self.files.remove(&f);
            self.notes.remove(&f);
        }
    }

    /// A file or a folder moves. Notes keep their info, with a new title; no
    /// link text is rewritten here, so links into the moved files resolve (or
    /// not) by their old text until the caller rewrites and `update`s.
    pub fn rename(&mut self, from: &Path, to: &Path) {
        if from == to {
            return;
        }
        let moving: Vec<(PathBuf, Option<Stored>)> = self
            .files_under(from)
            .into_iter()
            .map(|f| {
                self.catalog.remove(&f);
                self.files.remove(&f);
                let stored = self.notes.remove(&f);
                (f, stored)
            })
            .collect();
        let moved: Vec<(PathBuf, Option<Stored>)> = moving
            .into_iter()
            .filter_map(|(old, stored)| Some((reprefix(&old, from, to)?, stored)))
            .collect();
        // Whatever was at the destination is overwritten.
        for (new, _) in &moved {
            self.remove(new);
        }
        for (new, stored) in moved {
            self.catalog.insert(new.clone());
            self.files.insert(new.clone());
            match (stored, is_note_path(&new)) {
                (Some(mut stored), true) => {
                    stored.info.title = title_of(&new);
                    self.catalog.set_aliases(&new, stored.info.aliases.clone());
                    self.notes.insert(new, stored);
                }
                // A note renamed to another extension is a plain file now.
                (Some(_), false) => {}
                // A file renamed to `.md` is a note we haven't read.
                (None, true) => self.add_file(new),
                (None, false) => {}
            }
        }
    }

    /// LINK-03: every link that resolves to `target`, in path then document
    /// order. A note's links to itself are left out.
    pub fn backlinks(&self, target: &Path) -> Vec<Backlink> {
        let names = Names::of(self, &[target]);
        let mut out = Vec::new();
        for (from, stored) in &self.notes {
            if from == target {
                continue;
            }
            for ((link, (snippet, snippet_range)), key) in stored
                .info
                .links
                .iter()
                .zip(&stored.snippets)
                .zip(&stored.keys)
            {
                if names.may_match(key)
                    && matches!(self.resolve(from, link), Res::To(t) if t == target)
                {
                    out.push(Backlink {
                        from: from.clone(),
                        line: link.line,
                        range: link.range,
                        snippet: snippet.clone(),
                        snippet_range: snippet_range.clone(),
                    });
                }
            }
        }
        out
    }

    /// NOTE-03: whether any other note links to `target`.
    pub fn has_backlinks(&self, target: &Path) -> bool {
        let names = Names::of(self, &[target]);
        self.notes.iter().any(|(from, stored)| {
            from != target
                && stored.info.links.iter().zip(&stored.keys).any(|(l, key)| {
                    names.may_match(key)
                        && matches!(self.resolve(from, l), Res::To(t) if t == target)
                })
        })
    }

    /// The notes with at least one link that resolves to one of `targets`,
    /// in path order. Unlike `backlinks`, a note linking to itself counts.
    pub fn linking_notes(&self, targets: &[PathBuf]) -> Vec<PathBuf> {
        let names = Names::of(
            self,
            &targets.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
        );
        let targets: HashSet<&PathBuf> = targets.iter().collect();
        self.notes
            .iter()
            .filter(|(from, stored)| {
                stored.info.links.iter().zip(&stored.keys).any(|(l, key)| {
                    names.may_match(key)
                        && matches!(self.resolve(from, l), Res::To(t) if targets.contains(&t))
                })
            })
            .map(|(from, _)| from.clone())
            .collect()
    }

    /// LINK-05: `(linking note, target as written)` for every link that
    /// resolves to nothing, once per distinct pair, sorted.
    pub fn unresolved(&self) -> Vec<(PathBuf, String)> {
        let mut out: Vec<(PathBuf, String)> = Vec::new();
        for (from, stored) in &self.notes {
            let mut seen = HashSet::new();
            for link in &stored.info.links {
                if matches!(self.resolve(from, link), Res::Missing)
                    && seen.insert(link.target.as_str())
                {
                    out.push((from.clone(), link.target.clone()));
                }
            }
        }
        out
    }

    /// LINK-04: every tag with the number of notes carrying it, sorted by
    /// name. Names compare case-insensitively and display as first seen (in
    /// path order). `a/b` counts under `a/b` and under `a`.
    pub fn tags(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for stored in self.notes.values() {
            let mut once = HashSet::new();
            for tag in &stored.info.tags {
                let mut end = 0;
                for seg in tag.split('/') {
                    end += seg.len();
                    let prefix = &tag[..end];
                    end += 1;
                    if seg.is_empty() || !once.insert(fold(prefix)) {
                        continue;
                    }
                    counts
                        .entry(fold(prefix))
                        .or_insert_with(|| (prefix.to_string(), 0))
                        .1 += 1;
                }
            }
        }
        counts.into_values().collect()
    }

    /// Every note's path and title, in path order (for autocomplete).
    pub fn titles(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.notes
            .iter()
            .map(|(p, s)| (p.as_path(), s.info.title.as_str()))
    }

    /// `path` itself and every file under it.
    fn files_under(&self, path: &Path) -> Vec<PathBuf> {
        self.files
            .range(path.to_path_buf()..)
            .take_while(|f| f.starts_with(path))
            .cloned()
            .collect()
    }

    fn resolve(&self, from: &Path, link: &Link) -> Res {
        let c = &self.catalog;
        if link.embed {
            let source = match link.kind {
                LinkKind::Wiki => ImageSource::Embed(link.target.clone()),
                _ => ImageSource::Path(link.target.clone()),
            };
            return match c.resolve_image(from, &source) {
                ImageTarget::File(p) => Res::To(p),
                ImageTarget::Missing(_) => Res::Missing,
                ImageTarget::Remote(_) => Res::External,
            };
        }
        match link.kind {
            LinkKind::Wiki if link.target.trim().is_empty() => Res::To(from.to_path_buf()),
            LinkKind::Wiki => match c.resolve_wiki(from, &link.target) {
                Some(r) => Res::To(r.path),
                None => Res::Missing,
            },
            _ => match c.resolve_markdown(from, &link.target) {
                MdTarget::Note(p) | MdTarget::File(p) => Res::To(p),
                MdTarget::Missing(_) => Res::Missing,
                MdTarget::Web(_) => Res::External,
            },
        }
    }
}

/// The title: the file stem, as in the tree.
fn title_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// NFC, then lowercase (the catalog's folding).
fn fold(s: &str) -> String {
    s.nfc().flat_map(char::to_lowercase).collect()
}

/// A note read from disk; no info when it can't be read.
fn read_note(root: &Path, rel: &Path) -> Stored {
    let abs = root.join(rel);
    let text = fs::metadata(&abs)
        .ok()
        .filter(|m| m.len() <= LARGE_NOTE_BYTES)
        .and_then(|_| fs::read(&abs).ok())
        .and_then(|b| String::from_utf8(b).ok());
    match text {
        Some(text) => analyze(rel, &text),
        None => Stored {
            info: NoteInfo {
                title: title_of(rel),
                ..NoteInfo::default()
            },
            ..Stored::default()
        },
    }
}

/// Parses one note.
fn analyze(path: &Path, text: &str) -> Stored {
    let model = markdown::parse(text);
    let src = Src::new(text);
    let front = front::read(text);

    let mut headings = Vec::new();
    for (style, r) in &model.styles {
        if let Style::Heading(level) = style
            && let Some(h) = heading(&src, *level, *r)
        {
            headings.push(h);
        }
    }

    let mut links: Vec<Link> = Vec::new();
    for l in &model.links {
        if l.kind == LinkKind::Auto {
            continue;
        }
        links.push(Link {
            kind: l.kind,
            target: l.target.clone(),
            heading: l.heading.clone(),
            line: l.range.start.line,
            range: l.range,
            embed: false,
        });
    }
    for w in &model.widgets {
        let Widget::Image {
            element, source, ..
        } = w
        else {
            continue;
        };
        let (kind, target) = match source {
            ImageSource::Embed(n) => (LinkKind::Wiki, n),
            ImageSource::Path(p) => (LinkKind::Markdown, p),
            ImageSource::Remote(_) => continue,
        };
        let range = model.elements[*element].range;
        links.push(Link {
            kind,
            target: target.clone(),
            heading: None,
            line: range.start.line,
            range,
            embed: true,
        });
    }
    links.sort_by_key(|l| l.range.start);

    let snippets = links.iter().map(|l| snippet(&src, l.range)).collect();
    let keys = links.iter().map(link_key).collect();

    let mut tags: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    let inline = model.tags.iter().map(|t| t.name.as_str());
    for t in front.tags.iter().map(String::as_str).chain(inline) {
        let t = t.trim_end_matches('/');
        if !t.is_empty() && seen.insert(fold(t)) {
            tags.push(t.to_string());
        }
    }

    Stored {
        info: NoteInfo {
            title: title_of(path),
            headings,
            links,
            tags,
            aliases: front.aliases,
        },
        snippets,
        keys,
    }
}

/// A heading's text, from its style range (ATX: from the `#`s; setext: the
/// first text line).
fn heading(src: &Src, level: u8, r: Range) -> Option<Heading> {
    let line = src.line(r.start.line);
    let rest = line.get(r.start.col.max(0) as usize..)?;
    let text = if rest.starts_with('#') {
        let t = rest.trim_start_matches('#').trim();
        let open = t.trim_end_matches('#');
        // Closing hashes only count after whitespace.
        if open.len() < t.len() && (open.is_empty() || open.ends_with([' ', '\t'])) {
            open.trim_end()
        } else {
            t
        }
    } else {
        rest.trim()
    };
    Some(Heading {
        level,
        text: text.to_string(),
        line: r.start.line,
    })
}

const SNIPPET_MAX: usize = 300;
const SNIPPET_CONTEXT: usize = 100;

/// The linking line, trimmed, and the link inside it. A long line is cut to a
/// window around the link.
fn snippet(src: &Src, r: Range) -> (String, std::ops::Range<usize>) {
    let line = src.line(r.start.line);
    let lead = line.len() - line.trim_start().len();
    let text = line.trim();
    let clamp = |n: usize| n.min(text.len());
    let a = clamp((r.start.col.max(0) as usize).saturating_sub(lead));
    let b = if r.end.line == r.start.line {
        clamp((r.end.col.max(0) as usize).saturating_sub(lead))
    } else {
        text.len()
    }
    .max(a);
    if text.len() <= SNIPPET_MAX {
        return (text.to_string(), a..b);
    }
    let mut from = a.saturating_sub(SNIPPET_CONTEXT);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let mut to = (b + SNIPPET_CONTEXT).min(text.len());
    while !text.is_char_boundary(to) {
        to -= 1;
    }
    let lead_dots = if from > 0 { "…" } else { "" };
    let trail_dots = if to < text.len() { "…" } else { "" };
    let s = format!("{lead_dots}{}{trail_dots}", &text[from..to]);
    let shift = lead_dots.len();
    (s, a - from + shift..b - from + shift)
}

#[cfg(test)]
mod tests;
