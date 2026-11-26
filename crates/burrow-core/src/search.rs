//! Full-text search over the vault's notes (spec NAV-05, PERF-05, VLT-07).
//!
//! The [`Corpus`] keeps every note's text and a folded copy of it, lives on a
//! worker thread, and is kept current from the same changes the index gets.
//! A query's words and "quoted phrases" are each found as a substring of the
//! folded text (§20, milestone 6).
//!
//! Choices the spec leaves open:
//! - **Folding** is per character: canonical decomposition, combining marks
//!   dropped, lowercase (as `vault::natural_cmp` folds). It never looks at a
//!   character's neighbours, so the folded copy can be mapped back to the
//!   original one line at a time. Every line break (`\n`, `\r\n`, `\r`,
//!   U+2029, as the editor breaks lines) becomes `\n` in the folded copy, so
//!   its lines are the editor's lines.
//! - **Front matter** (a valid block) is searched only in its values' leaf
//!   scalars (`frontmatter::Prop::scalar_spans`): every other character of
//!   the block (keys, a nested map's keys, fences, comments, list dashes, a
//!   block scalar's header) folds to a NUL, which no query contains. A
//!   read-only value is searched the same way (milestone 6 review ruling).
//! - **Matches:** the terms' hits on a line are merged where they overlap, so
//!   `rest forest` on "forest" is one match. `matches` and `total` count the
//!   merged hits in the folded text. Shown ranges are widened to whole
//!   characters, which can join two of them inside one character (two jamo
//!   of one Hangul syllable, say), so in that rare case the count is higher
//!   than the highlights.
//! - **Phrases:** an unmatched quote runs to the end of the input; a
//!   phrase's ends are trimmed. Repeated terms count once.
//! - **Snippets** are cut as `index::Backlink` cuts its snippet: a trimmed
//!   line over 300 bytes becomes a window from 100 bytes before the first
//!   match to 100 after it, with "…" at cut ends. A match cut by the window
//!   is clipped to it.
//! - [`matches_in`] lists every hit of any term, whether or not the note
//!   holds them all: it highlights what is there.

#[cfg(test)]
mod tests;

use crate::frontmatter::{self, Parsed};
use crate::vault::{LARGE_NOTE_BYTES, is_note_path, reprefix};
use memchr::memmem::Finder;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::{fs, thread};
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

/// At most this many matching lines are listed per note.
pub const MAX_LINES: usize = 5;

const SNIPPET_MAX: usize = 300;
const SNIPPET_CONTEXT: usize = 100;
/// What a front matter character that isn't a value's folds to.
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

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    fn push(&mut self, term: &str) {
        let mut folded = String::with_capacity(term.len());
        for c in term.chars() {
            match c {
                // A phrase never spans lines.
                '\n' | '\r' | '\u{2029}' => folded.push(' '),
                MASK => {}
                c => fold_char(c, &mut folded),
            }
        }
        let folded = folded.trim().to_string();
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

/// One note as search keeps it.
#[derive(Debug, Default)]
struct Note {
    title: String,
    title_folded: String,
    /// The note's text; empty when it isn't known.
    text: String,
    /// `text` folded, its lines joined by `\n`.
    folded: String,
    front: Option<Front>,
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
        if text.len() as u64 > LARGE_NOTE_BYTES {
            return note;
        }
        note.front = Front::of(&text);
        note.folded = fold_text(&text, note.front.as_ref());
        note.text = text;
        note
    }

    fn heap_size(&self) -> usize {
        let front = self.front.as_ref().map_or(0, |f| {
            f.keys.iter().map(String::capacity).sum::<usize>()
                + f.pieces.capacity() * std::mem::size_of::<(Range<usize>, usize)>()
        });
        self.title.capacity()
            + self.title_folded.capacity()
            + self.text.capacity()
            + self.folded.capacity()
            + front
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
        for (path, note) in &self.notes {
            let Some(r) = note_result(path, note, query) else {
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
        self.notes.get(path).map(|n| n.text.as_str())
    }

    /// Every note and its text, in path order.
    pub fn texts(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.notes
            .iter()
            .map(|(p, n)| (p.as_path(), n.text.as_str()))
    }

    /// Roughly how many bytes the corpus holds on the heap: each note's text
    /// and folded copy, titles and front matter values (PERF-05).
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

/// Every match of `query` in one note's text, for highlighting the open note
/// (NAV-05 "every match stays highlighted"): (line, byte range in the line,
/// property key if in a front-matter value). Runs on the main thread on one
/// note, so it must be fast on a 1 MB note (well under 16 ms).
pub fn matches_in(text: &str, query: &Query) -> Vec<(i32, Range<usize>, Option<String>)> {
    if query.is_empty() {
        return Vec::new();
    }
    let front = Front::of(text);
    let folded = fold_text(text, front.as_ref());
    let mut hits: Vec<Range<usize>> = Vec::new();
    for f in &query.finders {
        let len = f.needle().len();
        hits.extend(f.find_iter(folded.as_bytes()).map(|at| at..at + len));
    }
    let hits = merge(hits);
    let mut out = Vec::new();
    let mut lines = Lines::new(text);
    for group in group_lines(&folded, &hits, usize::MAX).groups {
        let (line_text, base) = lines.nth_line(group.line);
        for r in map_ranges(line_text, base, front.as_ref(), &group.ranges) {
            let property = front.as_ref().and_then(|f| f.property(base + r.start));
            out.push((group.line as i32, r, property));
        }
    }
    out
}

/// ED-21 (§20): for each byte offset into `text`, the key of the
/// front-matter value it is in, or `None`: in a key, a delimiter, a
/// comment, or outside the front matter. Find in note steps onto that
/// key's property row while the properties block shows.
pub fn front_value_keys(text: &str, offsets: &[usize]) -> Vec<Option<String>> {
    if offsets.is_empty() {
        return Vec::new();
    }
    let front = Front::of(text);
    (offsets.iter())
        .map(|at| front.as_ref().and_then(|f| f.property(*at)))
        .collect()
}

/// The note's result, if it holds every term.
fn note_result(path: &Path, note: &Note, query: &Query) -> Option<NoteResult> {
    let mut hits: Vec<Range<usize>> = Vec::new();
    let mut title_hits: Vec<Range<usize>> = Vec::new();
    for (term, f) in query.terms.iter().zip(&query.finders) {
        let in_title = title_hits.len();
        title_hits.extend(
            note.title_folded
                .match_indices(term.as_str())
                .map(|(at, t)| at..at + t.len()),
        );
        let in_body = hits.len();
        hits.extend(
            f.find_iter(note.folded.as_bytes())
                .map(|at| at..at + term.len()),
        );
        if title_hits.len() == in_title && hits.len() == in_body {
            return None;
        }
    }
    // One term's hits are already sorted and apart.
    let hits = if query.terms.len() > 1 {
        merge(hits)
    } else {
        hits
    };
    let title_ranges = if title_hits.is_empty() {
        Vec::new()
    } else {
        map_ranges(&note.title, 0, None, &merge(title_hits))
    };

    let grouped = group_lines(&note.folded, &hits, MAX_LINES);
    let mut lines = Lines::new(&note.text);
    let shown: Vec<LineHit> = grouped
        .groups
        .iter()
        .map(|g| {
            let (line_text, base) = lines.nth_line(g.line);
            let ranges = map_ranges(line_text, base, note.front.as_ref(), &g.ranges);
            let property = ranges
                .first()
                .and_then(|r| note.front.as_ref()?.property(base + r.start));
            let (snippet, snippet_ranges) = snippet(line_text, &ranges);
            LineHit {
                line: g.line as i32,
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
        more_lines: grouped.lines - shown.len(),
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

/// Ranges in a folded line, as ranges in the original `line` (which starts
/// at byte `base` of its note's text), each on character boundaries and
/// widened to the whole characters it touches, with any combining marks
/// that follow.
fn map_ranges(
    line: &str,
    base: usize,
    front: Option<&Front>,
    ranges: &[Range<usize>],
) -> Vec<Range<usize>> {
    // ASCII folds byte for byte (a masked character too).
    if line.is_ascii() {
        return ranges.to_vec();
    }
    // (folded start, original start) of each character that folds to
    // something.
    let mut map: Vec<(usize, usize)> = Vec::new();
    let mut folded = String::new();
    for (i, c) in line.char_indices() {
        let before = folded.len();
        if front.is_some_and(|f| f.masked(base + i)) {
            folded.push(MASK);
        } else {
            fold_char(c, &mut folded);
        }
        if folded.len() > before {
            map.push((before, i));
        }
    }
    let mapped: Vec<Range<usize>> = ranges
        .iter()
        .map(|r| {
            let i = map.partition_point(|&(f, _)| f <= r.start);
            let start = map[..i].last().map_or(0, |&(_, o)| o);
            let j = map.partition_point(|&(f, _)| f < r.end);
            let end = map.get(j).map_or(line.len(), |&(_, o)| o);
            start..end
        })
        .collect();
    // Widening can make two matches meet inside one character.
    merge(mapped)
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

/// The note's text folded, each line break a `\n`.
fn fold_text(text: &str, front: Option<&Front>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut lines = Lines::new(text);
    loop {
        let (end, next) = lines.end_of_line();
        let at = lines.at;
        let line = &text[at..end];
        match front {
            Some(f) if at < f.end => {
                for (i, c) in line.char_indices() {
                    if f.masked(at + i) {
                        out.push(MASK);
                    } else {
                        fold_char(c, &mut out);
                    }
                }
            }
            _ => fold_line(line, &mut out),
        }
        if next > text.len() {
            break;
        }
        out.push('\n');
        lines.advance();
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
