//! Full-text search over the vault's notes (spec NAV-05, PERF-05, VLT-07).
//!
//! The [`Corpus`] keeps every note's text once (§20, "Search keeps one copy
//! of the vault's text"), lives on a worker thread, and is kept current from
//! the same changes the index gets. A query's words and "quoted phrases" are
//! each found as a substring of the note's *visible, folded* text (§20,
//! milestone 6).
//!
//! Choices the spec leaves open:
//! - **Matches:** the terms' hits on a line are merged where they overlap, so
//!   `rest forest` on "forest" is one match. `matches` and `total` count the
//!   merged hits in the folded text. Shown ranges are widened to whole
//!   characters, which can join two of them inside one character (two jamo
//!   of one Hangul syllable, say), so in that rare case the count is higher
//!   than the highlights.
//! - [`match_groups`] and [`matches_in`] list every hit of any term, whether
//!   or not the note holds them all: they highlight what is there.
//!
//! The work is split by concern: [`query`] parses the input, [`corpus`] keeps
//! the notes, [`body`] holds one note's text and finds hits in it, [`fold`]
//! folds text and finds its formatting marks, and [`snippet`] cuts a line
//! for display.

#[cfg(test)]
mod tests;

mod body;
mod corpus;
mod fold;
mod query;
mod snippet;

use crate::markdown::Model;
use std::borrow::Cow;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::ranges::merge_ranges;
use body::{Body, map_line};
use corpus::Note;
use fold::marks_of;
use snippet::snippet;

#[cfg(test)]
use body::Front;
#[cfg(test)]
use fold::{MASK, fold_char};

pub use corpus::Corpus;
pub use query::Query;

/// At most this many matching lines are listed per note.
pub const MAX_LINES: usize = 5;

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
    let title_hits = merge_ranges(title_hits.concat(), false);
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
