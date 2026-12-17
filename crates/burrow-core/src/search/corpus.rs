//! The corpus (PERF-05): every note's text, kept once, and the note reader.

use super::body::Body;
use super::fold::fold_str;
use super::{Query, Results, note_result};
use crate::vault::{LARGE_NOTE_BYTES, is_note_path, reprefix};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, thread};

/// One note as search keeps it.
#[derive(Debug, Default)]
pub(super) struct Note {
    pub(super) title: String,
    pub(super) title_folded: String,
    pub(super) body: Body<'static>,
}

impl Note {
    fn title_only(path: &Path) -> Note {
        let title = crate::title::of_path(path);
        Note {
            title_folded: fold_str(&title),
            title,
            ..Note::default()
        }
    }

    fn new(path: &Path, text: String) -> Note {
        let mut note = Note::title_only(path);
        if text.len() as u64 <= LARGE_NOTE_BYTES {
            note.body = Body::new(Cow::Owned(text), false);
        }
        note
    }

    fn heap_size(&self) -> usize {
        self.title.capacity() + self.title_folded.capacity() + self.body.heap_size()
    }
}

/// Every note's text, for search. Lives on a worker thread.
#[derive(Default)]
pub struct Corpus {
    pub(super) notes: BTreeMap<PathBuf, Note>,
}

impl Corpus {
    /// Reads every note in `notes` (vault-relative) under `root`, in parallel
    /// like `Index::build`. Notes over `vault::LARGE_NOTE_BYTES`, unreadable
    /// or not UTF-8 are searchable by title only. Other files are left out.
    pub fn build(root: &Path, notes: &[PathBuf]) -> Corpus {
        let paths: Vec<&PathBuf> = notes.iter().filter(|p| is_note_path(p)).collect();
        let threads = thread::available_parallelism()
            .map_or(1, usize::from)
            .clamp(1, paths.len().max(1));
        let chunk = paths.len().div_ceil(threads).max(1);
        let read: Vec<Vec<(PathBuf, Note)>> = thread::scope(|s| {
            let handles: Vec<_> = paths
                .chunks(chunk)
                .map(|paths| {
                    s.spawn(move || {
                        paths
                            .iter()
                            .map(|p| ((*p).clone(), read_note(root, p)))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("search worker panicked"))
                .collect()
        });
        Corpus {
            notes: read.into_iter().flatten().collect(),
        }
    }

    /// A created or changed note. Anything that isn't a note is ignored.
    pub fn update(&mut self, path: &Path, text: &str) {
        if is_note_path(path) {
            self.notes
                .insert(path.to_path_buf(), Note::new(path, text.to_string()));
        }
    }

    /// A note whose text isn't known yet (title only), as `Index::add_file`.
    /// A note already known keeps its text.
    pub fn add_file(&mut self, path: &Path) {
        if is_note_path(path) && !self.notes.contains_key(path) {
            self.notes
                .insert(path.to_path_buf(), Note::title_only(path));
        }
    }

    /// A note, or every note under a folder.
    pub fn remove(&mut self, path: &Path) {
        for p in self.under(path) {
            self.notes.remove(&p);
        }
    }

    /// A note or a folder, as `Index::rename`. A note renamed to another
    /// extension is dropped; a file renamed to a note is a note whose text
    /// isn't known yet.
    pub fn rename(&mut self, from: &Path, to: &Path) {
        if from == to {
            return;
        }
        let moving: Vec<(PathBuf, Note)> = self
            .under(from)
            .into_iter()
            .filter_map(|old| {
                let note = self.notes.remove(&old)?;
                Some((reprefix(&old, from, to)?, note))
            })
            .collect();
        if moving.is_empty() {
            self.add_file(to);
            return;
        }
        // Whatever was at the destination is overwritten.
        for (new, _) in &moving {
            self.remove(new);
        }
        for (new, mut note) in moving {
            if is_note_path(&new) {
                note.title = crate::title::of_path(&new);
                note.title_folded = fold_str(&note.title);
                self.notes.insert(new, note);
            }
        }
    }

    /// NAV-05: every note holding every term, notes whose title matches
    /// first, then path order.
    pub fn search(&self, query: &Query) -> Results {
        let mut results = Results::default();
        if query.is_empty() {
            return results;
        }
        let mut titled = Vec::new();
        let mut rest = Vec::new();
        let mut scratch = String::new();
        for (path, note) in &self.notes {
            let Some(r) = note_result(path, note, query, &mut scratch) else {
                continue;
            };
            results.total += r.matches;
            if r.title_ranges.is_empty() {
                rest.push(r);
            } else {
                titled.push(r);
            }
        }
        titled.append(&mut rest);
        results.notes = titled;
        results
    }

    /// A note's text as given (empty while only its title is known), for
    /// the tag filter's lines (NAV-06). `None` if it isn't a note here.
    pub fn text(&self, path: &Path) -> Option<&str> {
        self.notes.get(path).map(|n| &*n.body.text)
    }

    /// Every note and its text, in path order.
    pub fn texts(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.notes.iter().map(|(p, n)| (p.as_path(), &*n.body.text))
    }

    /// Roughly how many bytes the corpus holds on the heap: each note's text,
    /// any folded copy, marks, titles and front matter values (PERF-05).
    pub fn heap_size(&self) -> usize {
        self.notes
            .iter()
            .map(|(p, n)| p.as_os_str().len() + n.heap_size())
            .sum()
    }

    /// `path` itself and every note under it.
    fn under(&self, path: &Path) -> Vec<PathBuf> {
        self.notes
            .range(path.to_path_buf()..)
            .map(|(p, _)| p)
            .take_while(|p| p.starts_with(path))
            .cloned()
            .collect()
    }
}

/// A note read from disk; title only when it can't be read.
fn read_note(root: &Path, rel: &Path) -> Note {
    let abs = root.join(rel);
    let text = fs::metadata(&abs)
        .ok()
        .filter(|m| m.len() <= LARGE_NOTE_BYTES)
        .and_then(|_| fs::read(&abs).ok())
        .and_then(|b| String::from_utf8(b).ok());
    match text {
        Some(text) => Note::new(rel, text),
        None => Note::title_only(rel),
    }
}
