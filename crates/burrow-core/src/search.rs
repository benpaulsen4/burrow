//! Full-text search over the vault's notes (spec NAV-05, PERF-05, VLT-07).
//!
//! The [`Corpus`] keeps every note's text once (§20, "Search keeps one copy
//! of the vault's text"), lives on a worker thread, and is kept current from
//! the same changes the index gets. A query's words and "quoted phrases" are
//! each found as a substring of the note's *visible, folded* text (§20,
//! milestone 6).
//!
//! Choices the spec leaves open:
//! - **Folding** is per character: canonical decomposition, combining marks
//!   dropped, lowercase (as `vault::natural_cmp` folds). It never looks at a
//!   character's neighbours, so folded text maps back to the original one
//!   line at a time.
//! - **One copy:** a note whose folding is only ASCII lowercasing (no
//!   accented or other changed letters; `\n` or `\r\n` its line breaks) is
//!   matched in its own text, ASCII-case-insensitively: while searching, it
//!   is lowercased into a scratch buffer the search reuses from note to note
//!   (byte for byte, so offsets are the text's), and each term is found
//!   there with `memchr`'s `memmem`; only its front matter lines and lines
//!   holding formatting marks are folded, line by line. On the fixture this
//!   is 3 to 6 times faster than a case-insensitive aho-corasick automaton
//!   and needs no new dependency. Any other note also keeps a folded copy
//!   of its visible text, its lines joined by `\n`. Both ways give the same
//!   results (the tests check one against the other and against a
//!   reference).
//! - **Formatting marks** (§20, "Search and find match across formatting
//!   marks"): the markers the editor hides for bold, italic, strikethrough,
//!   highlight, inline code and headings (`markdown::parse`'s `Heading` and
//!   `Inline` elements, including a setext underline) are left out of the
//!   visible text, so "some bold" finds `Some **bold**` and typing `**`
//!   finds nothing. A match's reported ranges are its visible pieces: one
//!   match across a mark is several ranges, and never covers a mark (a
//!   combining mark after a closing marker still joins the match). Links,
//!   fenced code and table cells keep their text as written. Lines never
//!   shift: a mark never takes a line break with it.
//! - **Front matter** (a valid block) is searched only in its values' leaf
//!   scalars (`frontmatter::Prop::scalar_spans`): every other character of
//!   the block (keys, a nested map's keys, fences, comments, list dashes, a
//!   block scalar's header) folds to a NUL, which no query contains. A
//!   read-only value is searched the same way (milestone 6 review ruling).
//!   Formatting marks don't apply there.
//! - **Matches:** the terms' hits on a line are merged where they overlap, so
//!   `rest forest` on "forest" is one match. `matches` and `total` count the
//!   merged hits in the folded text. Shown ranges are widened to whole
//!   characters, which can join two of them inside one character (two jamo
//!   of one Hangul syllable, say), so in that rare case the count is higher
//!   than the highlights.
//! - **Phrases:** an unmatched quote runs to the end of the input; a
//!   phrase's ends are trimmed (find's `Query::phrase` keeps them, as
//!   typed). Repeated terms count once.
//! - **Snippets** are cut as `index::Backlink` cuts its snippet: a trimmed
//!   line over 300 bytes becomes a window from 100 bytes before the first
//!   match to 100 after it, with "…" at cut ends. A match cut by the window
//!   is clipped to it. The snippet is the line as written; the app drops
//!   its markers when it shows it.
//! - [`match_groups`] and [`matches_in`] list every hit of any term, whether
//!   or not the note holds them all: they highlight what is there.

#[cfg(test)]
mod tests;

use crate::frontmatter::{self, Parsed};
use crate::markdown::{self, ElementKind, Model, Pos, Src};
use crate::vault::{LARGE_NOTE_BYTES, is_note_path, reprefix};
use memchr::memmem::Finder;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::{fs, thread};
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

/// At most this many matching lines are listed per note.
pub const MAX_LINES: usize = 5;

const SNIPPET_MAX: usize = 300;
const SNIPPET_CONTEXT: usize = 100;
/// What each byte of a front matter character that isn't a value's folds to.
const MASK: char = '\0';

/// A parsed query: words and "quoted phrases", folded. Empty when the input
/// has no terms (only spaces or empty quotes).
#[derive(Clone, Debug, Default)]
pub struct Query {
    /// Folded, distinct, never empty.
    terms: Vec<String>,
    finders: Vec<Finder<'static>>,
}

impl Query {
    pub fn parse(input: &str) -> Query {
        let mut q = Query::default();
        let mut rest = input;
        loop {
            rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            let term = if let Some(after) = rest.strip_prefix('"') {
                let (phrase, next) = match after.find('"') {
                    Some(i) => (&after[..i], &after[i + 1..]),
                    None => (after, ""),
                };
                rest = next;
                phrase
            } else {
                let end = rest
                    .find(|c: char| c.is_whitespace() || c == '"')
                    .unwrap_or(rest.len());
                let word = &rest[..end];
                rest = &rest[end..];
                word
            };
            q.push(term);
        }
        q
    }

    /// ED-21 (§20): the whole of `text` as one phrase, exactly as typed:
    /// quotes, and spaces at its ends, included, with no query syntax. Find
    /// in note matches its text this way, as GNOME Text Editor does. It is
    /// folded as any term is; only an empty `text` is an empty query.
    pub fn phrase(text: &str) -> Query {
        let mut q = Query::default();
        q.push_term(text, false);
        q
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    fn push(&mut self, term: &str) {
        self.push_term(term, true);
    }

    /// `trim`: drop spaces at the ends (a word or quoted phrase of a search
    /// query), or keep them (find's text, as typed).
    fn push_term(&mut self, term: &str, trim: bool) {
        let mut folded = String::with_capacity(term.len());
        for c in term.chars() {
            match c {
                // A phrase never spans lines.
                '\n' | '\r' | '\u{2029}' => folded.push(' '),
                MASK => {}
                c => fold_char(c, &mut folded),
            }
        }
        let folded = if trim {
            folded.trim().to_string()
        } else {
            folded
        };
        if folded.is_empty() || self.terms.contains(&folded) {
            return;
        }
        self.finders
            .push(Finder::new(folded.as_bytes()).into_owned());
        self.terms.push(folded);
    }
}

/// One matching line, ready to show (NAV-05, board C2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineHit {
    /// 0-based line in the note's text.
    pub line: i32,
    /// Byte ranges of the matches in that line, ascending, not overlapping.
    pub ranges: Vec<Range<usize>>,
    /// The line trimmed and cut around the first match (as `index::Backlink`
    /// cuts its snippet, with "…" where cut), plain text.
    pub snippet: String,
    /// The matches' byte ranges in `snippet` (those that survive the cut).
    pub snippet_ranges: Vec<Range<usize>>,
    /// The property key when the line is a front-matter value's line.
    pub property: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteResult {
    /// Vault-relative, as the index keys notes.
    pub path: PathBuf,
    /// The file stem (NOTE-03).
    pub title: String,
    /// Matches in the title, bytes.
    pub title_ranges: Vec<Range<usize>>,
    /// Every match in this note, title included.
    pub matches: usize,
    /// The first `MAX_LINES` matching lines.
    pub lines: Vec<LineHit>,
    /// Matching lines not in `lines`.
    pub more_lines: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Results {
    pub total: usize,
    pub notes: Vec<NoteResult>,
}

/// One match in a note, for find in note (ED-21) to count and step by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchGroup {
    /// 0-based line in the note's text.
    pub line: i32,
    /// The visible pieces of the match, ascending, bytes in the line: one,
    /// or several when the match crosses formatting marks.
    pub ranges: Vec<Range<usize>>,
    /// The property key when the match is in a front-matter value.
    pub property: Option<String>,
}

/// A valid front matter block's values.
#[derive(Debug, Default)]
struct Front {
    /// Where the block ends in the text: everything before it that isn't in
    /// a piece is masked.
    end: usize,
    keys: Vec<String>,
    /// The values' bytes, ascending, each with its key's index.
    pieces: Vec<(Range<usize>, usize)>,
}

impl Front {
    fn of(text: &str) -> Option<Front> {
        let Parsed::Block(block) = frontmatter::parse(text) else {
            return None;
        };
        let mut f = Front {
            end: block.span.end,
            ..Front::default()
        };
        for (k, prop) in block.props.into_iter().enumerate() {
            f.pieces
                .extend(prop.scalar_spans.into_iter().map(|s| (s, k)));
            f.keys.push(prop.key);
        }
        Some(f)
    }

    /// The piece holding byte `at`.
    fn piece(&self, at: usize) -> Option<&(Range<usize>, usize)> {
        let i = self.pieces.partition_point(|(r, _)| r.start <= at);
        self.pieces[..i].last().filter(|(r, _)| at < r.end)
    }

    fn masked(&self, at: usize) -> bool {
        at < self.end && self.piece(at).is_none()
    }

    fn property(&self, at: usize) -> Option<String> {
        self.piece(at).map(|(_, k)| self.keys[*k].clone())
    }
}

/// A note's text as search keeps it: owned in the corpus, borrowed for one
/// call of `match_groups` (find in note doesn't copy the text again).
#[derive(Debug, Default)]
struct Body<'a> {
    /// The note's text, the one copy; empty when it isn't known.
    text: Cow<'a, str>,
    /// Bytes of `text` that matching skips (formatting marks), ascending,
    /// apart, each inside one line.
    marks: Vec<Range<u32>>,
    /// The visible text folded, its lines joined by `\n`, when folding
    /// changes more than ASCII case; `None` when the note is matched in
    /// `text` itself.
    folded: Option<String>,
    front: Option<Front>,
}

impl<'a> Body<'a> {
    /// `fold` keeps a folded copy whatever the text (the tests' second way).
    fn new(text: Cow<'a, str>, fold: bool) -> Body<'a> {
        let marks = marks_of(&markdown::parse(&text), &text);
        Body::with_marks(text, marks, fold)
    }

    /// `marks` are `marks_of` the text.
    fn with_marks(text: Cow<'a, str>, marks: Vec<Range<u32>>, fold: bool) -> Body<'a> {
        let front = Front::of(&text);
        let mut body = Body {
            folded: None,
            marks,
            front,
            text,
        };
        if fold || !folds_as_ascii_case(&body.text) {
            body.folded = Some(fold_text(&body.text, body.front.as_ref(), &body.marks));
        }
        body
    }

    /// The marks in `line` (bytes `base..base + len` of the text), from the
    /// line's start.
    fn marks_in(&self, base: usize, len: usize) -> Vec<Range<usize>> {
        let from = self.marks.partition_point(|m| m.end as usize <= base);
        self.marks[from..]
            .iter()
            .take_while(|m| (m.start as usize) < base + len)
            .map(|m| m.start as usize - base..m.end as usize - base)
            .collect()
    }

    /// Pushes term `k`'s hits: bytes of the folded copy, or of the text
    /// itself (from a match's first visible byte to its last) without one,
    /// where `lower` is the text lowercased and `special` lists the lines
    /// to fold as it goes.
    fn hits(
        &self,
        query: &Query,
        k: usize,
        lower: &str,
        special: &[Range<u32>],
        out: &mut Vec<Range<usize>>,
    ) {
        let finder = &query.finders[k];
        let n = finder.needle().len();
        if let Some(folded) = &self.folded {
            out.extend(finder.find_iter(folded.as_bytes()).map(|at| at..at + n));
            return;
        }
        let plain = |from: usize, to: usize, out: &mut Vec<Range<usize>>| {
            let found = finder.find_iter(&lower.as_bytes()[from..to]);
            out.extend(found.map(|h| from + h..from + h + n));
        };
        let (mut at, mut buf) = (0, String::new());
        // Hits never cross a line, so plain stretches are matched as they
        // are, and each special line on its own.
        for s in special {
            let (a, b) = (s.start as usize, s.end as usize);
            plain(at, a, out);
            buf.clear();
            let marks = self.marks_in(a, b - a);
            match self.front.as_ref() {
                Some(front) if a < front.end => {
                    fold_visible(&self.text[a..b], a, Some(front), &marks, &mut buf, None);
                }
                // Already folded in `lower`: copy what lies between marks.
                _ => {
                    let mut from = 0;
                    for m in &marks {
                        buf.push_str(&lower[a + from..a + m.start]);
                        from = m.end;
                    }
                    buf.push_str(&lower[a + from..b]);
                }
            }
            // Here folding is byte for byte, so a visible byte's place in
            // the line is its place in `buf` plus the marks before it.
            let mut unproject = Unproject::new(&marks);
            out.extend(finder.find_iter(buf.as_bytes()).map(|h| {
                let start = unproject.at(h);
                a + start..a + unproject.at(h + n - 1) + 1
            }));
            at = b;
        }
        plain(at, lower.len(), out);
    }

    /// Every term's hits, merged: `None` when a term is missing from both
    /// the body and the title (`in_title(k)`). `scratch` is reused from
    /// note to note.
    fn find(
        &self,
        query: &Query,
        scratch: &mut String,
        in_title: impl Fn(usize) -> bool,
    ) -> Option<Vec<Range<usize>>> {
        let mut hits = Vec::new();
        scratch.clear();
        let special = match self.folded {
            Some(_) => Vec::new(),
            None => {
                scratch.push_str(&self.text);
                scratch.make_ascii_lowercase();
                special_lines(&self.text, self.front.as_ref(), &self.marks)
            }
        };
        for k in 0..query.terms.len() {
            let before = hits.len();
            self.hits(query, k, scratch, &special, &mut hits);
            if hits.len() == before && !in_title(k) {
                return None;
            }
        }
        // One term's hits are already sorted and apart.
        Some(if query.terms.len() > 1 {
            merge(hits)
        } else {
            hits
        })
    }

    /// The first `limit` matching lines, each with its matches' visible
    /// pieces, and how many lines match.
    fn lines(&self, hits: &[Range<usize>], limit: usize) -> (Vec<Shown<'_>>, usize) {
        let space = self.folded.as_deref().unwrap_or(&self.text);
        let grouped = group_lines(space, hits, limit);
        let mut lines = Lines::new(&self.text);
        let shown = grouped
            .groups
            .into_iter()
            .map(|g| {
                let (text, base) = lines.nth_line(g.line);
                let marks = self.marks_in(base, text.len());
                let raw = if self.folded.is_some() {
                    map_line(text, base, self.front.as_ref(), &marks, &g.ranges)
                } else {
                    g.ranges
                };
                Shown {
                    line: g.line,
                    text,
                    base,
                    matches: raw.into_iter().map(|r| pieces(r, &marks)).collect(),
                }
            })
            .collect();
        (shown, grouped.lines)
    }

    fn property(&self, base: usize, pieces: &[Range<usize>]) -> Option<String> {
        let first = pieces.first()?;
        self.front.as_ref()?.property(base + first.start)
    }

    fn heap_size(&self) -> usize {
        let front = self.front.as_ref().map_or(0, |f| {
            f.keys.iter().map(String::capacity).sum::<usize>()
                + f.pieces.capacity() * std::mem::size_of::<(Range<usize>, usize)>()
        });
        let text = match &self.text {
            Cow::Owned(t) => t.capacity(),
            Cow::Borrowed(_) => 0,
        };
        text + self.folded.as_ref().map_or(0, String::capacity)
            + self.marks.capacity() * std::mem::size_of::<Range<u32>>()
            + front
    }
}

/// A matching line: its text, where it starts, and each match's visible
/// pieces (bytes in the line).
struct Shown<'a> {
    line: usize,
    text: &'a str,
    base: usize,
    matches: Vec<Vec<Range<usize>>>,
}

/// One note as search keeps it.
#[derive(Debug, Default)]
struct Note {
    title: String,
    title_folded: String,
    body: Body<'static>,
}

impl Note {
    fn title_only(path: &Path) -> Note {
        let title = title_of(path);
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

/// Every note's text, for search. Lives on a worker thread (Task 3).
#[derive(Default)]
pub struct Corpus {
    notes: BTreeMap<PathBuf, Note>,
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
                note.title = title_of(&new);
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

/// Every match of `query` in one note's text, one entry per match, for find
/// in note (ED-21) and for highlighting the open note (NAV-05). It parses
/// the text for its marks, nearly all of its time on markup-dense text:
/// about 180 ms for 1 MB of it (`index_bench`, release), 10 ms for 1 MB of
/// prose. The editor, which holds the note parsed, calls
/// [`match_groups_with`] (about 6 ms for the same 1 MB).
pub fn match_groups(text: &str, query: &Query) -> Vec<MatchGroup> {
    groups_in(&Body::new(Cow::Borrowed(text), false), query)
}

/// [`match_groups`] with `model`, `markdown::parse(text)` (only its
/// `Heading` and `Inline` elements are read), so the text isn't parsed
/// again. Runs on the main thread on the open note.
pub fn match_groups_with(text: &str, model: &Model, query: &Query) -> Vec<MatchGroup> {
    let marks = marks_of(model, text);
    groups_in(&Body::with_marks(Cow::Borrowed(text), marks, false), query)
}

/// [`match_groups`] from a folded copy, whatever the text.
#[cfg(test)]
fn match_groups_folded(text: &str, query: &Query) -> Vec<MatchGroup> {
    groups_in(&Body::new(Cow::Borrowed(text), true), query)
}

fn groups_in(body: &Body, query: &Query) -> Vec<MatchGroup> {
    if query.is_empty() {
        return Vec::new();
    }
    let hits = (body.find(query, &mut String::new(), |_| true)).unwrap_or_default();
    let mut out = Vec::new();
    for line in body.lines(&hits, usize::MAX).0 {
        for pieces in line.matches {
            out.push(MatchGroup {
                line: line.line as i32,
                property: body.property(line.base, &pieces),
                ranges: pieces,
            });
        }
    }
    out
}

/// Every match of `query` in one note's text, for highlighting the open note
/// (NAV-05 "every match stays highlighted"): (line, byte range in the line,
/// property key if in a front-matter value), one entry per visible piece
/// of each [`match_groups`] match.
pub fn matches_in(text: &str, query: &Query) -> Vec<(i32, Range<usize>, Option<String>)> {
    match_pieces(match_groups(text, query))
}

/// [`matches_in`] from groups already found (`match_groups_with`).
pub fn match_pieces(groups: Vec<MatchGroup>) -> Vec<(i32, Range<usize>, Option<String>)> {
    groups
        .into_iter()
        .flat_map(|g| {
            let (line, property) = (g.line, g.property);
            g.ranges
                .into_iter()
                .map(move |r| (line, r, property.clone()))
        })
        .collect()
}

/// The note's result, if it holds every term.
fn note_result(
    path: &Path,
    note: &Note,
    query: &Query,
    scratch: &mut String,
) -> Option<NoteResult> {
    let title_hits: Vec<Vec<Range<usize>>> = query
        .terms
        .iter()
        .map(|t| {
            (note.title_folded.match_indices(t.as_str()))
                .map(|(at, t)| at..at + t.len())
                .collect()
        })
        .collect();
    let body = &note.body;
    let hits = body.find(query, scratch, |k| !title_hits[k].is_empty())?;
    let title_hits = merge(title_hits.concat());
    let title_ranges = if title_hits.is_empty() {
        Vec::new()
    } else {
        map_line(&note.title, 0, None, &[], &title_hits)
    };
    let (shown, lines) = body.lines(&hits, MAX_LINES);
    let shown: Vec<LineHit> = shown
        .into_iter()
        .map(|l| {
            let ranges: Vec<Range<usize>> = l.matches.concat();
            let property = body.property(l.base, &ranges);
            let (snippet, snippet_ranges) = snippet(l.text, &ranges);
            LineHit {
                line: l.line as i32,
                ranges,
                snippet,
                snippet_ranges,
                property,
            }
        })
        .collect();
    Some(NoteResult {
        path: path.to_path_buf(),
        title: note.title.clone(),
        matches: title_ranges.len() + hits.len(),
        title_ranges,
        more_lines: lines - shown.len(),
        lines: shown,
    })
}

/// A line's hits, in folded bytes from the folded line's start.
struct Group {
    line: usize,
    ranges: Vec<Range<usize>>,
}

struct Grouped {
    /// The first lines with hits.
    groups: Vec<Group>,
    /// How many lines have hits.
    lines: usize,
}

/// Sorts `hits` (ascending, not overlapping, never across a `\n`) into
/// lines, keeping the first `limit` lines' ranges.
fn group_lines(folded: &str, hits: &[Range<usize>], limit: usize) -> Grouped {
    let bytes = folded.as_bytes();
    let mut out = Grouped {
        groups: Vec::new(),
        lines: 0,
    };
    let (mut line, mut line_start, mut scanned) = (0, 0, 0);
    let mut last_line = None;
    for h in hits {
        for i in memchr::memchr_iter(b'\n', &bytes[scanned..h.start]) {
            line += 1;
            line_start = scanned + i + 1;
        }
        scanned = h.start;
        if last_line != Some(line) {
            last_line = Some(line);
            out.lines += 1;
            if out.groups.len() < limit {
                out.groups.push(Group {
                    line,
                    ranges: Vec::new(),
                });
            }
        }
        if out.lines <= limit
            && let Some(g) = out.groups.last_mut()
        {
            g.ranges.push(h.start - line_start..h.end - line_start);
        }
    }
    out
}

/// Sorted, with overlapping ranges joined.
fn merge(mut hits: Vec<Range<usize>>) -> Vec<Range<usize>> {
    hits.sort_unstable_by_key(|r| (r.start, r.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(hits.len());
    for h in hits {
        match out.last_mut() {
            Some(last) if h.start < last.end => last.end = last.end.max(h.end),
            _ => out.push(h),
        }
    }
    out
}

/// Visible bytes of a line matched in place, back to bytes of the line:
/// each byte's place plus the length of the marks before it. Asked in
/// ascending order, so the whole line costs one pass over its marks.
struct Unproject<'m> {
    marks: &'m [Range<usize>],
    next: usize,
    skipped: usize,
}

impl<'m> Unproject<'m> {
    fn new(marks: &'m [Range<usize>]) -> Self {
        Unproject {
            marks,
            next: 0,
            skipped: 0,
        }
    }

    fn at(&mut self, visible: usize) -> usize {
        while let Some(m) = self.marks.get(self.next)
            && m.start <= visible + self.skipped
        {
            self.skipped += m.len();
            self.next += 1;
        }
        visible + self.skipped
    }
}

/// A visible character as folding mapped it: where its fold starts in the
/// folded line, and its bytes in the line, with any combining marks after
/// it (which fold to nothing).
#[derive(Clone, Copy, Debug)]
struct Seg {
    folded: usize,
    start: usize,
    end: usize,
}

/// A range of a folded line as bytes of the line: from the start of the
/// character its first byte folds from to the end of the one its last byte
/// does (marks inside it included; `pieces` cuts them out).
fn map_range(map: &[Seg], r: Range<usize>) -> Range<usize> {
    let at = |f: usize| map[map.partition_point(|s| s.folded <= f) - 1];
    at(r.start).start..at(r.end - 1).end
}

/// Ranges in a folded line, as ranges in the original `line` (which starts
/// at byte `base` of its note's text, and holds `marks`), each on character
/// boundaries and widened to the whole characters it touches, with any
/// combining marks that follow.
fn map_line(
    line: &str,
    base: usize,
    front: Option<&Front>,
    marks: &[Range<usize>],
    ranges: &[Range<usize>],
) -> Vec<Range<usize>> {
    // ASCII folds byte for byte (a masked character too).
    if line.is_ascii() && marks.is_empty() {
        return ranges.to_vec();
    }
    let mut map = Vec::new();
    fold_visible(line, base, front, marks, &mut String::new(), Some(&mut map));
    // Widening can make two matches meet inside one character.
    merge(ranges.iter().map(|r| map_range(&map, r.clone())).collect())
}

/// `r` without the `marks` inside it: its visible pieces. Only the marks
/// that meet `r` are looked at (they are ascending and apart), so a line's
/// matches cost what they cover, not matches × marks.
fn pieces(r: Range<usize>, marks: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = r.start;
    let from = marks.partition_point(|m| m.end <= r.start);
    for m in marks[from..].iter().take_while(|m| m.start < r.end) {
        if m.start > at {
            out.push(at..m.start);
        }
        at = at.max(m.end);
    }
    if at < r.end {
        out.push(at..r.end);
    }
    out
}

/// The line trimmed, cut to a window around the first match when long, and
/// the ranges inside it.
fn snippet(line: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let lead = line.len() - line.trim_start().len();
    let text = line.trim();
    let shifted: Vec<Range<usize>> = ranges
        .iter()
        .map(|r| {
            let a = r.start.saturating_sub(lead).min(text.len());
            a..r.end.saturating_sub(lead).min(text.len()).max(a)
        })
        .filter(|r| !r.is_empty())
        .collect();
    if text.len() <= SNIPPET_MAX {
        return (text.to_string(), shifted);
    }
    let first = shifted.first().cloned().unwrap_or(0..0);
    let mut from = first.start.saturating_sub(SNIPPET_CONTEXT);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let mut to = (first.end + SNIPPET_CONTEXT).min(text.len());
    while !text.is_char_boundary(to) {
        to -= 1;
    }
    let lead_dots = if from > 0 { "…" } else { "" };
    let trail_dots = if to < text.len() { "…" } else { "" };
    let s = format!("{lead_dots}{}{trail_dots}", &text[from..to]);
    let shift = lead_dots.len();
    let inside = shifted
        .into_iter()
        .filter(|r| r.start < to && r.end > from)
        .map(|r| r.start.max(from) - from + shift..r.end.min(to) - from + shift)
        .collect();
    (s, inside)
}

/// The editor's lines (`\n`, `\r\n`, `\r` and U+2029 end one), as
/// `markdown::Src` splits them, read forward.
struct Lines<'a> {
    text: &'a str,
    /// Where the current line starts; past the end after the last line.
    at: usize,
    line: usize,
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        Lines {
            text,
            at: 0,
            line: 0,
        }
    }

    /// Where the current line's text ends, and where the next line starts
    /// (past the end of the text when there is none).
    fn end_of_line(&self) -> (usize, usize) {
        let b = self.text.as_bytes();
        let mut i = self.at;
        while i < b.len() {
            match b[i] {
                b'\n' => return (i, i + 1),
                b'\r' if b.get(i + 1) == Some(&b'\n') => return (i, i + 2),
                b'\r' => return (i, i + 1),
                0xE2 if self.text[i..].starts_with('\u{2029}') => return (i, i + 3),
                _ => i += 1,
            }
        }
        (b.len(), b.len() + 1)
    }

    fn advance(&mut self) {
        self.at = self.end_of_line().1;
        self.line += 1;
    }

    /// Line `n` (at or after the current one) and the byte it starts at.
    fn nth_line(&mut self, n: usize) -> (&'a str, usize) {
        while self.line < n && self.at <= self.text.len() {
            self.advance();
        }
        if self.at > self.text.len() {
            return ("", self.text.len());
        }
        let (end, _) = self.end_of_line();
        (&self.text[self.at..end], self.at)
    }
}

/// The note's visible text folded, each line break a `\n`.
fn fold_text(text: &str, front: Option<&Front>, marks: &[Range<u32>]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut lines = Lines::new(text);
    let mut m = 0;
    loop {
        let (end, next) = lines.end_of_line();
        let at = lines.at;
        let line = &text[at..end];
        let from = m;
        while m < marks.len() && (marks[m].start as usize) < end {
            m += 1;
        }
        if from < m || front.is_some_and(|f| at < f.end) {
            let marks: Vec<Range<usize>> = (marks[from..m].iter())
                .map(|r| r.start as usize - at..r.end as usize - at)
                .collect();
            fold_visible(line, at, front, &marks, &mut out, None);
        } else {
            fold_line(line, &mut out);
        }
        if next > text.len() {
            break;
        }
        out.push('\n');
        lines.advance();
    }
    out
}

/// One line's visible text folded onto `out`: `marks` (from the line's
/// start) left out, front matter outside values masked. With `map`, records
/// each visible character's fold (from where the line starts in `out`).
fn fold_visible(
    line: &str,
    base: usize,
    front: Option<&Front>,
    marks: &[Range<usize>],
    out: &mut String,
    mut map: Option<&mut Vec<Seg>>,
) {
    let origin = out.len();
    let mut m = 0;
    for (i, c) in line.char_indices() {
        while m < marks.len() && marks[m].end <= i {
            m += 1;
        }
        if m < marks.len() && marks[m].start <= i {
            continue;
        }
        let before = out.len();
        if front.is_some_and(|f| f.masked(base + i)) {
            // One mask byte per byte of the character: in-place matching
            // relies on front matter folding byte for byte.
            for _ in 0..c.len_utf8() {
                out.push(MASK);
            }
        } else {
            fold_char(c, out);
        }
        if let Some(map) = map.as_deref_mut() {
            let end = i + c.len_utf8();
            if out.len() > before {
                map.push(Seg {
                    folded: before - origin,
                    start: i,
                    end,
                });
            } else if let Some(last) = map.last_mut() {
                // A combining mark joins the character before it, even
                // across a hidden closing marker (`**b**\u{301}`); `pieces`
                // cuts the marker back out.
                last.end = end;
            }
        }
    }
}

/// The formatting marks matching skips (§20): the markers of `Heading` and
/// `Inline` elements as the editor hides them, cut at line ends, as bytes
/// of `text`, ascending and apart. `model` is `markdown::parse(text)`.
fn marks_of(model: &Model, text: &str) -> Vec<Range<u32>> {
    let src = Src::new(text);
    let mut out: Vec<Range<u32>> = Vec::new();
    let elements = (model.elements.iter())
        .filter(|e| matches!(e.kind, ElementKind::Heading | ElementKind::Inline));
    for marker in elements.flat_map(|e| &e.markers) {
        for l in marker.start.line..=marker.end.line {
            let from = if l == marker.start.line {
                marker.start
            } else {
                Pos::new(l, 0)
            };
            let to = if l == marker.end.line {
                marker.end
            } else {
                Pos::new(l, src.len(l))
            };
            let (a, b) = (src.offset(from), src.offset(to));
            if a < b {
                out.push(a as u32..b as u32);
            }
        }
    }
    out.sort_unstable_by_key(|r| (r.start, r.end));
    let mut merged: Vec<Range<u32>> = Vec::with_capacity(out.len());
    for r in out {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    merged
}

/// Whether folding `text` is only ASCII lowercasing, with `\n` or `\r\n` its
/// only line break: then it can be matched in place. (Lines are counted by
/// their `\n`, and no term holds a `\r`; a lone `\r` or U+2029 needs the
/// folded copy, whose breaks are all `\n`.)
fn folds_as_ascii_case(text: &str) -> bool {
    let b = text.as_bytes();
    let lone_cr = memchr::memchr_iter(b'\r', b).any(|i| b.get(i + 1) != Some(&b'\n'));
    if lone_cr {
        return false;
    }
    if text.is_ascii() {
        return true;
    }
    let mut buf = String::new();
    text.chars().all(|c| {
        if c.is_ascii() {
            return true;
        }
        buf.clear();
        fold_char(c, &mut buf);
        c != '\u{2029}' && buf.len() == c.len_utf8() && buf.starts_with(c)
    })
}

/// The lines (`\n`-ended) matching folds as it goes: front matter lines and
/// lines holding marks, as their text's bytes, ascending.
fn special_lines(text: &str, front: Option<&Front>, marks: &[Range<u32>]) -> Vec<Range<u32>> {
    let b = text.as_bytes();
    let line_of = |at: usize| {
        let start = memchr::memrchr(b'\n', &b[..at]).map_or(0, |i| i + 1);
        let end = memchr::memchr(b'\n', &b[at..]).map_or(b.len(), |i| at + i);
        start as u32..end as u32
    };
    let mut out: Vec<Range<u32>> = Vec::new();
    let mut at = 0;
    while front.is_some_and(|f| at < f.end) && at <= b.len() {
        let line = line_of(at);
        at = line.end as usize + 1;
        out.push(line);
    }
    for m in marks {
        // A mark on the line already listed: one scan per line, not per
        // mark (a long line can hold thousands).
        if out.last().is_some_and(|l| m.start <= l.end) {
            continue;
        }
        out.push(line_of(m.start as usize));
    }
    out
}

/// One line folded, ASCII runs in bulk.
fn fold_line(line: &str, out: &mut String) {
    let mut rest = line;
    while !rest.is_empty() {
        let ascii = rest
            .bytes()
            .position(|b| !b.is_ascii())
            .unwrap_or(rest.len());
        let from = out.len();
        out.push_str(&rest[..ascii]);
        out[from..].make_ascii_lowercase();
        rest = &rest[ascii..];
        if let Some(c) = rest.chars().next() {
            fold_char(c, out);
            rest = &rest[c.len_utf8()..];
        }
    }
}

fn fold_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        fold_char(c, &mut out);
    }
    out
}

/// One character folded: decomposed, combining marks dropped, lowercase. It
/// may fold to nothing (a mark) or to several characters (a Hangul
/// syllable's jamo).
fn fold_char(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
        return;
    }
    decompose_canonical(c, |d| {
        if !is_combining_mark(d) {
            out.extend(d.to_lowercase().filter(|l| !is_combining_mark(*l)));
        }
    });
}

/// The title: the file stem, as in the tree.
fn title_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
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
