//! The corpus (PERF-05): every note's text, kept once, and the note reader.

use super::body::Body;
use super::fold::{fold_str, marks_in};
use super::{Query, Results, note_result};
use crate::markdown::{self, Src};
use crate::snippet::Hidden;
use crate::vault::{LARGE_NOTE_BYTES, is_note_path, move_under, read_all, under};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::thread;

/// One note as search keeps it.
#[derive(Debug, Default)]
pub(super) struct Note {
    pub(super) title: String,
    pub(super) title_folded: String,
    pub(super) body: Body<'static>,
    /// What the editor hides in the text besides `body`'s marks, for
    /// snippets.
    pub(super) hidden: Hidden,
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
            let model = markdown::parse(&text);
            let src = Src::new(&text);
            note.hidden = Hidden::beside_marks(&model, &src);
            let marks = marks_in(&model, &src);
            note.body = Body::with_marks(Cow::Owned(text), marks, false);
        }
        note
    }

    fn heap_size(&self) -> usize {
        self.title.capacity()
            + self.title_folded.capacity()
            + self.body.heap_size()
            + self.hidden.heap_size()
    }
}

/// Every note's text, for search. Lives on a worker thread.
#[derive(Default)]
pub struct Corpus {
    pub(super) notes: BTreeMap<PathBuf, Note>,
}

impl Corpus {
    /// Reads every note in `notes` (vault-relative) under `root`, in parallel
    /// like `Index::build`. Notes `fs::note_text` refuses (FILE-01: large, not
    /// UTF-8, a NUL byte) or that are unreadable are searchable by title
    /// only. Other files are left out.
    pub fn build(root: &Path, notes: &[PathBuf]) -> Corpus {
        let paths: Vec<&PathBuf> = notes.iter().filter(|p| is_note_path(p)).collect();
        let threads = thread::available_parallelism().map_or(1, usize::from);
        Corpus {
            notes: read_all(&paths, threads, |p| read_note(root, p))
                .into_iter()
                .collect(),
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
        let gone: Vec<PathBuf> = under(&self.notes, path).cloned().collect();
        for p in gone {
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
        let moved = move_under(&mut self.notes, from, to);
        if moved.is_empty() {
            self.add_file(to);
            return;
        }
        for (new, mut note) in moved {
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
}

/// A note read from disk; title only when it can't be read.
fn read_note(root: &Path, rel: &Path) -> Note {
    match crate::fs::read_note(&root.join(rel)).ok().flatten() {
        Some(text) => Note::new(rel, text),
        None => Note::title_only(rel),
    }
}
