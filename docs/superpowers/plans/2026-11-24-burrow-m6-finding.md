# Burrow Milestone 6: Finding Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Find notes and text: the quick switcher (Ctrl+O), full-text search in the sidebar with matches highlighted in the opened note, the Tags section and tag filter with tag clicks in notes and properties, and find in note (Ctrl+F).

**Architecture:**
- **burrow-core gains the pure parts, test-first:**
  - `search`: a `Corpus` holding every note's text once (a folded copy only for notes that need more than ASCII lowercasing), `Query` (words and quoted phrases, or one literal phrase for find; case- and accent-folded substring matching that runs across hidden formatting marks), `Results` grouped by note with snippets, and `matches_in` / `match_groups` for one note's highlights.
  - `tags::tag_lines` and `Index::notes_with_tag` for the tag filter.
  - The PERF-05 search timings join `examples/index_bench.rs`.
- **burrow:**
  - A search service owns the `Corpus` on a worker thread, filled by its own read at vault open and fed every index change; windows ask through `Vault::search` / `Vault::tagged` and get `WinMsg::Found`, with stale generations dropped.
  - The sidebar becomes a stack: the tree with the Tags section, the search page (C2, C4), and the tag filter (C3).
  - The editor gains a match layer (a G1/G2-safe deco) shared by sidebar search highlights and find in note; the properties block can highlight a row.
  - The quick switcher is an `adw::Dialog` reusing the link popup's ranking (aliases included) and its row look.
  - Find in note is a `GtkSearchBar` over the same matcher as vault search (Ben, replacing `GtkSourceSearchContext`), drawn with Burrow's match layer. The G2 audit of the search context is still recorded, and GtkSourceView's colour drop target is removed (a live G2 path).

**Tech Stack:** Rust 2024, Relm4 0.11 (`libadwaita`, `gnome_49`), gtk4-rs 0.11, libadwaita-rs 0.9, sourceview5 0.11 (`v5_22`), comrak 0.59, saphyr =0.3.4, gettext-rs 0.8. GNOME 51 runtime (GTK 4.24, libadwaita 1.10, GtkSourceView 5.22).

**Spec:** `docs/superpowers/specs/2026-11-08-burrow-v1-design.md`. Read these first:
- §9: NAV-01, NAV-04, NAV-05, NAV-06
- §6: ED-10, ED-21, §6.1 (G1, G2, G10, G11), §6.2 PERF-05
- §8: LINK-04; §7: PROP-02 (tags chips)
- §14 (shortcuts), §15 (copy)
- §20, especially "Decided while planning milestone 6".

**Roadmap:** `docs/superpowers/plans/2026-11-08-burrow-v1.md`, milestone 6. Boards C1–C4, and A1 for the Tags section.

## Global Constraints

The constraints are in `.superpowers/sdd/2026-11-24-burrow-m6-finding/global-constraints.md`, and every task is bound by them. In short:
- Milestone 5's constraints still hold: versions, files on disk are the truth, buffer integrity, GTK safety (G1, G2, G3, G11), no colour literals, §15 copy through gettext, `view!` for static UI, re-entrancy, and the Xvfb-only GUI.
- Search and tag lookups over the vault never block the main thread.
- Match highlights are Burrow's own deco layer, never GtkSourceView's scheme styles (the editor has no style scheme).
- Controls for later milestones stay out: Insert…, Preferences, Keyboard Shortcuts (M8), the callout picker (M7), the backlinks sheet, the properties summary row and the narrow search layout (M8).

## Execution order and parallelism

| Stage | Tasks | How |
|---|---|---|
| A | 1, 2, 4 | In parallel, each in its own worktree off `m6-draft`, then merged. |
| B | 3, 5, 6, 7 | In order on `m6-draft`. |
| C | 8 | The close-out, on `m6-finding` after Ben approves the plan. |

Each task was drafted by building it for real, test-first, on `m6-draft`, then writing its section from the verified code; each was reviewed, and its fixes are folded into its section.

## Tasks

### Task 1: Full-text search in burrow-core

**Files:**
- Create: `crates/burrow-core/src/search.rs`, `crates/burrow-core/src/search/tests.rs`
- Modify: `crates/burrow-core/src/frontmatter/mod.rs`, `parse.rs` and `tests.rs` (a new `Prop::scalar_spans`: every leaf scalar of a value, so search skips a read-only value's inner keys and comments), `crates/burrow-core/src/lib.rs` (`pub mod search;`), `crates/burrow-core/Cargo.toml` (`memchr = "2"`: already in the tree through `regex`, so it adds no new crate; its SIMD `memmem` and `memchr_iter` keep a search over the fixture's 70 MB well inside PERF-05), `crates/burrow-core/examples/index_bench.rs` (the search half of PERF-05)

**Interfaces (contract with Tasks 3, 5 and 7):**
```rust
/// A parsed query: words and "quoted phrases", folded. Empty when the input
/// has no terms (only spaces or empty quotes).
#[derive(Clone, Debug, Default)]
pub struct Query { /* private */ }
impl Query {
    pub fn parse(input: &str) -> Query;
    /// Find in note's text as one phrase, exactly as typed (quotes, and
    /// spaces at its ends, included); only empty text is empty (§20).
    pub fn phrase(text: &str) -> Query;
    pub fn is_empty(&self) -> bool;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineHit {
    pub line: i32,                       // 0-based line in the note's text
    pub ranges: Vec<Range<usize>>,       // bytes in that line, ascending, apart
    pub snippet: String,                 // trimmed, cut around the first match
    pub snippet_ranges: Vec<Range<usize>>, // the matches in `snippet`
    pub property: Option<String>,        // the key, for a front-matter value
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteResult {
    pub path: PathBuf,
    pub title: String,
    pub title_ranges: Vec<Range<usize>>,
    pub matches: usize,
    pub lines: Vec<LineHit>,
    pub more_lines: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Results { pub total: usize, pub notes: Vec<NoteResult> }

pub const MAX_LINES: usize = 5;

#[derive(Default)]
pub struct Corpus { /* private */ }
impl Corpus {
    pub fn build(root: &Path, notes: &[PathBuf]) -> Corpus;
    pub fn update(&mut self, path: &Path, text: &str);
    pub fn add_file(&mut self, path: &Path);
    pub fn remove(&mut self, path: &Path);
    pub fn rename(&mut self, from: &Path, to: &Path);
    pub fn search(&self, query: &Query) -> Results;
    /// Added: roughly how many bytes the corpus holds (for the bench).
    pub fn heap_size(&self) -> usize;
}

/// One match in a note (ED-21 counts and steps by these).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchGroup {
    pub line: i32,
    /// The match's visible pieces, ascending, bytes in the line: several when
    /// it crosses formatting marks.
    pub ranges: Vec<Range<usize>>,
    pub property: Option<String>,
}

/// Every match of any term, one entry per match.
pub fn match_groups(text: &str, query: &Query) -> Vec<MatchGroup>;
/// `match_groups` flattened: one entry per visible piece.
pub fn matches_in(text: &str, query: &Query) -> Vec<(i32, Range<usize>, Option<String>)>;

// Added in frontmatter::Prop:
/// The bytes of every scalar in the value, as written (with quotes): the
/// value itself, a list's items, a nested map's values but not its keys,
/// recursively. Comments, anchors, tags and a block scalar's header line are
/// left out.
pub scalar_spans: Vec<Range<usize>>,
```
`Query` is `Send` and `Clone`, so the app can send it to the worker. `match_groups` and `matches_in` list every hit of any term, even when the text lacks one of them (they highlight what is there). The file also holds what Tasks 3 and 7 added on top: `Corpus::text` and `Corpus::texts` (Task 3), and `Query::phrase` (Task 7, as ruled in the review of the rulings: no trimming). Task 7's `front_value_keys` was removed once find took its rows from `MatchGroup::property`.

**What highlighting receives (Tasks 5 and 7):** matching skips the formatting marks the editor hides (§20, "Search and find match across formatting marks"), so every range is visible text only. One match that crosses a mark (`"some bold"` on `Some **bold**`) is several ranges: `LineHit.ranges` and `matches_in` list the pieces flat, ascending and apart, and `MatchGroup.ranges` keeps one match's pieces together. `matches` and `total` count matches, not pieces.

**Storage (§20, "Search keeps one copy of the vault's text"):** each note's text is held once. A note whose folding is only ASCII lowercasing is lowercased into a scratch buffer during each search (reused from note to note) and matched with `memmem`. Only its front matter lines and lines with marks are folded, line by line. Other notes also keep a folded copy of their visible text. No new dependency: on the fixture, a case-insensitive aho-corasick automaton was 3 to 6 times slower than this.

**Verification:** unit-tested. `search/tests.rs` has 38 example tests and two property tests: one checks ranges against `search` over 400 cases, the other checks both storage paths against a line-by-line reference over 1,000 cases. `frontmatter/tests.rs` adds `scalar_spans_are_the_values_leaves`. Also run: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check`. The PERF-05 bench, `cargo run --release -p burrow-core --example index_bench`, prints PASS on every search line. On Ben's 12-thread desktop, search medians are 8 to 48 ms against 150 ms, `matches_in` on the 1 MB note takes 5.8 ms, `match_groups` on one 580 KB line holding 40,000 marks takes 11.3 ms (16 ms budget; 8.3 ms of it is the Markdown parse), and the corpus holds 70.1 MB, 1.01× the notes' bytes. `search/tests.rs` also checks that one long line stays linear.

- [x] **Step 1: Write the failing tests**

Create `crates/burrow-core/src/search/tests.rs`:

````rust
// `vec![a..b]` is a list of one range here, not a range of numbers.
#![allow(clippy::single_range_in_vec_init)]

use super::*;
use std::fs;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn terms(input: &str) -> Vec<String> {
    Query::parse(input).terms
}

/// A corpus over in-memory notes.
fn corpus(notes: &[(&str, &str)]) -> Corpus {
    let mut c = Corpus::default();
    for (path, text) in notes {
        c.update(Path::new(path), text);
    }
    c
}

fn search(c: &Corpus, query: &str) -> Results {
    c.search(&Query::parse(query))
}

fn paths(r: &Results) -> Vec<String> {
    r.notes
        .iter()
        .map(|n| n.path.to_string_lossy().into_owned())
        .collect()
}

/// The one note's matching lines: `(line, ranges, property)`.
fn lines_of(r: &Results) -> Vec<(i32, Vec<Range<usize>>, Option<String>)> {
    assert_eq!(r.notes.len(), 1, "{r:?}");
    r.notes[0]
        .lines
        .iter()
        .map(|l| (l.line, l.ranges.clone(), l.property.clone()))
        .collect()
}

#[test]
fn corpus_is_send() {
    fn assert_send<T: Send>() {}
    assert_send::<Corpus>();
    assert_send::<Query>();
}

#[test]
fn parse_words_and_phrases() {
    assert_eq!(terms("Foo  \"Bar baz\" qux"), vec!["foo", "bar baz", "qux"]);
    // A quote inside a word starts a phrase.
    assert_eq!(terms("foo\"bar baz\""), vec!["foo", "bar baz"]);
    // Repeated terms count once.
    assert_eq!(terms("a A \"a\""), vec!["a"]);
}

#[test]
fn parse_unmatched_quote_is_a_phrase_to_the_end() {
    assert_eq!(terms("foo \"bar baz"), vec!["foo", "bar baz"]);
}

#[test]
fn parse_empty() {
    for input in ["", "   ", "\"\"", "\" \"", " \"  \"  "] {
        assert!(Query::parse(input).is_empty(), "{input:?}");
    }
    assert!(!Query::parse("x").is_empty());
    assert_eq!(
        Corpus::default().search(&Query::parse("")),
        Results::default()
    );
}

#[test]
fn parse_folds_case_and_accents() {
    assert_eq!(terms("CAFÉ Crème"), vec!["cafe", "creme"]);
    // A phrase's ends are trimmed; a line break in it is a space.
    assert_eq!(terms("\" a\nb \""), vec!["a b"]);
}

#[test]
fn a_word_matches_anywhere_in_a_word() {
    let c = corpus(&[("n.md", "restic and forest")]);
    let r = search(&c, "rest");
    assert_eq!(lines_of(&r), vec![(0, vec![0..4, 13..17], None)]);
    assert_eq!(r.notes[0].matches, 2);
    assert_eq!(r.total, 2);
}

#[test]
fn case_and_accents_fold_with_ranges_in_the_original() {
    let c = corpus(&[("n.md", "Café CRÈME")]);
    assert_eq!(
        lines_of(&search(&c, "cafe creme")),
        vec![(0, vec![0..5, 6..12], None)]
    );
    let c = corpus(&[("n.md", "plain cafe")]);
    assert_eq!(lines_of(&search(&c, "CAFÉ")), vec![(0, vec![6..10], None)]);
    // Decomposed text: the accent's combining mark is part of the match.
    let c = corpus(&[("n.md", "Cafe\u{301} au lait")]);
    assert_eq!(lines_of(&search(&c, "cafe")), vec![(0, vec![0..6], None)]);
}

#[test]
fn expansions_keep_ranges_on_char_boundaries() {
    let text = "İstanbul 한국 ﬁle";
    let c = corpus(&[("n.md", text)]);
    // İ lowers to i (two bytes to one).
    assert_eq!(lines_of(&search(&c, "ist")), vec![(0, vec![0..4], None)]);
    // 한 decomposes to three jamo; a match inside it covers the whole
    // syllable.
    assert_eq!(
        lines_of(&search(&c, "\u{1112}")),
        vec![(0, vec![10..13], None)]
    );
    assert_eq!(lines_of(&search(&c, "한국")), vec![(0, vec![10..16], None)]);
    // The ligature is its own character.
    assert_eq!(lines_of(&search(&c, "ﬁ")), vec![(0, vec![17..20], None)]);
    assert!(search(&c, "fi").notes.is_empty());
    for q in ["ist", "\u{1112}", "한국", "ﬁ", "l"] {
        for line in &search(&c, q).notes[0].lines {
            for r in &line.ranges {
                assert!(text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
            }
        }
    }
}

#[test]
fn every_term_must_be_somewhere_in_the_note() {
    let note = "---\nstatus: backup\n---\nbody about servers\n";
    let c = corpus(&[("Router notes.md", note), ("Other.md", "backup server")]);
    // One term in the title, one in a value, one in the body.
    let r = search(&c, "router backup server");
    assert_eq!(paths(&r), vec!["Router notes.md"]);
    assert_eq!(r.notes[0].title_ranges, vec![0..6]);
    assert_eq!(
        lines_of(&r),
        vec![
            (1, vec![8..14], Some("status".into())),
            (3, vec![11..17], None)
        ]
    );
    assert_eq!(r.notes[0].matches, 3);
    assert!(search(&c, "router missing").notes.is_empty());
}

#[test]
fn front_matter_keys_are_not_searched() {
    let c = corpus(&[("n.md", "---\nstatus: draft\n---\nbody\n")]);
    assert!(search(&c, "status").notes.is_empty());
    let r = search(&c, "draft");
    assert_eq!(lines_of(&r), vec![(1, vec![8..13], Some("status".into()))]);
    let hit = &r.notes[0].lines[0];
    assert_eq!(hit.snippet, "status: draft");
    assert_eq!(hit.snippet_ranges, vec![8..13]);
}

#[test]
fn comments_and_fences_are_not_searched() {
    let c = corpus(&[(
        "n.md",
        "---\n# secret comment\ntags: [alpha, beta] # trailing\n---\nbody\n",
    )]);
    assert!(search(&c, "secret").notes.is_empty());
    assert!(search(&c, "trailing").notes.is_empty());
    assert!(search(&c, "---").notes.is_empty());
    assert!(search(&c, "a, b").notes.is_empty());
    assert_eq!(
        lines_of(&search(&c, "beta")),
        vec![(2, vec![14..18], Some("tags".into()))]
    );
}

#[test]
fn block_list_items_name_their_property() {
    let c = corpus(&[("n.md", "---\ntags:\n  - alpha\n  - beta\nsame: beta\n---\n")]);
    assert_eq!(
        lines_of(&search(&c, "beta")),
        vec![
            (3, vec![4..8], Some("tags".into())),
            (4, vec![6..10], Some("same".into()))
        ]
    );
}

#[test]
fn invalid_front_matter_is_searched_as_text() {
    let c = corpus(&[("n.md", "---\nkey: [unclosed\n---\nbody\n")]);
    assert_eq!(lines_of(&search(&c, "key")), vec![(1, vec![0..3], None)]);
}

#[test]
fn snippets_are_trimmed_and_cut_around_the_first_match() {
    let c = corpus(&[("n.md", "   hello world  ")]);
    let r = search(&c, "world");
    let hit = &r.notes[0].lines[0];
    assert_eq!(hit.ranges, vec![9..14]);
    assert_eq!(hit.snippet, "hello world");
    assert_eq!(hit.snippet_ranges, vec![6..11]);

    let long = format!("{}needle{} needle", "a ".repeat(200), " b".repeat(200));
    let c = corpus(&[("n.md", &long)]);
    let r = search(&c, "needle");
    let hit = &r.notes[0].lines[0];
    assert_eq!(hit.ranges, vec![400..406, long.len() - 6..long.len()]);
    assert!(hit.snippet.starts_with('…') && hit.snippet.ends_with('…'));
    // The second match is outside the window.
    assert_eq!(hit.snippet_ranges.len(), 1);
    assert_eq!(&hit.snippet[hit.snippet_ranges[0].clone()], "needle");
}

#[test]
fn at_most_five_lines_then_a_count() {
    let text = "word word\nword\nnone\nword\nword\nword\nword\nword\n";
    let c = corpus(&[("n.md", text)]);
    let r = search(&c, "word");
    let n = &r.notes[0];
    assert_eq!(n.lines.len(), MAX_LINES);
    assert_eq!(
        n.lines.iter().map(|l| l.line).collect::<Vec<_>>(),
        vec![0, 1, 3, 4, 5]
    );
    assert_eq!(n.lines[0].ranges, vec![0..4, 5..9]);
    assert_eq!(n.more_lines, 2);
    assert_eq!(n.matches, 8);
    assert_eq!(r.total, 8);
}

#[test]
fn title_matches_first_then_path_order() {
    let c = corpus(&[
        ("c.md", "a zebra"),
        ("a.md", "zebra"),
        ("b/Zebra crossing.md", "nothing here"),
        ("d.md", "no"),
    ]);
    let r = search(&c, "zebra");
    assert_eq!(paths(&r), vec!["b/Zebra crossing.md", "a.md", "c.md"]);
    let t = &r.notes[0];
    assert_eq!(t.title, "Zebra crossing");
    assert_eq!(t.title_ranges, vec![0..5]);
    assert!(t.lines.is_empty());
    assert_eq!(r.total, 3);
}

#[test]
fn total_counts_title_matches() {
    let c = corpus(&[("Server room.md", "server and server")]);
    let r = search(&c, "server");
    assert_eq!(r.notes[0].matches, 3);
    assert_eq!(r.total, 3);
}

#[test]
fn overlapping_matches_are_one() {
    let c = corpus(&[("n.md", "forest")]);
    let r = search(&c, "rest forest");
    assert_eq!(lines_of(&r), vec![(0, vec![0..6], None)]);
    assert_eq!(r.total, 1);
}

#[test]
fn line_breaks_match_the_editors_lines() {
    let c = corpus(&[("n.md", "one\r\ntwo\rthree\u{2029}four needle\n")]);
    assert_eq!(
        lines_of(&search(&c, "needle")),
        vec![(3, vec![5..11], None)]
    );
    // A phrase never spans a line break.
    let c = corpus(&[("n.md", "the end\nstart here")]);
    assert!(search(&c, "\"end start\"").notes.is_empty());
}

#[test]
fn update_remove_and_rename() {
    let mut c = corpus(&[
        ("dir/a.md", "apple"),
        ("dirt/b.md", "apple"),
        ("c.md", "apple"),
    ]);
    c.update(Path::new("c.md"), "pear");
    assert_eq!(paths(&search(&c, "apple")), vec!["dir/a.md", "dirt/b.md"]);
    assert_eq!(paths(&search(&c, "pear")), vec!["c.md"]);

    c.rename(Path::new("c.md"), Path::new("x/Kiwi.md"));
    assert_eq!(paths(&search(&c, "pear")), vec!["x/Kiwi.md"]);
    assert_eq!(paths(&search(&c, "kiwi")), vec!["x/Kiwi.md"]);

    // A folder moves with everything in it; a sibling with a longer name
    // stays.
    c.rename(Path::new("dir"), Path::new("moved"));
    assert_eq!(paths(&search(&c, "apple")), vec!["dirt/b.md", "moved/a.md"]);

    // Renaming onto an existing note replaces it.
    c.rename(Path::new("dirt/b.md"), Path::new("moved/a.md"));
    assert_eq!(paths(&search(&c, "apple")), vec!["moved/a.md"]);

    c.remove(Path::new("moved"));
    assert!(search(&c, "apple").notes.is_empty());
    c.remove(Path::new("x/Kiwi.md"));
    assert!(search(&c, "pear").notes.is_empty());

    // A note renamed to another extension isn't a note.
    c.update(Path::new("plum.md"), "plum");
    c.rename(Path::new("plum.md"), Path::new("plum.txt"));
    assert!(search(&c, "plum").notes.is_empty());
    // A file renamed to `.md` is a note whose text isn't known yet.
    c.rename(Path::new("plum.txt"), Path::new("plum.md"));
    assert_eq!(paths(&search(&c, "plum")), vec!["plum.md"]);
    // Only notes are kept.
    c.update(Path::new("image.png"), "plum");
    c.add_file(Path::new("other.png"));
    assert_eq!(paths(&search(&c, "plum")), vec!["plum.md"]);
    assert!(search(&c, "other").notes.is_empty());
}

#[test]
fn add_file_is_title_only_until_updated() {
    let mut c = Corpus::default();
    c.add_file(Path::new("New note.md"));
    let r = search(&c, "new");
    assert_eq!(paths(&r), vec!["New note.md"]);
    assert!(r.notes[0].lines.is_empty());
    c.update(Path::new("New note.md"), "body");
    assert_eq!(paths(&search(&c, "body")), vec!["New note.md"]);
    // A known note keeps its text.
    c.add_file(Path::new("New note.md"));
    assert_eq!(paths(&search(&c, "body")), vec!["New note.md"]);
}

#[test]
fn build_reads_files_and_survives_bad_ones() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("sub")).unwrap();
    fs::write(dir.path().join("A.md"), "alpha text\n").unwrap();
    fs::write(dir.path().join("sub/B.md"), "beta text\n").unwrap();
    fs::write(dir.path().join("Bad text.md"), [0xFF, 0xFE, 0x00]).unwrap();
    fs::write(dir.path().join("pic.png"), "text").unwrap();
    let files = vec![
        p("A.md"),
        p("sub/B.md"),
        p("Bad text.md"),
        p("Gone text.md"),
        p("pic.png"),
    ];
    let c = Corpus::build(dir.path(), &files);
    // Unreadable notes are found by title only.
    assert_eq!(
        paths(&search(&c, "text")),
        vec!["Bad text.md", "Gone text.md", "A.md", "sub/B.md"]
    );
    assert_eq!(paths(&search(&c, "beta")), vec!["sub/B.md"]);
}

#[test]
fn matches_in_agrees_with_search() {
    let text = "---\ntitle: Café notes\ntags: [cafe]\n---\n# Cafés\n\nThe CAFE and the café.\n";
    let query = Query::parse("cafe");
    let c = corpus(&[("n.md", text)]);
    let from_search: Vec<(i32, Range<usize>, Option<String>)> = c.search(&query).notes[0]
        .lines
        .iter()
        .flat_map(|l| {
            l.ranges
                .iter()
                .map(|r| (l.line, r.clone(), l.property.clone()))
        })
        .collect();
    let found = matches_in(text, &query);
    assert_eq!(found, from_search);
    assert_eq!(
        found,
        vec![
            (1, 7..12, Some("title".into())),
            (2, 7..11, Some("tags".into())),
            (4, 2..7, None),
            (6, 4..8, None),
            (6, 17..22, None),
        ]
    );
}

#[test]
fn matches_in_lists_every_match_of_any_term() {
    // Highlighting shows whatever is there, even when a term is missing.
    assert_eq!(
        matches_in("alpha only\nalpha", &Query::parse("alpha beta")),
        vec![(0, 0..5, None), (1, 0..5, None)]
    );
    assert!(matches_in("alpha", &Query::parse("")).is_empty());
}

#[test]
fn a_phrase_query_is_the_text_as_typed() {
    // ED-21 (§20): find in note takes its whole text as one phrase, quotes
    // included.
    let text = "say \"hi there\" and hi, then there\n";
    let found = |q: &Query| {
        match_groups(text, q)
            .into_iter()
            .map(|g| g.ranges)
            .collect::<Vec<_>>()
    };
    assert_eq!(found(&Query::phrase("hi there")), vec![vec![5..13]]);
    assert_eq!(found(&Query::phrase("\"hi there\"")), vec![vec![4..14]]);
    // Exactly as typed (§20): spaces at the ends count.
    assert_eq!(found(&Query::phrase(" HI")), vec![vec![18..21]]);
    assert_eq!(found(&Query::phrase("hi ")), vec![vec![5..8]]);
    assert!(found(&Query::phrase("  HI ")).is_empty());
    // Only empty text is an empty query; spaces are searched for.
    assert!(Query::phrase("").is_empty());
    assert!(!Query::phrase("   ").is_empty());
    assert!(found(&Query::phrase("   ")).is_empty());
    assert_eq!(found(&Query::phrase(" ")).len(), 6);
}

mod props {
    use super::*;
    use proptest::prelude::*;

    /// Text from pieces that fold unevenly: accents both ways, expansions,
    /// every line break, front matter fences.
    fn text() -> impl Strategy<Value = String> {
        let pieces = prop::sample::select(vec![
            "a", "b", "A", "é", "e\u{301}", "\u{301}", "İ", "ß", "ẞ", "한", "ﬁ", " ", "\n", "\r\n",
            "\r", "\u{2029}", "---\n", "k: ", "# ", "\"",
        ]);
        prop::collection::vec(pieces, 0..40).prop_map(|v| v.concat())
    }

    fn query() -> impl Strategy<Value = String> {
        let pieces = prop::sample::select(vec![
            "a", "b", "E", "é", "i", "ß", "\u{1112}", "한", " ", "\"", "k",
        ]);
        prop::collection::vec(pieces, 0..6).prop_map(|v| v.concat())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(400))]

        #[test]
        fn ranges_are_whole_characters_and_agree(text in text(), q in query()) {
            let query = Query::parse(&q);
            let found = matches_in(&text, &query);
            let src = crate::markdown::Src::new(&text);
            let mut last: Option<(i32, usize)> = None;
            for (line, r, _) in &found {
                let l = src.line(*line);
                prop_assert!(r.start < r.end && r.end <= l.len());
                prop_assert!(l.is_char_boundary(r.start) && l.is_char_boundary(r.end));
                if let Some((pl, pe)) = last {
                    prop_assert!(*line > pl || (*line == pl && r.start >= pe));
                }
                last = Some((*line, r.end));
            }
            let c = corpus(&[("n.md", &text)]);
            let r = c.search(&query);
            if let Some(n) = r.notes.first() {
                let shown: Vec<(i32, Range<usize>, Option<String>)> = n
                    .lines
                    .iter()
                    .flat_map(|l| l.ranges.iter().map(|r| (l.line, r.clone(), l.property.clone())))
                    .collect();
                prop_assert_eq!(&found[..shown.len()], &shown[..]);
                for l in &n.lines {
                    for sr in &l.snippet_ranges {
                        prop_assert!(l.snippet.is_char_boundary(sr.start));
                        prop_assert!(l.snippet.is_char_boundary(sr.end));
                    }
                }
            }
        }
    }
}

#[test]
fn read_only_values_are_searched_by_their_leaves() {
    // A comment inside a block list makes it read-only.
    let c = corpus(&[(
        "n.md",
        "---\ntags:\n  - a\n  # secret note\n  - beta\n---\n",
    )]);
    assert!(search(&c, "secret").notes.is_empty());
    assert_eq!(
        lines_of(&search(&c, "beta")),
        vec![(4, vec![4..8], Some("tags".into()))]
    );
    // A nested map: its values, not its keys or comments.
    let c = corpus(&[(
        "n.md",
        "---\nmeta:\n  inner: val\n  # hidden\n  list:\n    - deep\n---\n",
    )]);
    for absent in ["inner", "hidden", "list"] {
        assert!(search(&c, absent).notes.is_empty(), "{absent}");
    }
    assert_eq!(
        lines_of(&search(&c, "val")),
        vec![(2, vec![9..12], Some("meta".into()))]
    );
    assert_eq!(
        lines_of(&search(&c, "deep")),
        vec![(5, vec![6..10], Some("meta".into()))]
    );
    // A block scalar: its lines, not its header's comment.
    let c = corpus(&[("n.md", "---\nnote: | # header\n  first\n  second\n---\n")]);
    assert!(search(&c, "header").notes.is_empty());
    assert_eq!(
        lines_of(&search(&c, "second")),
        vec![(3, vec![2..8], Some("note".into()))]
    );
}

#[test]
fn a_notes_text_is_read_back_as_given() {
    let mut c = corpus(&[("b.md", "bee\r\ntext"), ("a.md", "ay")]);
    c.add_file(Path::new("new.md"));
    c.add_file(Path::new("pic.png"));
    assert_eq!(c.text(Path::new("b.md")), Some("bee\r\ntext"));
    assert_eq!(c.text(Path::new("new.md")), Some(""), "title only");
    assert_eq!(c.text(Path::new("pic.png")), None);
    assert_eq!(c.text(Path::new("gone.md")), None);
    let all: Vec<(&Path, &str)> = c.texts().collect();
    assert_eq!(
        all,
        [
            (Path::new("a.md"), "ay"),
            (Path::new("b.md"), "bee\r\ntext"),
            (Path::new("new.md"), "")
        ]
    );
}

/// The one note's matches as `match_groups` gives them: `(line, pieces)`.
fn groups(text: &str, query: &str) -> Vec<(i32, Vec<Range<usize>>)> {
    match_groups(text, &Query::parse(query))
        .into_iter()
        .map(|g| (g.line, g.ranges))
        .collect()
}

#[test]
fn formatting_marks_are_skipped() {
    // §20: "Some bold" finds `Some **bold**`, and the match covers only
    // what shows.
    let text = "Some **bold** text";
    let c = corpus(&[("n.md", text)]);
    let r = search(&c, "\"some bold\"");
    assert_eq!(lines_of(&r), vec![(0, vec![0..5, 7..11], None)]);
    assert_eq!(r.notes[0].matches, 1);
    assert_eq!(groups(text, "\"some bold\""), vec![(0, vec![0..5, 7..11])]);
    assert_eq!(
        matches_in(text, &Query::parse("\"some bold\"")),
        vec![(0, 0..5, None), (0, 7..11, None)]
    );
    // Typing the marks doesn't match them.
    assert!(search(&c, "**bold**").notes.is_empty());
    assert!(search(&c, "*").notes.is_empty());
    assert!(groups(text, "**").is_empty());
}

#[test]
fn every_kind_of_mark_is_skipped() {
    let text = "*em* ~~strike~~ ==mark== `code`";
    assert_eq!(
        groups(text, "em strike mark code"),
        vec![
            (0, vec![1..3]),
            (0, vec![7..13]),
            (0, vec![18..22]),
            (0, vec![26..30])
        ]
    );
    assert_eq!(
        groups(text, "\"em strike\""),
        vec![(0, vec![1..3, 4..5, 7..13])]
    );
    for marks in ["~", "=", "`", "~~strike"] {
        assert!(groups(text, marks).is_empty(), "{marks}");
    }
}

#[test]
fn heading_marks_are_skipped_and_lines_never_shift() {
    let text = "# Title here\n## Sub ##\nSetext\n===\nnext";
    assert_eq!(groups(text, "\"title here\""), vec![(0, vec![2..12])]);
    assert_eq!(groups(text, "sub"), vec![(1, vec![3..6])]);
    assert!(groups(text, "#").is_empty());
    // A setext underline is a mark; the line after it keeps its number.
    assert!(groups(text, "===").is_empty());
    assert_eq!(groups(text, "next"), vec![(4, vec![0..4])]);
    assert_eq!(groups(text, "setext"), vec![(2, vec![0..6])]);
}

#[test]
fn nested_and_unclosed_marks() {
    assert_eq!(groups("***both***", "both"), vec![(0, vec![3..7])]);
    let text = "**bold _it_ x**";
    assert_eq!(
        groups(text, "\"bold it x\""),
        vec![(0, vec![2..7, 8..10, 11..13])]
    );
    // An unclosed mark is text.
    assert_eq!(groups("**bold", "bold"), vec![(0, vec![2..6])]);
    assert_eq!(groups("**bold", "**bold"), vec![(0, vec![0..6])]);
}

#[test]
fn code_spans_keep_their_text() {
    let text = "see `a*b*c` here";
    assert_eq!(groups(text, "a*b*c"), vec![(0, vec![5..10])]);
    assert_eq!(groups(text, "*"), vec![(0, vec![6..7]), (0, vec![8..9])]);
    assert_eq!(groups(text, "\"see a*b\""), vec![(0, vec![0..4, 5..8])]);
    // Inside a fenced block nothing is a mark.
    assert_eq!(groups("```\n**x**\n```\n", "**x**"), vec![(1, vec![0..5])]);
}

#[test]
fn links_stay_as_written() {
    let text = "[text](http://ex.com/x) [[Target|alias]]";
    for q in [
        "text",
        "ex.com",
        "target",
        "alias",
        "\"[[target|alias]]\"",
        "](http",
    ] {
        assert_eq!(groups(text, q).len(), 1, "{q}");
    }
}

#[test]
fn front_matter_ignores_marks() {
    let text = "---\ntitle: \"**x**\"\n---\n**y**\n";
    let c = corpus(&[("n.md", text)]);
    assert_eq!(
        lines_of(&search(&c, "**x**")),
        vec![(1, vec![8..13], Some("title".into()))]
    );
    assert!(search(&c, "**y**").notes.is_empty());
    assert_eq!(lines_of(&search(&c, "y")), vec![(3, vec![2..3], None)]);
}

#[test]
fn match_groups_are_one_per_match() {
    let text = "a **bold** and **bo**ld\nbold";
    let g = match_groups(text, &Query::parse("bold"));
    assert_eq!(
        g,
        vec![
            MatchGroup {
                line: 0,
                ranges: vec![4..8],
                property: None
            },
            MatchGroup {
                line: 0,
                ranges: vec![17..19, 21..23],
                property: None
            },
            MatchGroup {
                line: 1,
                ranges: vec![0..4],
                property: None
            },
        ]
    );
    let c = corpus(&[("n.md", text)]);
    let r = search(&c, "bold");
    assert_eq!(r.notes[0].matches, 3);
    assert_eq!(r.notes[0].lines[0].ranges, vec![4..8, 17..19, 21..23]);
    assert!(match_groups(text, &Query::parse("")).is_empty());
}

#[test]
fn only_notes_that_fold_beyond_ascii_case_keep_a_folded_copy() {
    let c = corpus(&[
        ("plain.md", "Plain TEXT with **marks** and ß → 日本"),
        ("accent.md", "Café"),
        ("crlf.md", "a\r\nb **c**\r\n"),
        ("cr.md", "a\rb"),
    ]);
    let folded = |p: &str| c.notes[Path::new(p)].body.folded.is_some();
    assert!(!folded("plain.md"));
    assert!(folded("accent.md"));
    // CRLF is plain ASCII; a lone CR (old Mac) still needs the copy.
    assert!(!folded("crlf.md"));
    assert!(folded("cr.md"));
    // A plain note holds its text and a few marks, nothing near a copy.
    let text = format!(
        "# Heading\n{}",
        "Plain words, **one** mark.\nNo marks on this line at all.\n".repeat(20)
    );
    let c = corpus(&[("long.md", &text)]);
    let body = &c.notes[Path::new("long.md")].body;
    assert!(body.folded.is_none());
    assert!(
        body.heap_size() < text.len() * 3 / 2,
        "{}",
        body.heap_size()
    );
}

/// The reference: each line folded into its visible text (marks dropped,
/// front matter outside values masked), every term found in it with
/// `str::match_indices`, hits merged, mapped back to whole characters and
/// cut into visible pieces. Returns the match count before widening and the
/// groups.
fn oracle(text: &str, query: &Query) -> (usize, Vec<MatchGroup>) {
    let front = Front::of(text);
    let src = crate::markdown::Src::new(text);
    // The marks straight from the parser's elements (not `marks_of`): a
    // byte is marked when a `Heading` or `Inline` element's marker covers
    // its line and column. The parser is the shared ground truth (§20: search
    // skips what the editor hides); the example tests pin each kind.
    let model = crate::markdown::parse(text);
    let markers: Vec<crate::markdown::Range> = (model.elements.iter())
        .filter(|e| {
            matches!(
                e.kind,
                crate::markdown::ElementKind::Heading | crate::markdown::ElementKind::Inline
            )
        })
        .flat_map(|e| e.markers.iter().copied())
        .collect();
    let starts: Vec<usize> = (0..src.line_count())
        .map(|l| src.offset(crate::markdown::Pos::new(l, 0)))
        .collect();
    let marked = |at: usize| {
        let l = starts.partition_point(|&s| s <= at) - 1;
        let p = crate::markdown::Pos::new(l as i32, (at - starts[l]) as i32);
        markers.iter().any(|m| m.start <= p && p < m.end)
    };
    let (mut count, mut out) = (0, Vec::new());
    for l in 0..src.line_count() {
        let line = src.line(l);
        let base = src.offset(crate::markdown::Pos::new(l, 0));
        // (folded start, raw start, raw end) of each visible character.
        let mut map: Vec<(usize, usize, usize)> = Vec::new();
        let mut proj = String::new();
        for (i, c) in line.char_indices() {
            if marked(base + i) {
                continue;
            }
            let before = proj.len();
            if front.as_ref().is_some_and(|f| f.masked(base + i)) {
                proj.push(MASK);
            } else {
                fold_char(c, &mut proj);
            }
            if proj.len() > before {
                map.push((before, i, i + c.len_utf8()));
            } else if let Some(last) = map.last_mut() {
                // A combining mark joins the character before it, even
                // across a hidden closing marker.
                last.2 = i + c.len_utf8();
            }
        }
        let mut hits: Vec<Range<usize>> = Vec::new();
        for t in &query.terms {
            hits.extend(proj.match_indices(t.as_str()).map(|(a, s)| a..a + s.len()));
        }
        hits.sort_by_key(|r| (r.start, r.end));
        let mut merged: Vec<Range<usize>> = Vec::new();
        for h in hits {
            match merged.last_mut() {
                Some(m) if h.start < m.end => m.end = m.end.max(h.end),
                _ => merged.push(h),
            }
        }
        count += merged.len();
        let at = |f: usize| map.iter().rev().find(|m| m.0 <= f).unwrap();
        let mut raw: Vec<Range<usize>> = Vec::new();
        for h in merged {
            let r = at(h.start).1..at(h.end - 1).2;
            match raw.last_mut() {
                Some(m) if r.start < m.end => m.end = m.end.max(r.end),
                _ => raw.push(r),
            }
        }
        for r in raw {
            let mut pieces: Vec<Range<usize>> = Vec::new();
            for i in r.clone() {
                if marked(base + i) {
                    continue;
                }
                match pieces.last_mut() {
                    Some(p) if p.end == i => p.end = i + 1,
                    _ => pieces.push(i..i + 1),
                }
            }
            let property = front
                .as_ref()
                .and_then(|f| f.property(base + pieces[0].start));
            out.push(MatchGroup {
                line: l,
                ranges: pieces,
                property,
            });
        }
    }
    (count, out)
}

mod oracle_props {
    use super::*;
    use proptest::prelude::*;

    /// Plain-ASCII text (the fast path) and text that folds (the folded
    /// copy), both with every kind of mark, links, code and front matter.
    fn text() -> impl Strategy<Value = String> {
        const ASCII: [&str; 25] = [
            "a", "b", "B", "ab ", " ", "\n", "**", "*", "_", "~~", "==", "`", "# ", "\n## ",
            "\n===\n", "[[", "]]", "|", "[", "](u)", "---\n", "k: ", "\"", "```\n", "\r\n",
        ];
        let plain = prop::collection::vec(prop::sample::select(ASCII.to_vec()), 0..40);
        let mut mixed = ASCII.to_vec();
        // ß and → fold to themselves and CRLF is plain (the text is still
        // matched in place); é, 한, a lone CR and a combining mark need the
        // folded copy.
        mixed.extend(["é", "ß", "→", "한", "\r", "\u{301}"]);
        let mixed = prop::collection::vec(prop::sample::select(mixed), 0..40);
        prop_oneof![plain, mixed].prop_map(|v| v.concat())
    }

    fn query() -> impl Strategy<Value = String> {
        let pieces = prop::sample::select(vec![
            "a", "b", "ab", " ", "\"", "*", "k", "é", "ß", "u", "|", "#",
        ]);
        prop::collection::vec(pieces, 1..6).prop_map(|v| v.concat())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn search_and_match_groups_agree_with_the_oracle(text in text(), q in query()) {
            let query = Query::parse(&q);
            let (count, want) = oracle(&text, &query);
            prop_assert_eq!(&match_groups(&text, &query), &want);
            // The forced folded copy agrees too.
            prop_assert_eq!(&match_groups_folded(&text, &query), &want);
            let flat: Vec<(i32, Range<usize>, Option<String>)> = want
                .iter()
                .flat_map(|g| g.ranges.iter().map(|r| (g.line, r.clone(), g.property.clone())))
                .collect();
            prop_assert_eq!(&matches_in(&text, &query), &flat);
            // A title that never matches, so the body decides.
            let c = corpus(&[("~.md", &text)]);
            let r = c.search(&query);
            // Search wants every term somewhere.
            let every = !query.is_empty() && query.terms.iter().all(|t| {
                let mut one = Query::default();
                one.push(t);
                !oracle(&text, &one).1.is_empty()
            });
            prop_assert_eq!(r.notes.is_empty(), !every);
            match r.notes.first() {
                None => {}
                Some(n) => {
                    prop_assert_eq!(n.matches, count);
                    let mut lines: Vec<i32> = want.iter().map(|g| g.line).collect();
                    lines.dedup();
                    let shown: Vec<(i32, Vec<Range<usize>>)> = n.lines.iter().map(|l| (l.line, l.ranges.clone())).collect();
                    let expect: Vec<(i32, Vec<Range<usize>>)> = lines
                        .iter()
                        .take(MAX_LINES)
                        .map(|l| (*l, want.iter().filter(|g| g.line == *l).flat_map(|g| g.ranges.clone()).collect()))
                        .collect();
                    prop_assert_eq!(shown, expect);
                    prop_assert_eq!(n.more_lines, lines.len().saturating_sub(MAX_LINES));
                }
            }
        }
    }
}

#[test]
fn a_combining_mark_after_a_closing_marker_stays_in_the_match() {
    assert_eq!(groups("a **b**\u{301} c", "b"), vec![(0, vec![4..5, 7..9])]);
}

#[test]
fn a_long_line_with_many_marks_stays_linear() {
    // The review's case (I1): one 566 KB line with 20,000 bold runs. Before
    // the fix this took about 470 ms in a release build; it must stay well
    // inside find's 16 ms there (the bench reports it). The bound here is
    // generous, for debug builds.
    let text = "word **bold** more text here ".repeat(20_000);
    let start = std::time::Instant::now();
    let g = match_groups(&text, &Query::parse("bold"));
    let r = corpus(&[("n.md", &text)]).search(&Query::parse("bold"));
    let took = start.elapsed();
    assert_eq!(g.len(), 20_000);
    assert_eq!(g[1].ranges, vec![36..40]);
    assert_eq!(r.total, 20_000);
    assert!(took < std::time::Duration::from_secs(2), "{took:?}");
}
````

Append to `crates/burrow-core/src/frontmatter/tests.rs` (the front-matter parser's new leaf spans, which search looks in):

````rust

/// What each of `p`'s scalar spans covers in `text`.
fn scalars<'a>(text: &'a str, p: &Prop) -> Vec<&'a str> {
    p.scalar_spans.iter().map(|r| &text[r.clone()]).collect()
}

#[test]
fn scalar_spans_are_the_values_leaves() {
    let t = note("a: plain # note\n");
    assert_eq!(scalars(&t, &one(&t)), vec!["plain"]);
    let t = note("a: \"quoted\"\n");
    assert_eq!(scalars(&t, &one(&t)), vec!["\"quoted\""]);
    let t = note("a:\n");
    assert!(one(&t).scalar_spans.is_empty());
    let t = note("a: [x, 'y'] # note\n");
    assert_eq!(scalars(&t, &one(&t)), vec!["x", "'y'"]);
    // A comment inside a block list: read-only, but its items are leaves.
    let t = note("a:\n  - x\n  # secret\n  - y\n");
    let p = one(&t);
    assert_eq!(p.read_only, Some(ReadOnly::CommentInList));
    assert_eq!(scalars(&t, &p), vec!["x", "y"]);
    // A nested map: its values, never its keys or comments.
    let t = note("a:\n  inner: val # c\n  # hidden\n  list:\n    - deep\n    - [z]\n");
    assert_eq!(scalars(&t, &one(&t)), vec!["val", "deep", "z"]);
    // A block scalar: its text, not its header.
    let t = note("a: | # header\n  first\n  second\n");
    assert_eq!(scalars(&t, &one(&t)), vec!["first\n  second"]);
    // Anchors and tags aren't text; an alias has none.
    let t = note("a: &anchor !!str tagged\nb: *anchor\n");
    let b = block(&t);
    assert_eq!(scalars(&t, &b.props[0]), vec!["tagged"]);
    assert!(b.props[1].scalar_spans.is_empty());
}
````

Add the module to `crates/burrow-core/src/lib.rs`, after `pub mod markdown;`:

```rust
pub mod search;
```

and create `crates/burrow-core/src/search.rs` holding only the test module, so the tests compile against nothing:

```rust
//! Full-text search (NAV-05, PERF-05).

#[cfg(test)]
mod tests;
```

- [x] **Step 2: Run them and see them fail**

Run: `cargo test -p burrow-core --lib search`
Expected: the crate fails to compile: `cannot find type Corpus` (and `Query`, `Results`, `MatchGroup`, `PathBuf`, `Range`), `cannot find function matches_in` (and `match_groups`, `marks_of`, `match_groups_folded`), `cannot find value MAX_LINES`, and `no field scalar_spans on type Prop`.

- [x] **Step 3: Implement**

Add to `[dependencies]` in `crates/burrow-core/Cargo.toml`, after `saphyr-parser`:

```toml
memchr = "2"
```

Give `frontmatter::Prop` its value's leaf scalars. Apply this change to `crates/burrow-core/src/frontmatter/mod.rs` and `parse.rs`: `Kind::Map` keeps its entries' values, `Walk::leaves` collects every scalar (sequence items, map values, never map keys; anchors, tags and a block scalar's header line left out; empty scalars and aliases none), and `prop()` fills the new `scalar_spans` field:

````diff
diff --git a/crates/burrow-core/src/frontmatter/mod.rs b/crates/burrow-core/src/frontmatter/mod.rs
index c450134..b87a58c 100644
--- a/crates/burrow-core/src/frontmatter/mod.rs
+++ b/crates/burrow-core/src/frontmatter/mod.rs
@@ -137,6 +137,12 @@ pub struct Prop {
     /// For an editable `Value::List`, the bytes of each item's scalar (with
     /// its quotes), in order. Empty otherwise.
     pub item_spans: Vec<Range<usize>>,
+    /// The bytes of every scalar in the value, as written (with quotes),
+    /// whether or not it can be edited: the value itself, a list's items, a
+    /// nested map's values but not its keys, recursively. Comments, anchors,
+    /// tags and a block scalar's header line are left out. What search
+    /// looks in (NAV-05).
+    pub scalar_spans: Vec<Range<usize>>,
     /// `Some` when the value can't be edited; `value` is then `Value::Empty`
     /// and `raw` still shows it.
     pub read_only: Option<ReadOnly>,
diff --git a/crates/burrow-core/src/frontmatter/parse.rs b/crates/burrow-core/src/frontmatter/parse.rs
index 6ea0724..a584f45 100644
--- a/crates/burrow-core/src/frontmatter/parse.rs
+++ b/crates/burrow-core/src/frontmatter/parse.rs
@@ -203,6 +203,8 @@ enum Kind<'a> {
     },
     Map {
         tagged: bool,
+        /// The entries' values, in order (keys aren't kept).
+        values: Vec<Node<'a>>,
     },
 }
 
@@ -309,18 +311,26 @@ impl<'a> Walk<'a> {
             }
             Event::MappingStart(anchor, tag) => {
                 let mut last = start;
+                let mut values = Vec::new();
+                let mut is_key = true;
                 let end = loop {
                     if let Some((Event::MappingEnd, close)) = self.events.peek() {
                         let close = *close;
                         self.events.next();
                         break self.collection_end(close, last);
                     }
-                    last = last.max(self.node()?.span.end);
+                    let node = self.node()?;
+                    last = last.max(node.span.end);
+                    if !is_key {
+                        values.push(node);
+                    }
+                    is_key = !is_key;
                 };
                 Node {
                     span: start..end,
                     kind: Kind::Map {
                         tagged: anchor != 0 || tag.is_some(),
+                        values,
                     },
                 }
             }
@@ -530,6 +540,8 @@ impl<'a> Walk<'a> {
             }
             _ => Vec::new(),
         };
+        let mut scalar_spans = Vec::new();
+        self.leaves(&value, &mut scalar_spans);
         let last = value_span.end.max(colon_end);
         Some(Entry {
             scalar_key,
@@ -540,12 +552,45 @@ impl<'a> Walk<'a> {
                 entry_span: self.line_start(key.span.start)..self.next_line(last),
                 value: value_out,
                 item_spans,
+                scalar_spans,
                 read_only,
                 raw: self.text[value_span].to_string(),
             },
         })
     }
 
+    /// The text of every scalar in `node`: itself, a sequence's items, a
+    /// map's values (never its keys), recursively. Anchors and tags are left
+    /// out, a block scalar starts on the line after its header, and empty
+    /// scalars and aliases have none.
+    fn leaves(&self, node: &Node<'a>, out: &mut Vec<Range<usize>>) {
+        match &node.kind {
+            Kind::Scalar { .. } if node.is_empty_scalar() => {}
+            Kind::Scalar { style, .. } => {
+                let mut start = self.after_properties(node.span.start).min(node.span.end);
+                if matches!(style, ScalarStyle::Literal | ScalarStyle::Folded)
+                    && matches!(self.bytes().get(start), Some(b'|' | b'>'))
+                {
+                    start = self.next_line(start).min(node.span.end);
+                }
+                if start < node.span.end {
+                    out.push(start..node.span.end);
+                }
+            }
+            Kind::Alias => {}
+            Kind::Seq { items, .. } => {
+                for item in items {
+                    self.leaves(item, out);
+                }
+            }
+            Kind::Map { values, .. } => {
+                for v in values {
+                    self.leaves(v, out);
+                }
+            }
+        }
+    }
+
     /// A value Burrow can edit, or why it can't.
     fn classify(&self, node: &Node<'a>, span: &Range<usize>) -> Result<Value, ReadOnly> {
         match &node.kind {
@@ -557,10 +602,10 @@ impl<'a> Walk<'a> {
                 })
             }
             Kind::Alias => Err(ReadOnly::AnchorOrAlias),
-            Kind::Map { tagged: true } | Kind::Seq { tagged: true, .. } => {
+            Kind::Map { tagged: true, .. } | Kind::Seq { tagged: true, .. } => {
                 Err(ReadOnly::AnchorOrAlias)
             }
-            Kind::Map { tagged: false } => Err(ReadOnly::Nested),
+            Kind::Map { tagged: false, .. } => Err(ReadOnly::Nested),
             Kind::Seq { items, .. } => {
                 let mut out = Vec::with_capacity(items.len());
                 for item in items {
````

Replace `crates/burrow-core/src/search.rs` with:

````rust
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
use crate::markdown::{self, ElementKind, Pos, Src};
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
        let front = Front::of(&text);
        let marks = marks_of(&text);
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
/// in note (ED-21) and for highlighting the open note (NAV-05). Runs on the
/// main thread on one note, so it must be fast on a 1 MB note (well under
/// 16 ms).
pub fn match_groups(text: &str, query: &Query) -> Vec<MatchGroup> {
    groups_in(&Body::new(Cow::Borrowed(text), false), query)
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
    match_groups(text, query)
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
            out.push(MASK);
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
/// of `text`, ascending and apart.
fn marks_of(text: &str) -> Vec<Range<u32>> {
    let model = markdown::parse(text);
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
````

- [x] **Step 4: Run them and see them pass**

Run: `cargo test -p burrow-core --lib search`
Expected: `test result: ok. 40 passed; 0 failed`. And `cargo test -p burrow-core --lib frontmatter::tests::scalar_spans` passes.

Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`
Expected: all pass, clean.

- [x] **Step 5: Add search to the PERF-05 bench**

Apply this change to `crates/burrow-core/examples/index_bench.rs`. It adds the module doc lines, the `search` import, `SEARCH_TARGET` and `SEARCH_RUNS`, and, at the end of `main`, the corpus fill timing (five runs), six search timings and `matches_in`:

````diff
diff --git a/crates/burrow-core/examples/index_bench.rs b/crates/burrow-core/examples/index_bench.rs
index 18cc1ab..fb5afea 100644
--- a/crates/burrow-core/examples/index_bench.rs
+++ b/crates/burrow-core/examples/index_bench.rs
@@ -1,18 +1,25 @@
-//! PERF-05 (indexing): `cargo run --release -p burrow-core --example index_bench [-- DIR]`.
+//! PERF-05 (indexing and search): `cargo run --release -p burrow-core --example index_bench [-- DIR]`.
 //!
 //! Writes the 5,000-note fixture vault into DIR (default `target/perf05-vault`,
 //! kept between runs), then times `vault::scan` plus `Index::build` five times
 //! and prints the median and p95 against the 3 s target. Also prints the first,
 //! cold run, the single-threaded build, one 3 KB `update`, and the query times.
+//! Then fills the search corpus five times (median and p95, and its size),
+//! times six kinds of search against the 150 ms target, `matches_in` on the
+//! largest note against 16 ms, and `match_groups` and search on one 566 KB
+//! line holding 40,000 marks.
 
 use burrow_core::fixture::write_fixture_vault;
 use burrow_core::index::Index;
+use burrow_core::search::{Corpus, Query, match_groups, matches_in};
 use burrow_core::vault::{self, EntryKind};
 use std::path::{Path, PathBuf};
 use std::time::{Duration, Instant};
 
 const TARGET: Duration = Duration::from_secs(3);
+const SEARCH_TARGET: Duration = Duration::from_millis(150);
 const RUNS: usize = 5;
+const SEARCH_RUNS: usize = 21;
 
 fn files(dir: &Path) -> Vec<PathBuf> {
     vault::scan(dir)
@@ -138,4 +145,114 @@ fn main() {
     time(&format!("property_values ({key})"), &mut || {
         ix.property_values(&key).len()
     });
+
+    drop(ix);
+
+    // PERF-05 (search): one call on this thread, as the worker makes it.
+    // The fill reads and parses every note (formatting marks, §20), on as
+    // many threads as `Index::build`.
+    let mut fills = Vec::new();
+    for _ in 0..RUNS {
+        let t = Instant::now();
+        drop(Corpus::build(&dir, &list));
+        fills.push(t.elapsed());
+    }
+    let (fill, fill_p95) = stats(fills);
+    let corpus = Corpus::build(&dir, &list);
+    println!(
+        "search corpus fill: median {:.0} ms, p95 {:.0} ms, {:.1} MB held ({:.2}x the notes' bytes)",
+        ms(fill),
+        ms(fill_p95),
+        corpus.heap_size() as f64 / 1e6,
+        corpus.heap_size() as f64 / bytes as f64,
+    );
+    // `server` is one of the fixture's filler words (`fixture::WORDS`), so
+    // nearly every note matches; `podman` is only a tag.
+    for (label, input) in [
+        ("rare word", "podman"),
+        ("common word", "server"),
+        ("two words", "garden budget"),
+        ("quoted phrase", "\"backup snapshot\""),
+        ("no hit", "zyzzyva"),
+        // A heading's `## ` is a mark: this phrase is matched across it.
+        ("heading phrase", "\"section 3\""),
+    ] {
+        let query = Query::parse(input);
+        let mut runs = Vec::new();
+        let mut found = (0, 0);
+        for _ in 0..SEARCH_RUNS {
+            let t = Instant::now();
+            let r = corpus.search(&query);
+            runs.push(t.elapsed());
+            found = (r.total, r.notes.len());
+        }
+        let (median, p95) = stats(runs);
+        let verdict = if median < SEARCH_TARGET && p95 < SEARCH_TARGET.mul_f64(1.5) {
+            "PASS"
+        } else {
+            "FAIL"
+        };
+        println!(
+            "PERF-05 search, {label} ({input}): median {:.1} ms, p95 {:.1} ms, {} results in {} notes (target {} ms median, p95 within 1.5x): {verdict}",
+            ms(median),
+            ms(p95),
+            found.0,
+            found.1,
+            ms(SEARCH_TARGET),
+        );
+    }
+
+    let largest = list
+        .iter()
+        .max_by_key(|p| std::fs::metadata(dir.join(p)).map_or(0, |m| m.len()))
+        .unwrap();
+    let text = std::fs::read_to_string(dir.join(largest)).unwrap();
+    let query = Query::parse("server");
+    let mut each = Vec::new();
+    let mut n = 0;
+    for _ in 0..SEARCH_RUNS {
+        let t = Instant::now();
+        n = matches_in(&text, &query).len();
+        each.push(t.elapsed());
+    }
+    let (median, worst) = stats(each);
+    println!(
+        "matches_in on a {} byte note: median {:.2} ms, p95 {:.2} ms, {n} matches (budget 16 ms)",
+        text.len(),
+        ms(median),
+        ms(worst),
+    );
+
+    // One long unwrapped paragraph full of marks (the review's case): find
+    // runs `match_groups` on the main thread per keystroke, 16 ms budget.
+    let long = "word **bold** more text here ".repeat(20_000);
+    let query = Query::parse("bold");
+    let mut each = Vec::new();
+    for _ in 0..SEARCH_RUNS {
+        let t = Instant::now();
+        n = match_groups(&long, &query).len();
+        each.push(t.elapsed());
+    }
+    let (median, worst) = stats(each);
+    println!(
+        "match_groups on one {} KB line with {} marks: median {:.2} ms, p95 {:.2} ms, {n} matches (budget 16 ms)",
+        long.len() / 1000,
+        2 * n,
+        ms(median),
+        ms(worst),
+    );
+    let mut one = Corpus::default();
+    one.update(Path::new("long.md"), &long);
+    let mut each = Vec::new();
+    for _ in 0..SEARCH_RUNS {
+        let t = Instant::now();
+        n = one.search(&query).total;
+        each.push(t.elapsed());
+    }
+    let (median, worst) = stats(each);
+    println!(
+        "search of that one note: median {:.2} ms, p95 {:.2} ms, {n} results",
+        ms(median),
+        ms(worst),
+    );
 }
````

Run: `cargo run --release -p burrow-core --example index_bench`
Expected: the six `PERF-05 search, …` lines end in `PASS`; `matches_in` on the largest note and `match_groups` on the long line are under 16 ms. On Ben's desktop (12 threads):

```
search corpus fill: median 88 ms, p95 93 ms, 70.1 MB held (1.01x the notes' bytes)
PERF-05 search, rare word (podman): median 14.5 ms, p95 16.4 ms, 396 results in 362 notes (target 150 ms median, p95 within 1.5x): PASS
PERF-05 search, common word (server): median 34.1 ms, p95 34.9 ms, 198157 results in 4970 notes (target 150 ms median, p95 within 1.5x): PASS
PERF-05 search, two words (garden budget): median 48.4 ms, p95 49.4 ms, 399528 results in 4954 notes (target 150 ms median, p95 within 1.5x): PASS
PERF-05 search, quoted phrase ("backup snapshot"): median 21.4 ms, p95 23.8 ms, 3585 results in 1155 notes (target 150 ms median, p95 within 1.5x): PASS
PERF-05 search, no hit (zyzzyva): median 7.8 ms, p95 8.4 ms, 0 results in 0 notes (target 150 ms median, p95 within 1.5x): PASS
PERF-05 search, heading phrase ("section 3"): median 22.0 ms, p95 22.6 ms, 4297 results in 1907 notes (target 150 ms median, p95 within 1.5x): PASS
matches_in on a 1042569 byte note: median 5.80 ms, p95 6.32 ms, 3023 matches (budget 16 ms)
match_groups on one 580 KB line with 40000 marks: median 11.34 ms, p95 12.42 ms, 20000 matches (budget 16 ms)
search of that one note: median 1.57 ms, p95 1.59 ms, 20000 results
```

- [x] **Step 6: Commit**

```bash
git add Cargo.lock crates/burrow-core/Cargo.toml crates/burrow-core/src/lib.rs crates/burrow-core/src/frontmatter/mod.rs crates/burrow-core/src/frontmatter/parse.rs crates/burrow-core/src/frontmatter/tests.rs crates/burrow-core/src/search.rs crates/burrow-core/src/search/tests.rs crates/burrow-core/examples/index_bench.rs
git commit -F - <<'MSG'
feat(core): full-text search corpus and queries (NAV-05, ED-21, PERF-05)

A Corpus holds every note's text once (§20). A note whose folding is only
ASCII lowercasing is matched in place: it is lowercased into a reused
scratch buffer and searched with memchr's memmem. Other notes also keep a
folded copy of their visible text (decomposed, marks dropped, lowercase;
line breaks as the editor's lines). Words and quoted phrases match
anywhere in a word, and every term must be somewhere in the note (title,
body or front-matter values).

Formatting marks the editor hides (bold, italic, strikethrough, highlight,
inline code, headings) are skipped when matching, and a match is reported
as its visible pieces. In front matter only a value's leaf scalars are
searched (the parser's new Prop::scalar_spans).

Results list title matches first, then path order, with up to five
matching lines per note, snippets cut as backlinks cut theirs, and the
property a front-matter match is in. match_groups gives one entry per
match for find in note, and matches_in flattens it for highlighting.
Query::phrase takes find's text exactly as typed. Long lines with many
marks stay linear. The PERF-05 bench now times the fill and search, and
one long line with many marks (VLT-07, TEST-01).

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>
MSG
```

(This landed in four commits: `f48f153` and the review fix `9bff6ee` on `m6-t1`; Ben's memory and formatting-marks rulings as `93f7e9a` on `m6-mem`; and the review of the rulings as `24e467e` on `m6-draft`, which also carries the other tasks' additions to these files. The steps above give the final result as one commit.)


### Task 2: Tag lookups in burrow-core

**Files:**
- Modify: `crates/burrow-core/src/index/mod.rs` (`notes_with_tag`; `fold`, `SNIPPET_MAX`, `SNIPPET_CONTEXT` become `pub(crate)`), `crates/burrow-core/src/index/tests.rs`, `crates/burrow-core/src/lib.rs` (`pub mod tags;`)
- Create: `crates/burrow-core/src/tags.rs` (`TagLine`, `tag_lines`, `tag_is_under`; its tests are inline)

**Interfaces:**
```rust
// index/mod.rs
impl Index {
    pub fn notes_with_tag(&self, tag: &str) -> Vec<PathBuf>;
}
// tags.rs
pub struct TagLine { pub line: i32, pub range: Range<usize>, pub snippet: String, pub in_front_matter: bool }
pub fn tag_lines(text: &str, tag: &str) -> Vec<TagLine>;
pub(crate) fn tag_is_under(name: &str, wanted_folded: &str) -> bool;
```

**Verification:** unit-tested (`cargo test -p burrow-core`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`).

- [x] **Step 1: Write the failing tests**

Add `pub mod tags;` to `lib.rs` (between `markdown` and `title`). Append to `crates/burrow-core/src/index/tests.rs`:

```rust
#[test]
fn notes_with_tag_nests_folds_and_follows_edits() {
    let mut ix = index(&[
        ("a.md", "---\ntags: [Work/Deep]\n---\n"),
        ("b.md", "#work and #ab\n`#work`\n"),
        ("c.md", "#worker #other\n"),
        ("d/e.md", "#WORK/x\n"),
    ]);
    assert_eq!(
        ix.notes_with_tag("work"),
        [p("a.md"), p("b.md"), p("d/e.md")]
    );
    assert_eq!(ix.notes_with_tag("#Work"), ix.notes_with_tag("work"));
    assert_eq!(ix.notes_with_tag("work/deep"), [p("a.md")]);
    assert_eq!(ix.notes_with_tag("a"), Vec::<PathBuf>::new());
    assert_eq!(ix.notes_with_tag("ab"), [p("b.md")]);
    assert!(ix.notes_with_tag("").is_empty());

    ix.update(Path::new("c.md"), "#work\n");
    assert_eq!(
        ix.notes_with_tag("work"),
        [p("a.md"), p("b.md"), p("c.md"), p("d/e.md")]
    );
    ix.update(Path::new("a.md"), "no tags\n");
    ix.remove(Path::new("b.md"));
    assert_eq!(ix.notes_with_tag("work"), [p("c.md"), p("d/e.md")]);
    ix.rename(Path::new("d/e.md"), Path::new("f.md"));
    assert_eq!(ix.notes_with_tag("work"), [p("c.md"), p("f.md")]);
}
++ b/crates/burrow-core/src/lib.rs
pub mod tags;
```

Create `crates/burrow-core/src/tags.rs` holding only a module doc, the types and `todo!()` bodies of `tag_lines`, plus this test module at the end:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str, tag: &str) -> Vec<(i32, String, bool)> {
        tag_lines(text, tag)
            .into_iter()
            .map(|t| (t.line, t.snippet, t.in_front_matter))
            .collect()
    }

    #[test]
    fn nesting_case_and_leading_hash() {
        let text = "#a one\n#a/b two\n#ab three\n#A four\n";
        let got: Vec<i32> = tag_lines(text, "a").iter().map(|t| t.line).collect();
        assert_eq!(got, [0, 1, 3]);
        assert_eq!(tag_lines(text, "#A"), tag_lines(text, "a"));
        let nested: Vec<i32> = tag_lines(text, "a/b").iter().map(|t| t.line).collect();
        assert_eq!(nested, [1]);
        assert!(tag_lines(text, "").is_empty());
        assert!(tag_lines(text, "#").is_empty());
    }

    #[test]
    fn range_covers_the_tag_with_its_hash() {
        let t = &tag_lines("see #proj/x now", "proj")[0];
        assert_eq!((t.line, t.range.clone()), (0, 4..11));
        assert!(!t.in_front_matter);
    }

    #[test]
    fn front_matter_only() {
        let text = "---\ntags:\n  - work\n  - Home\n---\nbody\n";
        let got = tag_lines(text, "home");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].line, 3);
        assert_eq!(&"  - Home"[got[0].range.clone()], "Home");
        assert_eq!(got[0].snippet, "");
        assert!(got[0].in_front_matter);
    }

    #[test]
    fn front_matter_single_string_and_flow_list() {
        let text = "---\ntags: a, b/c d\n---\n";
        let got = tag_lines(text, "b");
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].line, got[0].range.clone()), (1, 9..12));
        let text = "---\ntags: [x, a, a/z]\n---\n";
        let got: Vec<_> = tag_lines(text, "a")
            .iter()
            .map(|t| t.range.clone())
            .collect();
        assert_eq!(got, [10..11, 13..16]);
        let text = "---\ntags: [ab, a]\n---\n";
        assert_eq!(tag_lines(text, "a")[0].range, 11..12);
    }

    #[test]
    fn both_places_front_matter_first() {
        let text = "---\ntags: [a]\n---\nlater #a here\n";
        assert_eq!(
            lines(text, "a"),
            [(1, String::new(), true), (3, "later here".into(), false)]
        );
    }

    #[test]
    fn code_and_links_do_not_count() {
        let text = "`#a` and\n\n```\n#a\n```\n\n[x](#a)\n";
        assert!(tag_lines(text, "a").is_empty());
    }

    #[test]
    fn several_on_one_line_each_get_a_line_and_the_snippet_drops_them_all() {
        let got = tag_lines("buy #a milk #a/b and #c eggs", "a");
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].range, 4..6);
        assert_eq!(got[1].range, 12..16);
        for t in &got {
            assert_eq!(t.snippet, "buy milk and #c eggs");
        }
    }

    #[test]
    fn markers_are_stripped() {
        for (line, want) in [
            ("- item #a here", "item here"),
            ("  * item #a", "item"),
            ("12. item #a", "item"),
            ("- [ ] todo #a", "todo"),
            ("- [x] done #a", "done"),
            ("## Heading #a", "Heading"),
            ("#a starts the line", "starts the line"),
            ("   padded   #a   text   ", "padded text"),
        ] {
            assert_eq!(lines(line, "a"), [(0, want.to_string(), false)], "{line}");
        }
    }

    #[test]
    fn a_long_line_is_cut_around_the_tag() {
        let text = format!("{} #a {}", "x".repeat(400), "y".repeat(400));
        let s = &tag_lines(&text, "a")[0].snippet;
        assert!(s.starts_with('…') && s.ends_with('…'));
        assert!(s.contains("x x") || s.contains("x y") || s.contains("x"));
        assert!(s.len() < SNIPPET_MAX);
        let short = format!("{} #a", "é".repeat(350));
        let s = &tag_lines(&short, "a")[0].snippet;
        assert!(s.starts_with('…') && !s.ends_with('…'));
    }
}
```

- [x] **Step 2: Run and see them fail**

Run: `cargo test -p burrow-core tags`
Expected: compile error (`notes_with_tag` missing) or panics from `todo!()`.

- [x] **Step 3: Implement**

In `crates/burrow-core/src/index/mod.rs`: make `SNIPPET_MAX` and `SNIPPET_CONTEXT` `pub(crate) const`, make `fold` `pub(crate) fn fold`, and add this method to `impl Index`, just before `property_names`:

```rust
    /// NAV-06: the notes carrying `tag` or a tag nested under it (`a` finds
    /// `a` and `a/b`, not `ab`), compared as `tags()` compares names
    /// (case-insensitive, NFC). Path order. A leading `#` in `tag` is ignored.
    pub fn notes_with_tag(&self, tag: &str) -> Vec<PathBuf> {
        let wanted = fold(tag.trim_start_matches('#').trim_end_matches('/'));
        self.notes
            .iter()
            .filter(|(_, stored)| {
                stored
                    .info
                    .tags
                    .iter()
                    .any(|t| crate::tags::tag_is_under(t, &wanted))
            })
            .map(|(path, _)| path.clone())
            .collect()
    }
```

Replace `crates/burrow-core/src/tags.rs` with the following (the test module from Step 1 follows it unchanged):

```rust
//! Where a note uses a tag (NAV-06, LINK-04): the lines behind the tag
//! filter. Which notes carry a tag is `Index::notes_with_tag`; this finds
//! the uses inside one note's text.

use crate::index::{SNIPPET_CONTEXT, SNIPPET_MAX, fold, front};
use crate::markdown::{self, Src};
use std::ops::Range;

/// Where a note uses a tag (NAV-06, C3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagLine {
    /// 0-based line in the note's text.
    pub line: i32,
    /// The tag's byte range in that line (with its `#` for a body tag; the
    /// item for a front-matter `tags` entry).
    pub range: Range<usize>,
    /// The line as plain text for the filter's snippet: trimmed, list and
    /// task markers and heading `#`s dropped, every tag occurrence of the
    /// filtered tag removed, runs of spaces collapsed; cut like
    /// `index::Backlink` snippets. Empty for a front-matter `tags` entry.
    pub snippet: String,
    /// True for a front-matter `tags` entry.
    pub in_front_matter: bool,
}

/// Whether `name` is the already folded `wanted` or nested under it.
pub(crate) fn tag_is_under(name: &str, wanted: &str) -> bool {
    let name = fold(name.trim_end_matches('/'));
    !wanted.is_empty()
        && (name == wanted
            || name
                .strip_prefix(wanted)
                .is_some_and(|rest| rest.starts_with('/')))
}

/// Every use of `tag` (or a tag nested under it) in `text`, in line order:
/// front-matter `tags` items first, then body tags as the parser finds them
/// (`markdown::parse(text).tags`, so code, links and the like never count).
pub fn tag_lines(text: &str, tag: &str) -> Vec<TagLine> {
    let wanted = fold(tag.trim_start_matches('#').trim_end_matches('/'));
    if wanted.is_empty() {
        return Vec::new();
    }
    let model = markdown::parse(text);
    let src = Src::new(text);
    let mut out = front_matter_uses(&src, &model, text, &wanted);

    for t in model.tags.iter().filter(|t| tag_is_under(&t.name, &wanted)) {
        let line = t.range.start.line;
        let range = t.range.start.col.max(0) as usize..t.range.end.col.max(0) as usize;
        let same_line: Vec<Range<usize>> = model
            .tags
            .iter()
            .filter(|o| o.range.start.line == line && tag_is_under(&o.name, &wanted))
            .map(|o| o.range.start.col.max(0) as usize..o.range.end.col.max(0) as usize)
            .collect();
        out.push(TagLine {
            line,
            range,
            snippet: snippet(src.line(line), &same_line),
            in_front_matter: false,
        });
    }
    out
}

/// The matching items of the front matter's `tags` property, read as the
/// index reads them, each found on its line.
fn front_matter_uses(src: &Src, model: &markdown::Model, text: &str, wanted: &str) -> Vec<TagLine> {
    let Some(block) = model.front_matter else {
        return Vec::new();
    };
    let items = front::read(text).tags;
    let last = block.end.line.min(src.line_count());
    let mut out = Vec::new();
    // Items sit after the `tags` key, in order: search forward from there.
    let mut line = (1..last)
        .find(|&l| src.line(l).trim_start().starts_with("tags"))
        .unwrap_or(1);
    // Past the key itself, so an item named `a` isn't found inside `tags`.
    let mut col = src.line(line).find(':').map_or(0, |c| c + 1);
    for item in items.iter().filter(|i| tag_is_under(i, wanted)) {
        let found = loop {
            if line >= last {
                break None;
            }
            match find_item(src.line(line), col, item) {
                Some(at) => break Some(at),
                None => {
                    line += 1;
                    col = 0;
                }
            }
        };
        let Some(start) = found else { break };
        col = start + item.len();
        out.push(TagLine {
            line,
            range: start..col,
            snippet: String::new(),
            in_front_matter: true,
        });
    }
    out
}

/// `item` in `line` at or after `from`, as a whole word: `a` isn't found in
/// `ab` or `b/a`.
fn find_item(line: &str, from: usize, item: &str) -> Option<usize> {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/');
    let mut at = from;
    while let Some(i) = line[at..].find(item) {
        let start = at + i;
        let end = start + item.len();
        let before = line[..start].chars().next_back();
        let after = line[end..].chars().next();
        if !before.is_some_and(word) && !after.is_some_and(word) {
            return Some(start);
        }
        at = start + line[start..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// The line without its list, task and heading markers, with `remove` (byte
/// ranges in `line`) taken out, spaces collapsed, cut around the first
/// removal.
fn snippet(line: &str, remove: &[Range<usize>]) -> String {
    let mut start = line.len() - line.trim_start().len();
    loop {
        let rest = &line[start..];
        let skip = marker_len(rest);
        if skip == 0 {
            break;
        }
        start += skip;
        start += line[start..].len() - line[start..].trim_start().len();
    }
    let end = line.trim_end().len().max(start);

    let mut out = String::new();
    let mut anchor = None;
    let push = |out: &mut String, s: &str| {
        for c in s.chars() {
            if c.is_whitespace() {
                if !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
            } else {
                out.push(c);
            }
        }
    };
    let mut at = start;
    let mut removals: Vec<&Range<usize>> = remove.iter().filter(|r| r.start >= start).collect();
    removals.sort_by_key(|r| r.start);
    for r in removals {
        if r.start < at {
            continue;
        }
        push(&mut out, &line[at..r.start.min(end)]);
        anchor.get_or_insert(out.len());
        at = r.end;
    }
    if at < end {
        push(&mut out, &line[at..end]);
    }
    let text = out.trim_end();
    let anchor = anchor.unwrap_or(0).min(text.len());
    if text.len() <= SNIPPET_MAX {
        return text.to_string();
    }
    let mut from = anchor.saturating_sub(SNIPPET_CONTEXT);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let mut to = (anchor + SNIPPET_CONTEXT).min(text.len());
    while !text.is_char_boundary(to) {
        to -= 1;
    }
    let lead = if from > 0 { "…" } else { "" };
    let trail = if to < text.len() { "…" } else { "" };
    format!("{lead}{}{trail}", &text[from..to])
}

/// The length of a list, task or heading marker at the start of `s` (0 when
/// there is none), not counting the space after it.
fn marker_len(s: &str) -> usize {
    let b = s.as_bytes();
    let spaced = |n: usize| b.get(n) == Some(&b' ');
    if matches!(b.first(), Some(b'-' | b'*' | b'+')) && spaced(1) {
        return 1;
    }
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && matches!(b.get(digits), Some(b'.' | b')')) && spaced(digits + 1) {
        return digits + 1;
    }
    if matches!(s.get(..3), Some("[ ]" | "[x]" | "[X]")) && spaced(3) {
        return 3;
    }
    let hashes = b.iter().take_while(|&&c| c == b'#').count();
    if (1..=6).contains(&hashes) && spaced(hashes) {
        return hashes;
    }
    0
}
```

- [x] **Step 4: Run and see them pass**

Run: `cargo test -p burrow-core && cargo clippy --workspace --all-targets -- -D warnings && cargo fmt --check`
Expected: all pass (279 burrow-core unit tests).

- [x] **Step 5: Commit**

```
git add -A
git commit -m "feat(core): notes and lines for a tag (NAV-06, LINK-04)"
```


### Task 3: The search service (worker thread)

**Requirements:** NAV-05, NAV-06 (data side), PERF-05, VLT-07, FILE-01, NOTE-07, spec §20 "Decided while planning milestone 6" (search corpus on a worker, generations, stale results dropped).

**Files:**
- Create: `crates/burrow/src/app/search_service.rs` (`Found`, `Kind`, `Job` (with `Reread`), `Reply`, `Worker`, `SearchService`; unit tests inline)
- Modify: `crates/burrow/src/app/vault.rs` (`Inner::search`; `start_indexing` starts the service; `begin_fill`, `search`, `tagged`, `ask_tagged`, `ask_waiting_tags`, `search_reply`; `push_index_ops` forwards every op; `close_all` drops the service; `window_closed` forgets the window; the rescan refills; test support `Searcher`, `start_search`, `found`; eleven tests)
- Modify: `crates/burrow/src/app/window/mod.rs` (`WinMsg::Found`, ignored for now), `crates/burrow/src/app/mod.rs` (`pub mod search_service;`)
- Modify: `crates/burrow-core/src/search.rs` (`Corpus::text`, `Corpus::texts`), `crates/burrow-core/src/search/tests.rs`
- `app/vault_index.rs` is unchanged: `IndexOp` needed no helper.

**Interfaces (contract with Tasks 5 and 6):**
```rust
// app/search_service.rs
pub enum Found {
    /// `Vault::search` results for generation `generation`.
    Search { generation: u64, query: String, results: Arc<search::Results> },
    /// `Vault::tagged` results: the notes using `tag`, in path order, each with
    /// the index's title and its `tags::TagLine`s (empty when none could be placed).
    Tagged { generation: u64, tag: String, notes: Arc<[(PathBuf, String, Vec<tags::TagLine>)]> },
    /// Not ready yet (the text, or for a tag the index); the answer follows.
    Indexing { generation: u64 },
}

// app/vault.rs
impl Vault {
    pub fn search(&self, win: WinId, generation: u64, query: &str);
    pub fn tagged(&self, win: WinId, generation: u64, tag: &str);
}

// app/window/mod.rs
pub enum WinMsg { /* … */ Found(crate::app::search_service::Found) }

// burrow-core search.rs
impl Corpus {
    pub fn text(&self, path: &Path) -> Option<&str>;
    pub fn texts(&self) -> impl Iterator<Item = (&Path, &str)>;
}
```
- **`gen` is `generation`:** `gen` is a reserved keyword in Rust 2024, so the field and parameter are named `generation`.
- **Staleness is per window and per kind:** a newer search never makes a pending tag answer stale, nor the reverse. A window should draw `generation` from one counter for both kinds, so `Found::Indexing { generation }` names the question it is about.
- **Ordering with `IndexChanged`:** `push_index_ops` sends each op to the worker synchronously, before `index_touched` schedules the debounced `WinMsg::IndexChanged`. The worker's queue is FIFO, so a query re-run on `IndexChanged` is answered from text that has the change.
- **Tag answers drop gone paths:** a path on the index's list that the corpus no longer holds (removed, trashed or renamed by a change in the same batch) is dropped. A note that is there keeps its row even when no use can be placed. After a failed fill the corpus is empty, so the answer is empty, as search's is.
- **Renames during a fill:** `SearchService::filled` sends `Job::Reread(destinations)`, and the worker reads those notes from the disk itself. There is no own-write filter, and the index gets no duplicate `Update`s. Every rename sent before the main thread handles the `Filled` reply is included.
- **No worker:** if the thread couldn't start, `search` and `tagged` send an empty `Found::Search` or `Found::Tagged` at once. A closed vault (`close_all`) sends nothing.
- **`BURROW_TRACE_INDEX_DELAY_MS`** now holds back the search fill too (for Task 5's "search while filling" check). `BURROW_TRACE_INDEX=1` prints `burrow: search: N notes read in T ms, M MB held (ready R ms after start)`.

**Verification:** unit-tested (5 service tests, 11 vault tests, 1 core test) and container-verified: run `t3-resp` (fixture vault, 5,000 notes, fill held back 6 s; screenshots `shots/t3-resp-2.png`, `shots/t3-resp-3.png`); fidelity r1, 0 FAIL.

- [x] **Step 1: The core accessors' failing test**

Append to `crates/burrow-core/src/search/tests.rs`:

```rust
#[test]
fn a_notes_text_is_read_back_as_given() {
    let mut c = corpus(&[("b.md", "bee\r\ntext"), ("a.md", "ay")]);
    c.add_file(Path::new("new.md"));
    c.add_file(Path::new("pic.png"));
    assert_eq!(c.text(Path::new("b.md")), Some("bee\r\ntext"));
    assert_eq!(c.text(Path::new("new.md")), Some(""), "title only");
    assert_eq!(c.text(Path::new("pic.png")), None);
    assert_eq!(c.text(Path::new("gone.md")), None);
    let all: Vec<(&Path, &str)> = c.texts().collect();
    assert_eq!(
        all,
        [
            (Path::new("a.md"), "ay"),
            (Path::new("b.md"), "bee\r\ntext"),
            (Path::new("new.md"), "")
        ]
    );
}
```

Run `cargo test -q -p burrow-core --lib search::tests::a_notes_text`. Expected: it fails to compile (`no method named text` / `texts`).

- [x] **Step 2: `Corpus::text` and `Corpus::texts`**

In `crates/burrow-core/src/search.rs`, inside `impl Corpus`, just before `heap_size`:

```diff
diff --git a/crates/burrow-core/src/search.rs b/crates/burrow-core/src/search.rs
index 7cff7d5..b0af28a 100644
--- a/crates/burrow-core/src/search.rs
+++ b/crates/burrow-core/src/search.rs
@@ -360,6 +360,19 @@ impl Corpus {
         results
     }
 
+    /// A note's text as given (empty while only its title is known), for
+    /// the tag filter's lines (NAV-06). `None` if it isn't a note here.
+    pub fn text(&self, path: &Path) -> Option<&str> {
+        self.notes.get(path).map(|n| n.text.as_str())
+    }
+
+    /// Every note and its text, in path order.
+    pub fn texts(&self) -> impl Iterator<Item = (&Path, &str)> {
+        self.notes
+            .iter()
+            .map(|(p, n)| (p.as_path(), n.text.as_str()))
+    }
+
     /// Roughly how many bytes the corpus holds on the heap: each note's text
     /// and folded copy, titles and front matter values (PERF-05).
     pub fn heap_size(&self) -> usize {
```

Run the test again. Expected: `1 passed`.

- [x] **Step 3: The service, `crates/burrow/src/app/search_service.rs`**

Create the file whole:

```rust
//! The search service (NAV-05, NAV-06, PERF-05): the vault's text, kept in
//! memory on one worker thread, and the questions windows ask of it.
//!
//! How it works (spec §20, "Decided while planning milestone 6"):
//! - **Its own read.** When the vault opens (and on a rescan) the worker
//!   fills a `search::Corpus` from the disk, off the main thread. Search
//!   never writes (FILE-01).
//! - **Kept current.** Every `IndexOp` the index gets is sent here too, down
//!   the same queue as the questions, so a question asked after a change is
//!   answered from text that has it. A note hidden for the trash is removed
//!   like any other (NOTE-07), and a restore adds it back.
//! - **Generations.** Each question carries the asking window's generation.
//!   The worker takes everything queued at once and answers only the newest
//!   question of each kind per window, after applying every change in the
//!   batch; the main thread drops any answer that isn't the newest asked.
//! - **Before the fill ends** a question gets `Found::Indexing` at once (the
//!   vault sends it) and its answer once the fill is done.
//!
//! No GTK in here: `Vault` wires it to the main loop.

use super::vault::WinId;
use super::vault_index::{self as vix, IndexOp};
use burrow_core::search::{Corpus, Query, Results};
use burrow_core::tags::{self, TagLine};
use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// What a window asked for, answered on the main thread.
#[allow(dead_code)] // Tasks 5 and 6 read the answers
#[derive(Clone, Debug)]
pub enum Found {
    /// `Vault::search` results for generation `generation`.
    Search {
        generation: u64,
        query: String,
        results: Arc<Results>,
    },
    /// `Vault::tagged` results: the notes using `tag`, in path order, each
    /// with its title (the index's) and its lines (`tags::tag_lines`; empty
    /// when none could be placed), for generation `generation`.
    Tagged {
        generation: u64,
        tag: String,
        notes: Arc<[(PathBuf, String, Vec<TagLine>)]>,
    },
    /// The vault's text (or, for a tag, the index) isn't ready yet; the
    /// answer for `generation` follows once it is.
    Indexing { generation: u64 },
}

/// The two kinds of question. A newer question makes older ones of the same
/// kind from that window stale; a search never makes a tag filter stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Search,
    Tagged,
}

/// What the main thread sends the worker, in order.
pub enum Job {
    /// Read the vault's notes into a new corpus (vault-relative paths).
    Fill {
        fill: u64,
        root: PathBuf,
        notes: Vec<PathBuf>,
    },
    /// A change the index got.
    Op(IndexOp),
    /// Read again, from the disk, every note the corpus holds at or under
    /// these paths: where renames during a fill put notes the fill may
    /// have missed under their old names.
    Reread(Vec<PathBuf>),
    Search {
        win: WinId,
        generation: u64,
        query: String,
    },
    /// `notes` are the index's notes using the tag, with titles; `None` when
    /// there is no index (its worker failed): every note is looked at.
    Tagged {
        win: WinId,
        generation: u64,
        tag: String,
        notes: Option<Vec<(PathBuf, String)>>,
    },
}

impl Job {
    /// Who asked and what, for a question.
    fn asker(&self) -> Option<(WinId, Kind)> {
        match self {
            Job::Search { win, .. } => Some((*win, Kind::Search)),
            Job::Tagged { win, .. } => Some((*win, Kind::Tagged)),
            Job::Fill { .. } | Job::Op(_) | Job::Reread(_) => None,
        }
    }
}

/// What the worker sends back.
#[derive(Debug)]
pub enum Reply {
    /// Fill `fill` is done: how many notes and bytes it holds, how long it
    /// took. `ok` is false if it panicked (the corpus is then empty).
    Filled {
        fill: u64,
        notes: usize,
        bytes: usize,
        took: Duration,
        ok: bool,
    },
    Found(WinId, Kind, Found),
}

/// The worker's state: the corpus. `run` is the whole of its work, so the
/// tests drive it without a thread.
#[derive(Default)]
pub struct Worker {
    corpus: Corpus,
    /// The vault the last fill read, for `Reread`.
    root: PathBuf,
}

impl Worker {
    /// One batch: every fill and change in order, then the newest question
    /// of each kind per window.
    pub fn run(&mut self, batch: Vec<Job>) -> Vec<Reply> {
        let mut replies = Vec::new();
        let mut asks: Vec<Job> = Vec::new();
        for job in batch {
            match job {
                Job::Fill { fill, root, notes } => {
                    replies.push(self.fill(fill, &root, &notes));
                    self.root = root;
                }
                Job::Reread(paths) => {
                    let read = catch_unwind(AssertUnwindSafe(|| self.reread(&paths)));
                    if read.is_err() {
                        eprintln!("burrow: search: a re-read panicked and was skipped");
                    }
                }
                Job::Op(op) => {
                    let applied = catch_unwind(AssertUnwindSafe(|| self.apply(&op)));
                    if applied.is_err() {
                        eprintln!("burrow: search: a change panicked and was skipped");
                    }
                }
                ask => {
                    let who = ask.asker();
                    asks.retain(|a| a.asker() != who);
                    asks.push(ask);
                }
            }
        }
        replies.extend(asks.into_iter().filter_map(|a| self.answer(a)));
        replies
    }

    fn fill(&mut self, fill: u64, root: &Path, notes: &[PathBuf]) -> Reply {
        // Developer check, as the index's: hold the read back so a test can
        // search (and change the vault) while it waits.
        if let Some(ms) = std::env::var("BURROW_TRACE_INDEX_DELAY_MS")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            std::thread::sleep(Duration::from_millis(ms));
        }
        let t = Instant::now();
        let built = catch_unwind(|| Corpus::build(root, notes));
        let ok = built.is_ok();
        if !ok {
            eprintln!("burrow: search: reading the vault panicked; search finds nothing");
        }
        self.corpus = built.unwrap_or_default();
        Reply::Filled {
            fill,
            notes: self.corpus.texts().count(),
            bytes: self.corpus.heap_size(),
            took: t.elapsed(),
            ok,
        }
    }

    /// `Job::Reread`. A note that can't be read now (gone, moved on, not
    /// text) keeps what the corpus has; a later change brings it.
    fn reread(&mut self, paths: &[PathBuf]) {
        let notes: Vec<PathBuf> = self
            .corpus
            .texts()
            .filter(|(p, _)| paths.iter().any(|d| p.starts_with(d)))
            .map(|(p, _)| p.to_path_buf())
            .collect();
        for p in notes {
            if let Some(text) = vix::read_text(&self.root, &p) {
                self.corpus.update(&p, &text);
            }
        }
    }

    fn apply(&mut self, op: &IndexOp) {
        let c = &mut self.corpus;
        match op {
            IndexOp::Update(p, text) => c.update(p, text),
            IndexOp::AddFile(p) => c.add_file(p),
            IndexOp::Remove(p) => c.remove(p),
            IndexOp::Rename(from, to) => c.rename(from, to),
        }
    }

    /// The answer to a question. A panic answers with nothing found rather
    /// than leave the window waiting.
    fn answer(&self, ask: Job) -> Option<Reply> {
        let (win, kind) = ask.asker()?;
        let found = match ask {
            Job::Search {
                generation, query, ..
            } => {
                let results = catch_unwind(AssertUnwindSafe(|| {
                    self.corpus.search(&Query::parse(&query))
                }))
                .unwrap_or_else(|_| {
                    eprintln!("burrow: search: a query panicked");
                    Results::default()
                });
                Found::Search {
                    generation,
                    query,
                    results: Arc::new(results),
                }
            }
            Job::Tagged {
                generation,
                tag,
                notes,
                ..
            } => {
                let found = catch_unwind(AssertUnwindSafe(|| self.tag_lines(&tag, notes)))
                    .unwrap_or_else(|_| {
                        eprintln!("burrow: search: a tag lookup panicked");
                        Vec::new()
                    });
                Found::Tagged {
                    generation,
                    tag,
                    notes: found.into(),
                }
            }
            Job::Fill { .. } | Job::Op(_) | Job::Reread(_) => return None,
        };
        Some(Reply::Found(win, kind, found))
    }

    /// NAV-06: each note's uses of `tag`. With the index's list every note
    /// on it that the corpus holds is kept, even one whose uses can't be
    /// placed; a path the corpus doesn't hold is gone (removed, trashed or
    /// renamed by a change in the same batch) and is dropped. After a failed
    /// fill the corpus is empty, so the answer is empty, as search's is.
    /// Without the index's list, the notes with a use are found by reading
    /// every note.
    fn tag_lines(
        &self,
        tag: &str,
        notes: Option<Vec<(PathBuf, String)>>,
    ) -> Vec<(PathBuf, String, Vec<TagLine>)> {
        match notes {
            Some(notes) => notes
                .into_iter()
                .filter_map(|(path, title)| {
                    let lines = tags::tag_lines(self.corpus.text(&path)?, tag);
                    Some((path, title, lines))
                })
                .collect(),
            None => self
                .corpus
                .texts()
                .filter_map(|(path, text)| {
                    let lines = tags::tag_lines(text, tag);
                    let title = path.file_stem()?.to_string_lossy().into_owned();
                    (!lines.is_empty()).then(|| (path.to_path_buf(), title, lines))
                })
                .collect(),
        }
    }
}

/// The worker's loop: take what is queued, all of it, and run it. Ends when
/// the main thread drops its end (the vault closed or switched).
fn work(jobs: mpsc::Receiver<Job>, out: relm4::Sender<Reply>) {
    let mut worker = Worker::default();
    while let Ok(first) = jobs.recv() {
        let mut batch = vec![first];
        batch.extend(jobs.try_iter());
        for reply in worker.run(batch) {
            if out.send(reply).is_err() {
                return;
            }
        }
    }
}

/// The main thread's half: the queue to the worker and what was asked.
pub struct SearchService {
    jobs: mpsc::Sender<Job>,
    /// The fill that counts, and whether it is done.
    fill: u64,
    filled: bool,
    /// When the fill in flight began, for the trace.
    started: Instant,
    /// Where renames during the fill put things: the fill may have read
    /// those notes under their old names, so they are read again.
    renamed: Vec<PathBuf>,
    /// The newest generation each window asked of each kind.
    latest: HashMap<(WinId, Kind), u64>,
    /// Tag questions waiting for the index (a window's newest).
    waiting_tags: BTreeMap<WinId, (u64, String)>,
}

impl SearchService {
    /// Start the worker thread; its replies go to `out`. `None` if the
    /// thread can't start (search then finds nothing, and says so).
    pub fn start(out: relm4::Sender<Reply>) -> Option<SearchService> {
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("burrow-search".into())
            .spawn(move || work(rx, out))
        {
            Ok(_) => Some(SearchService::with(tx)),
            Err(e) => {
                eprintln!("burrow: can't start the search worker: {e}");
                None
            }
        }
    }

    /// Tests: a service whose jobs wait in the returned queue, for a
    /// `Worker` the test runs.
    #[cfg(test)]
    pub fn detached() -> (SearchService, mpsc::Receiver<Job>) {
        let (tx, rx) = mpsc::channel();
        (SearchService::with(tx), rx)
    }

    fn with(jobs: mpsc::Sender<Job>) -> SearchService {
        SearchService {
            jobs,
            fill: 0,
            filled: false,
            started: Instant::now(),
            renamed: Vec::new(),
            latest: HashMap::new(),
            waiting_tags: BTreeMap::new(),
        }
    }

    /// Read the vault afresh (at open, or a rescan: events were lost).
    pub fn fill(&mut self, root: PathBuf, notes: Vec<PathBuf>) {
        self.fill += 1;
        self.filled = false;
        self.started = Instant::now();
        self.renamed.clear();
        let fill = self.fill;
        self.jobs.send(Job::Fill { fill, root, notes }).ok();
    }

    /// A change the index got, in the order it got them.
    pub fn op(&mut self, op: &IndexOp) {
        if let (false, IndexOp::Rename(_, to)) = (self.filled, op) {
            self.renamed.push(to.clone());
        }
        self.jobs.send(Job::Op(op.clone())).ok();
    }

    /// Queue a question; it becomes the newest of its kind for its window.
    /// True if the vault's text is filled (else the window is told it's
    /// still indexing).
    pub fn ask(&mut self, job: Job) -> bool {
        if let Some((win, kind)) = job.asker() {
            let generation = match &job {
                Job::Search { generation, .. } | Job::Tagged { generation, .. } => *generation,
                _ => 0,
            };
            self.latest.insert((win, kind), generation);
            if kind == Kind::Tagged {
                self.waiting_tags.remove(&win);
            }
        }
        self.jobs.send(job).ok();
        self.filled
    }

    /// A tag question that waits for the index: newest of its kind, too.
    pub fn wait_for_index(&mut self, win: WinId, generation: u64, tag: &str) {
        self.latest.insert((win, Kind::Tagged), generation);
        self.waiting_tags.insert(win, (generation, tag.to_string()));
    }

    /// The tag questions that waited for the index, to ask now.
    pub fn take_waiting(&mut self) -> Vec<(WinId, u64, String)> {
        std::mem::take(&mut self.waiting_tags)
            .into_iter()
            .map(|(w, (g, t))| (w, g, t))
            .collect()
    }

    /// Fill `fill` is done. If it is the current one: the worker reads
    /// again where renames put notes meanwhile (every rename sent until now,
    /// so a rename queued just after the fill ended is covered too; Burrow's
    /// own saves are read as well, since the fill may have missed them), and
    /// the time since it began.
    pub fn filled(&mut self, fill: u64) -> Option<Duration> {
        if fill != self.fill {
            return None;
        }
        self.filled = true;
        let renamed = std::mem::take(&mut self.renamed);
        if !renamed.is_empty() {
            self.jobs.send(Job::Reread(renamed)).ok();
        }
        Some(self.started.elapsed())
    }

    /// The answer is the newest asked of its kind by that window, which is
    /// still open.
    pub fn is_current(&self, win: WinId, kind: Kind, generation: u64) -> bool {
        self.latest.get(&(win, kind)) == Some(&generation)
    }

    /// The window has gone: nothing more is sent to it.
    pub fn forget(&mut self, win: WinId) {
        self.latest.retain(|(w, _), _| *w != win);
        self.waiting_tags.remove(&win);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn search(win: u32, generation: u64, q: &str) -> Job {
        Job::Search {
            win: WinId(win),
            generation,
            query: q.into(),
        }
    }

    fn update(path: &str, text: &str) -> Job {
        Job::Op(IndexOp::Update(p(path), text.into()))
    }

    /// `(window, generation, paths found)` for each search answer.
    fn answers(replies: &[Reply]) -> Vec<(u32, u64, Vec<String>)> {
        replies
            .iter()
            .filter_map(|r| match r {
                Reply::Found(
                    w,
                    _,
                    Found::Search {
                        generation,
                        results,
                        ..
                    },
                ) => Some((
                    w.0,
                    *generation,
                    results
                        .notes
                        .iter()
                        .map(|n| n.path.to_string_lossy().into_owned())
                        .collect(),
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn only_the_newest_question_per_window_and_kind_runs_after_every_change() {
        let mut w = Worker::default();
        let replies = w.run(vec![
            update("a.md", "apple"),
            search(1, 1, "apple"),
            search(2, 7, "apple"),
            update("b.md", "apple pie"),
            search(1, 2, "pie"),
            Job::Tagged {
                win: WinId(1),
                generation: 3,
                tag: "x".into(),
                notes: Some(Vec::new()),
            },
        ]);
        // Window 1's first search is stale; window 2's runs after b.md came.
        assert_eq!(
            answers(&replies),
            [
                (2, 7, vec!["a.md".into(), "b.md".into()]),
                (1, 2, vec!["b.md".into()])
            ]
        );
        assert!(replies.iter().any(|r| matches!(
            r,
            Reply::Found(_, Kind::Tagged, Found::Tagged { generation: 3, .. })
        )));
    }

    #[test]
    fn a_fill_reads_the_disk_and_changes_apply_on_top() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "apple").unwrap();
        std::fs::write(dir.path().join("pic.png"), "apple").unwrap();
        let mut w = Worker::default();
        let replies = w.run(vec![
            Job::Fill {
                fill: 4,
                root: dir.path().into(),
                notes: vec![p("a.md"), p("pic.png")],
            },
            Job::Op(IndexOp::Rename(p("a.md"), p("b.md"))),
            search(1, 1, "apple"),
        ]);
        assert!(matches!(
            replies[0],
            Reply::Filled {
                fill: 4,
                notes: 1,
                ok: true,
                ..
            }
        ));
        assert_eq!(answers(&replies), [(1, 1, vec!["b.md".into()])]);
    }

    #[test]
    fn tag_lines_come_from_the_corpus_text() {
        let mut w = Worker::default();
        let replies = w.run(vec![
            update("a.md", "one\nsee #proj/x here"),
            update("b.md", "#other"),
            update("gone.md", "#proj"),
            Job::Tagged {
                win: WinId(1),
                generation: 1,
                tag: "proj".into(),
                notes: Some(vec![
                    (p("a.md"), "A".into()),
                    (p("b.md"), "B".into()),
                    (p("gone.md"), "Gone".into()),
                ]),
            },
            // Trashed after the index listed it, in the same batch.
            Job::Op(IndexOp::Remove(p("gone.md"))),
            Job::Tagged {
                win: WinId(2),
                generation: 1,
                tag: "#proj".into(),
                notes: None,
            },
        ]);
        let tagged: Vec<_> = replies
            .iter()
            .filter_map(|r| match r {
                Reply::Found(w, _, Found::Tagged { notes, .. }) => Some((w.0, notes.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(tagged.len(), 2);
        let (_, from_index) = &tagged[0];
        assert_eq!(
            from_index.len(),
            2,
            "a note the corpus doesn't hold is gone"
        );
        assert_eq!(from_index[0].1, "A");
        assert_eq!(from_index[0].2.len(), 1);
        assert_eq!(from_index[0].2[0].line, 1);
        // A note that is there keeps its row, even with no use placed.
        assert_eq!(from_index[1].0, p("b.md"));
        assert!(from_index[1].2.is_empty());
        let (_, scanned) = &tagged[1];
        assert_eq!(scanned.len(), 1);
        assert_eq!(
            (scanned[0].0.as_path(), scanned[0].1.as_str()),
            (Path::new("a.md"), "a")
        );
    }

    #[test]
    fn a_reread_reads_the_notes_under_each_path_from_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "apple").unwrap();
        let mut w = Worker::default();
        // The fill's list names a note that moved before it was read.
        w.run(vec![
            Job::Fill {
                fill: 1,
                root: dir.path().into(),
                notes: vec![p("a.md"), p("old.md")],
            },
            Job::Op(IndexOp::Rename(p("old.md"), p("G/new.md"))),
        ]);
        std::fs::create_dir(dir.path().join("G")).unwrap();
        std::fs::write(dir.path().join("G/new.md"), "pear").unwrap();
        std::fs::write(dir.path().join("a.md"), "changed on disk").unwrap();
        let replies = w.run(vec![
            Job::Reread(vec![p("G"), p("gone")]),
            search(1, 1, "pear"),
            search(2, 1, "apple"),
        ]);
        // Only what is under the paths is read: a.md keeps the fill's text.
        assert_eq!(
            answers(&replies),
            [(1, 1, vec!["G/new.md".into()]), (2, 1, vec!["a.md".into()])]
        );
    }

    #[test]
    fn the_service_tracks_the_newest_question_and_the_current_fill() {
        let (mut s, rx) = SearchService::detached();
        let jobs = |rx: &mpsc::Receiver<Job>| -> Vec<String> {
            rx.try_iter()
                .map(|j| match j {
                    Job::Fill { fill, .. } => format!("fill {fill}"),
                    Job::Op(_) => "op".into(),
                    Job::Reread(p) => format!("reread {p:?}"),
                    Job::Search { generation, .. } => format!("search {generation}"),
                    Job::Tagged { generation, .. } => format!("tagged {generation}"),
                })
                .collect()
        };
        s.fill(p("/v"), vec![p("a.md")]);
        s.op(&IndexOp::Rename(p("d"), p("e")));
        assert!(!s.ask(search(1, 1, "x")));
        assert!(!s.ask(search(1, 2, "x")));
        assert!(s.is_current(WinId(1), Kind::Search, 2));
        assert!(!s.is_current(WinId(1), Kind::Search, 1));
        assert!(!s.is_current(WinId(1), Kind::Tagged, 2));
        assert_eq!(jobs(&rx), ["fill 1", "op", "search 1", "search 2"]);
        // A rescan's fill makes the first one stale, and reads everything
        // afresh: the first fill's renames are forgotten.
        s.fill(p("/v"), vec![]);
        assert!(s.filled(1).is_none());
        s.op(&IndexOp::Rename(p("f"), p("g")));
        assert!(s.filled(2).is_some());
        assert_eq!(jobs(&rx), ["fill 2", "op", r#"reread ["g"]"#]);
        assert!(s.ask(search(1, 3, "x")));
        s.op(&IndexOp::Rename(p("h"), p("i")));
        assert!(s.filled(2).is_some());
        assert_eq!(jobs(&rx), ["search 3", "op"], "only renames during a fill");
        s.wait_for_index(WinId(2), 5, "t");
        assert!(s.is_current(WinId(2), Kind::Tagged, 5));
        assert_eq!(s.take_waiting(), [(WinId(2), 5, "t".to_string())]);
        assert!(s.take_waiting().is_empty());
        s.forget(WinId(1));
        assert!(!s.is_current(WinId(1), Kind::Search, 3));
    }
}
```

Register it in `app/mod.rs` and add `WinMsg::Found` (Step 4's diff shows both).

- [x] **Step 4: Wire it into the vault and the window**

Apply these changes (a unified diff against the tree after Tasks 1, 2 and 4; `git apply` takes it). The `vault.rs` hunks add: the import; `Inner::search` and the test-only `found` field; `send` recording `Found` in tests; `window_closed` forgetting the window; `close_all` dropping the service; `start_indexing` starting it, then `begin_fill`, `search`, `tagged`, `ask_tagged`, `ask_waiting_tags` and `search_reply`; `ask_waiting_tags` on both `Built` paths; the op forwarding in `push_index_ops`; `begin_fill` on a rescan; the test support (`Searcher`, `start_search`, `found`); and the eleven tests at the end of `mod tests`.

```diff
diff --git a/crates/burrow/src/app/mod.rs b/crates/burrow/src/app/mod.rs
index 5eb2430..b9840b4 100644
--- a/crates/burrow/src/app/mod.rs
+++ b/crates/burrow/src/app/mod.rs
@@ -10,6 +10,7 @@ pub mod follow;
 pub mod move_dialog;
 pub mod probe;
 pub mod quick_switcher;
+pub mod search_service;
 pub mod sidebar;
 pub mod suggest;
 pub mod switcher;
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index a36f0da..ebed5c4 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -207,6 +207,9 @@ pub enum WinMsg {
     /// LINK-03: the index took changes to these paths (debounced 150 ms):
     /// the backlinks may differ.
     IndexChanged(std::sync::Arc<[PathBuf]>),
+    /// NAV-05, NAV-06: the answer to this window's `Vault::search` or
+    /// `Vault::tagged` (only the newest it asked of each kind arrives).
+    Found(crate::app::search_service::Found),
 }
 
 pub struct NoteWindow {
@@ -910,6 +913,8 @@ impl Component for NoteWindow {
                     .send(backlinks::Msg::Changed(paths))
                     .ok();
             }
+            // Tasks 5 and 6 show it (the search page, the tag filter).
+            WinMsg::Found(_) => {}
             WinMsg::ShowBacklinks => {
                 self.backlinks.sender().send(backlinks::Msg::Popup).ok();
             }
```

```diff
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index 988e9e8..14e81e1 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -12,6 +12,7 @@
 //! panics once the window has shut down.
 
 use super::dialogs::{UnsavedChoice, unsaved_changes};
+use super::search_service::{Found, Job, Reply, SearchService};
 use super::sidebar::{Sidebar, TreeStore};
 use super::vault_index::{self as vix, IndexOp, IndexState, MAIN_THREAD_READS, Status};
 use super::window::pane::{Pane, PaneSlot};
@@ -262,6 +263,9 @@ struct Inner {
     index_tx: Option<relm4::Sender<IndexMsg>>,
     /// When the build in flight began, for the trace.
     index_started: Instant,
+    /// NAV-05, NAV-06: the vault's text on its worker; set by
+    /// `start_indexing`, dropped (the worker ends) when the vault closes.
+    search: Option<SearchService>,
     /// Notes `apply` found new or changed, read at its end.
     index_reads: BTreeSet<PathBuf>,
     /// Orders changes against re-reads in flight on a worker.
@@ -310,6 +314,9 @@ struct Inner {
     /// Tests: every message `send` was asked to deliver, as `Debug` text.
     #[cfg(test)]
     sent: Vec<(WinId, String)>,
+    /// Tests: every `WinMsg::Found` `send` was asked to deliver.
+    #[cfg(test)]
+    found: Vec<(WinId, Found)>,
 }
 
 impl Inner {
@@ -373,6 +380,7 @@ impl Vault {
             index: IndexState::default(),
             index_tx: None,
             index_started: Instant::now(),
+            search: None,
             index_reads: BTreeSet::new(),
             clock: vix::Clock::default(),
             reads_in_flight: 0,
@@ -396,6 +404,8 @@ impl Vault {
             test_bases: HashMap::new(),
             #[cfg(test)]
             sent: Vec::new(),
+            #[cfg(test)]
+            found: Vec::new(),
         }))))
     }
 
@@ -621,7 +631,13 @@ impl Vault {
     /// Message a window.
     pub fn send(&self, win: WinId, msg: WinMsg) {
         #[cfg(test)]
-        self.0.borrow_mut().sent.push((win, format!("{msg:?}")));
+        {
+            let mut b = self.0.borrow_mut();
+            b.sent.push((win, format!("{msg:?}")));
+            if let WinMsg::Found(f) = &msg {
+                b.found.push((win, f.clone()));
+            }
+        }
         if let Some(e) = self.0.borrow().windows.get(&win) {
             e.ctl.sender().send(msg).ok();
         }
@@ -642,6 +658,9 @@ impl Vault {
             let mut b = self.0.borrow_mut();
             let note = b.claims.0.get(&win).cloned();
             b.claims.release(win);
+            if let Some(s) = b.search.as_mut() {
+                s.forget(win);
+            }
             let sidebar = b.sidebars.remove(&win);
             let Some(e) = b.windows.remove(&win) else {
                 return;
@@ -691,6 +710,8 @@ impl Vault {
             // over): stop indexing, so it can't write stale state.
             b.index_tx = None;
             b.index.retire();
+            // The search worker ends with its queue.
+            b.search = None;
             b.windows.keys().copied().collect()
         };
         for id in ids {
@@ -738,9 +759,211 @@ impl Vault {
                 Vault(inner).index_msg(msg);
             }
         });
+        let (tx, rx) = relm4::channel::<Reply>();
+        self.0.borrow_mut().search = SearchService::start(tx);
+        let weak = Rc::downgrade(&self.0);
+        relm4::spawn_local(async move {
+            while let Some(reply) = rx.recv().await {
+                let Some(inner) = weak.upgrade() else { break };
+                Vault(inner).search_reply(reply);
+            }
+        });
+        self.begin_fill();
         self.begin_build();
     }
 
+    /// NAV-05: the search worker reads the vault's notes afresh (at open,
+    /// and on a rescan, since events were lost). Changes after this queue
+    /// behind the read and apply on top of it.
+    fn begin_fill(&self) {
+        let mut b = self.0.borrow_mut();
+        let notes: Vec<PathBuf> = b
+            .entries
+            .iter()
+            .filter(|e| matches!(e.kind, EntryKind::Note { .. }))
+            .map(|e| e.path.clone())
+            .collect();
+        let root = b.root.clone();
+        if let Some(s) = b.search.as_mut() {
+            s.fill(root, notes);
+        }
+    }
+
+    /// NAV-05: run `query` over the vault's text on the search worker
+    /// (PERF-05). The answer goes to `win` as `WinMsg::Found(Found::Search)`;
+    /// before the text is read, `Found::Indexing` goes at once and the
+    /// answer follows. A newer search from the same window makes older
+    /// answers stale: they are never sent. A window should use one counter
+    /// for `generation` across `search` and `tagged`, so `Indexing { generation }` names
+    /// the question it is about.
+    /// If the worker couldn't start, an empty answer goes at once; a closed
+    /// vault sends nothing.
+    #[allow(dead_code)] // Task 5 calls it
+    pub fn search(&self, win: WinId, generation: u64, query: &str) {
+        let filled = {
+            let mut b = self.0.borrow_mut();
+            // A closed vault (`close_all`) answers nothing.
+            if b.quitting {
+                return;
+            }
+            b.search.as_mut().map(|s| {
+                s.ask(Job::Search {
+                    win,
+                    generation,
+                    query: query.to_string(),
+                })
+            })
+        };
+        let Some(filled) = filled else {
+            // No worker (it couldn't start): nothing is found, said at once
+            // so the window doesn't wait.
+            let results = Default::default();
+            let query = query.to_string();
+            let found = Found::Search {
+                generation,
+                query,
+                results,
+            };
+            self.send(win, WinMsg::Found(found));
+            return;
+        };
+        if !filled {
+            self.send(win, WinMsg::Found(Found::Indexing { generation }));
+        }
+    }
+
+    /// NAV-06: the notes using `tag` (or a tag nested under it), in path
+    /// order, with their titles and lines, as `WinMsg::Found(Found::Tagged)`.
+    /// Which notes is the index's answer (`Index::notes_with_tag`, here);
+    /// their lines are found on the search worker. While the index builds
+    /// or the text is being read, `Found::Indexing` goes at once and the
+    /// answer follows. Staleness is as `search`'s, per kind.
+    #[allow(dead_code)] // Task 6 calls it
+    pub fn tagged(&self, win: WinId, generation: u64, tag: &str) {
+        let waits = {
+            let mut b = self.0.borrow_mut();
+            if b.quitting {
+                return;
+            }
+            let building = b.index.status() == Status::Building;
+            match b.search.as_mut() {
+                Some(s) if building => s.wait_for_index(win, generation, tag),
+                Some(_) => {}
+                None => {
+                    drop(b);
+                    // No worker (see `search`): no notes, at once.
+                    let found = Found::Tagged {
+                        generation,
+                        tag: tag.to_string(),
+                        notes: Vec::new().into(),
+                    };
+                    self.send(win, WinMsg::Found(found));
+                    return;
+                }
+            }
+            building
+        };
+        let filled = if waits {
+            false
+        } else {
+            self.ask_tagged(win, generation, tag)
+        };
+        if !filled {
+            self.send(win, WinMsg::Found(Found::Indexing { generation }));
+        }
+    }
+
+    /// Send a tag question to the worker, with the index's notes for it
+    /// (none if the index failed: the worker then reads every note). True if
+    /// the text is filled.
+    fn ask_tagged(&self, win: WinId, generation: u64, tag: &str) -> bool {
+        let mut b = self.0.borrow_mut();
+        let notes = b.index.index().map(|ix| {
+            ix.notes_with_tag(tag)
+                .into_iter()
+                .map(|p| {
+                    let title = ix.note(&p).map(|n| n.title.clone()).unwrap_or_default();
+                    (p, title)
+                })
+                .collect()
+        });
+        let Some(s) = b.search.as_mut() else {
+            return true;
+        };
+        s.ask(Job::Tagged {
+            win,
+            generation,
+            tag: tag.to_string(),
+            notes,
+        })
+    }
+
+    /// The index is built (or failed): the tag questions that waited for
+    /// it are asked now. Their `Indexing` was already sent.
+    fn ask_waiting_tags(&self) {
+        let waiting = match self.0.borrow_mut().search.as_mut() {
+            Some(s) => s.take_waiting(),
+            None => return,
+        };
+        for (win, generation, tag) in waiting {
+            self.ask_tagged(win, generation, &tag);
+        }
+    }
+
+    /// The search worker's reply, on the main loop. An answer goes to its
+    /// window only if it is the newest that window asked of its kind.
+    fn search_reply(&self, reply: Reply) {
+        if self.0.borrow().quitting {
+            return;
+        }
+        match reply {
+            Reply::Filled {
+                fill,
+                notes,
+                bytes,
+                took,
+                ok,
+            } => {
+                // A current fill also has the worker read again where
+                // renames put notes meanwhile (`SearchService::filled`).
+                let Some(since) = self
+                    .0
+                    .borrow_mut()
+                    .search
+                    .as_mut()
+                    .and_then(|s| s.filled(fill))
+                else {
+                    return;
+                };
+                if trace_index() {
+                    eprintln!(
+                        "burrow: search: {notes} notes read in {:.0} ms, {:.1} MB held (ready {:.0} ms after start{})",
+                        took.as_secs_f64() * 1000.0,
+                        bytes as f64 / 1e6,
+                        since.as_secs_f64() * 1000.0,
+                        if ok { "" } else { "; it panicked" },
+                    );
+                }
+            }
+            Reply::Found(win, kind, found) => {
+                let generation = match &found {
+                    Found::Search { generation, .. }
+                    | Found::Tagged { generation, .. }
+                    | Found::Indexing { generation } => *generation,
+                };
+                let current = self
+                    .0
+                    .borrow()
+                    .search
+                    .as_ref()
+                    .is_some_and(|s| s.is_current(win, kind, generation));
+                if current {
+                    self.send(win, WinMsg::Found(found));
+                }
+            }
+        }
+    }
+
     /// Start a build from the scan in `entries`. A worker that can't start
     /// or panics leaves `Failed`: links stay unflagged, and the app lives.
     fn begin_build(&self) {
@@ -854,6 +1077,7 @@ impl Vault {
                 let Some((ix, fixes, took)) = result.map(|r| *r) else {
                     if self.0.borrow_mut().index.fail(build) {
                         eprintln!("burrow: the index worker panicked; links won't be flagged");
+                        self.ask_waiting_tags();
                         self.send_all(|| WinMsg::IndexReady);
                     }
                     return;
@@ -886,6 +1110,7 @@ impl Vault {
                 }
                 self.flush_index_reads(&[]);
                 self.catalog_changed();
+                self.ask_waiting_tags();
                 self.send_all(|| WinMsg::IndexReady);
             }
             IndexMsg::Texts { build, stamp, ops } => {
@@ -947,6 +1172,12 @@ impl Vault {
                     IndexOp::Rename(from, to) => b.clock.renamed(from, to),
                     _ => {}
                 }
+                // NAV-05: the search worker gets every change too, queued
+                // before any later question, so a window that re-runs its
+                // query on `IndexChanged` (sent later) sees it.
+                if let Some(s) = b.search.as_mut() {
+                    s.op(op);
+                }
                 changed |= b.index.push(op.clone());
             }
         }
@@ -1266,6 +1497,7 @@ impl Vault {
         // that are new or changed.
         if rescan {
             self.0.borrow_mut().index_reads.clear();
+            self.begin_fill();
             self.begin_build();
         } else {
             self.flush_index_reads(&present_files);
@@ -2183,6 +2415,91 @@ mod tests_support {
     pub(super) fn backlinked(v: &Vault, rel: &str) -> bool {
         v.with_index(|ix| ix.has_backlinks(Path::new(rel))).unwrap()
     }
+
+    /// Stands in for the search worker's thread: the jobs wait in `jobs`
+    /// until `pump` runs them through a real `Worker`.
+    pub(super) struct Searcher {
+        jobs: std::sync::mpsc::Receiver<Job>,
+        worker: crate::app::search_service::Worker,
+    }
+
+    impl Searcher {
+        /// Run everything queued as one batch; the replies are not given
+        /// to the vault yet.
+        pub(super) fn run(&mut self) -> Vec<Reply> {
+            let batch: Vec<Job> = self.jobs.try_iter().collect();
+            if batch.is_empty() {
+                return Vec::new();
+            }
+            self.worker.run(batch)
+        }
+
+        /// Run everything queued and hand the replies to the vault, until
+        /// nothing more is queued (a fill's replies can queue reads).
+        pub(super) fn pump(&mut self, v: &Vault) {
+            loop {
+                let replies = self.run();
+                if replies.is_empty() && self.jobs.try_iter().next().is_none() {
+                    return;
+                }
+                for r in replies {
+                    v.search_reply(r);
+                }
+            }
+        }
+    }
+
+    /// `start_indexing`'s search half, with no thread: the fill is queued.
+    pub(super) fn start_search(v: &Vault) -> Searcher {
+        let (s, jobs) = SearchService::detached();
+        v.0.borrow_mut().search = Some(s);
+        v.begin_fill();
+        Searcher {
+            jobs,
+            worker: Default::default(),
+        }
+    }
+
+    /// The `Found` messages sent since the last call: `(window, what)`,
+    /// where what is `"indexing <gen>"`, `"search <gen>: <paths>"` or
+    /// `"tagged <gen>: <path:title:lines>"`.
+    pub(super) fn found(v: &Vault) -> Vec<(u32, String)> {
+        let found = std::mem::take(&mut v.0.borrow_mut().found);
+        found
+            .into_iter()
+            .map(|(w, f)| {
+                let what = match f {
+                    Found::Indexing { generation } => format!("indexing {generation}"),
+                    Found::Search {
+                        generation,
+                        results,
+                        ..
+                    } => {
+                        let paths: Vec<String> = results
+                            .notes
+                            .iter()
+                            .map(|n| n.path.to_string_lossy().into_owned())
+                            .collect();
+                        format!("search {generation}: {}", paths.join(" "))
+                    }
+                    Found::Tagged {
+                        generation, notes, ..
+                    } => {
+                        let notes: Vec<String> = notes
+                            .iter()
+                            .map(|(p, t, lines)| {
+                                let lines: Vec<String> =
+                                    lines.iter().map(|l| l.line.to_string()).collect();
+                                format!("{}:{t}:{}", p.display(), lines.join(","))
+                            })
+                            .collect();
+                        format!("tagged {generation}: {}", notes.join(" "))
+                    }
+                };
+                (w.0, what)
+            })
+            .collect()
+    }
 }
 
 #[cfg(test)]
@@ -3150,4 +3467,275 @@ mod tests {
         names.sort();
         assert_eq!(names, ["Sub", "a.md", "pic.png"]);
     }
+
+    fn found_one(v: &Vault, win: u32, what: &str) {
+        assert_eq!(found(v), [(win, what.to_string())]);
+    }
+
+    #[test]
+    fn a_search_after_the_fill_is_answered_from_the_vaults_text() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "an apple a day");
+        write(dir.path(), "F/b.md", "pear");
+        write(dir.path(), "pic.png", "apple");
+        let v = vault_in(dir.path());
+        let mut s = start_search(&v);
+        s.pump(&v);
+        v.search(WinId(1), 1, "apple");
+        assert!(found(&v).is_empty(), "nothing until the worker answers");
+        s.pump(&v);
+        found_one(&v, 1, "search 1: a.md");
+        v.search(WinId(1), 2, "PEAR");
+        s.pump(&v);
+        found_one(&v, 1, "search 2: F/b.md");
+        // FILE-01: search never writes.
+        assert!(!dir.path().join(".burrow/state.json").exists());
+    }
+
+    #[test]
+    fn a_search_before_the_fill_says_indexing_then_answers() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "apple");
+        let v = vault_in(dir.path());
+        let mut s = start_search(&v);
+        v.search(WinId(1), 1, "apple");
+        v.search(WinId(2), 1, "apple");
+        v.search(WinId(1), 2, "apple");
+        assert_eq!(
+            found(&v),
+            [
+                (1, "indexing 1".to_string()),
+                (2, "indexing 1".to_string()),
+                (1, "indexing 2".to_string())
+            ]
+        );
+        s.pump(&v);
+        // Window 1's first question is stale: only its newest is answered.
+        let mut answers = found(&v);
+        answers.sort();
+        assert_eq!(
+            answers,
+            [
+                (1, "search 2: a.md".to_string()),
+                (2, "search 1: a.md".to_string())
+            ]
+        );
+        v.search(WinId(1), 3, "apple");
+        s.pump(&v);
+        found_one(&v, 1, "search 3: a.md");
+    }
+
+    #[test]
+    fn a_stale_answer_is_never_sent() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "apple");
+        let v = vault_in(dir.path());
+        let mut s = start_search(&v);
+        s.pump(&v);
+        v.search(WinId(1), 1, "apple");
+        let replies = s.run();
+        // The window asked again before the first answer reached it.
+        v.search(WinId(1), 2, "apple pie");
+        for r in replies {
+            v.search_reply(r);
+        }
+        assert!(found(&v).is_empty());
+        s.pump(&v);
+        found_one(&v, 1, "search 2: ");
+    }
+
+    #[test]
+    fn saves_and_outside_changes_reach_the_search_before_the_next_question() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "apple");
+        write(dir.path(), "b.md", "pear");
+        let v = vault_in(dir.path());
+        finish_build(&v);
+        let mut s = start_search(&v);
+        s.pump(&v);
+        v.note_saved(Path::new("b.md"), "apple too");
+        v.search(WinId(1), 1, "apple");
+        s.pump(&v);
+        found_one(&v, 1, "search 1: a.md b.md");
+        // An outside edit and a new note.
+        write(dir.path(), "a.md", "plum");
+        write(dir.path(), "c.md", "apple");
+        v.apply(vec![present("a.md", false), present("c.md", false)]);
+        v.search(WinId(1), 2, "apple");
+        s.pump(&v);
+        found_one(&v, 1, "search 2: b.md c.md");
+    }
+
+    #[test]
+    fn the_search_follows_a_rename_and_a_folder_move() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "apple");
+        write(dir.path(), "F/n.md", "apple");
+        let v = vault_in(dir.path());
+        finish_build(&v);
+        let mut s = start_search(&v);
+        s.pump(&v);
+        v.rename_note(Path::new("a.md"), "Kiwi").unwrap();
+        v.search(WinId(1), 1, "kiwi");
+        s.pump(&v);
+        found_one(&v, 1, "search 1: Kiwi.md");
+        std::fs::rename(dir.path().join("F"), dir.path().join("G")).unwrap();
+        v.apply(vec![Change::Renamed {
+            from: "F".into(),
+            to: "G".into(),
+        }]);
+        v.search(WinId(1), 2, "apple");
+        s.pump(&v);
+        found_one(&v, 1, "search 2: G/n.md Kiwi.md");
+    }
+
+    #[test]
+    fn a_rename_during_the_fill_is_read_again_at_its_new_name() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "apple");
+        write(dir.path(), "F/n.md", "apple");
+        let v = vault_in(dir.path());
+        finish_build(&v);
+        // The fill's list is taken; both move before the worker reads them.
+        let mut s = start_search(&v);
+        v.rename_note(Path::new("a.md"), "b").unwrap();
+        std::fs::rename(dir.path().join("F"), dir.path().join("G")).unwrap();
+        v.apply(vec![Change::Renamed {
+            from: "F".into(),
+            to: "G".into(),
+        }]);
+        s.pump(&v);
+        v.search(WinId(1), 1, "apple");
+        s.pump(&v);
+        found_one(&v, 1, "search 1: G/n.md b.md");
+    }
+
+    #[test]
+    fn a_rescan_rereads_a_renamed_note_burrow_saved_itself() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "apple");
+        let v = vault_in(dir.path());
+        finish_build(&v);
+        let mut s = start_search(&v);
+        s.pump(&v);
+        // Burrow saved it earlier in the session: an own write.
+        write(dir.path(), "a.md", "kiwi apple");
+        v.note_written(Path::new("a.md"), content_hash(b"kiwi apple"));
+        v.note_saved(Path::new("a.md"), "kiwi apple");
+        s.pump(&v);
+        // A rescan's fill, and a rename before the worker reads the note.
+        v.begin_fill();
+        v.rename_note(Path::new("a.md"), "b").unwrap();
+        s.pump(&v);
+        v.search(WinId(1), 1, "kiwi");
+        s.pump(&v);
+        found_one(&v, 1, "search 1: b.md");
+    }
+
+    #[test]
+    fn without_a_worker_a_question_is_answered_with_nothing_at_once() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "apple #proj");
+        let v = vault_in(dir.path());
+        finish_build(&v);
+        // No `start_search`: the service never started.
+        v.search(WinId(1), 1, "apple");
+        v.tagged(WinId(1), 2, "proj");
+        assert_eq!(
+            found(&v),
+            [(1, "search 1: ".to_string()), (1, "tagged 2: ".to_string())]
+        );
+    }
+
+    #[test]
+    fn a_note_waiting_for_the_trash_is_never_found_and_comes_back_on_undo() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "apple");
+        write(dir.path(), "F/b.md", "apple");
+        let v = vault_in(dir.path());
+        finish_build(&v);
+        let mut s = start_search(&v);
+        s.pump(&v);
+        // One at a time: a second deletion would commit the first.
+        let note = v.trash_item(WinId(1), Path::new("a.md")).unwrap();
+        v.search(WinId(1), 1, "apple");
+        s.pump(&v);
+        found_one(&v, 1, "search 1: F/b.md");
+        // A save that raced the delete doesn't bring it back.
+        v.note_saved(Path::new("a.md"), "apple");
+        v.search(WinId(1), 2, "apple");
+        s.pump(&v);
+        found_one(&v, 1, "search 2: F/b.md");
+        v.undo_trash(note).unwrap();
+        v.search(WinId(1), 3, "apple");
+        s.pump(&v);
+        found_one(&v, 1, "search 3: F/b.md a.md");
+        // A folder goes with what is in it, and comes back whole.
+        let folder = v.trash_item(WinId(1), Path::new("F")).unwrap();
+        v.search(WinId(1), 4, "apple");
+        s.pump(&v);
+        found_one(&v, 1, "search 4: a.md");
+        v.undo_trash(folder).unwrap();
+        v.search(WinId(1), 5, "apple");
+        s.pump(&v);
+        found_one(&v, 1, "search 5: F/b.md a.md");
+    }
+
+    #[test]
+    fn tagged_lists_the_index_notes_with_their_lines_and_waits_for_the_index() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "---\ntags: [proj]\n---\nbody #proj/x\n");
+        write(dir.path(), "b.md", "no tags\n#projects is another tag");
+        write(dir.path(), "c.md", "#proj");
+        let v = vault_in(dir.path());
+        let mut s = start_search(&v);
+        s.pump(&v);
+        // The index is still building: the question waits for it.
+        v.tagged(WinId(1), 1, "#proj");
+        found_one(&v, 1, "indexing 1");
+        s.pump(&v);
+        assert!(found(&v).is_empty());
+        finish_build(&v);
+        s.pump(&v);
+        found_one(&v, 1, "tagged 1: a.md:a:1,3 c.md:c:0");
+        // A search doesn't make a tag question stale, nor the reverse.
+        v.tagged(WinId(1), 2, "proj/x");
+        v.search(WinId(1), 3, "body");
+        s.pump(&v);
+        let mut answers = found(&v);
+        answers.sort();
+        assert_eq!(
+            answers,
+            [
+                (1, "search 3: a.md".to_string()),
+                (1, "tagged 2: a.md:a:3".to_string())
+            ]
+        );
+    }
+
+    #[test]
+    fn a_rescan_reads_the_text_again_and_a_closed_vault_answers_nothing() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "apple");
+        let v = vault_in(dir.path());
+        finish_build(&v);
+        let mut s = start_search(&v);
+        s.pump(&v);
+        // Events were lost: an outside edit the watcher never reported.
+        write(dir.path(), "a.md", "plum");
+        v.begin_fill();
+        v.search(WinId(1), 1, "plum");
+        found_one(&v, 1, "indexing 1");
+        s.pump(&v);
+        found_one(&v, 1, "search 1: a.md");
+        v.search(WinId(1), 2, "plum");
+        let replies = s.run();
+        v.close_all();
+        for r in replies {
+            v.search_reply(r);
+        }
+        v.search(WinId(1), 3, "plum");
+        v.tagged(WinId(1), 4, "plum");
+        assert!(found(&v).is_empty());
+    }
 }
```

- [x] **Step 5: Run the checks**

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
Expected: clean; `search_service` 5 passed; `app::vault::tests` 58 passed (11 new); workspace 989 passed, 0 failed.

Check that the rename re-read is needed: in `SearchService::filled`, replace `self.jobs.send(Job::Reread(renamed)).ok();` with `drop(renamed);`. Expected failures: `the_service_tracks_the_newest_question_and_the_current_fill`, `a_rename_during_the_fill_is_read_again_at_its_new_name` and `a_rescan_rereads_a_renamed_note_burrow_saved_itself`. Restore the line.

- [x] **Step 6: Verify in the container**

```sh
export BURROW_XVFB_CONTAINER=burrow-m6-draft
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md   # expected: 0 FAIL
BURROW_APP_ENV="BURROW_TRACE_INDEX=1 BURROW_TRACE_INDEX_DELAY_MS=6000" \
  tools/xvfb/app.sh t3-resp "wait 0.5; shot t3-resp-0; click 67,265; wait 0.4; shot t3-resp-1; click 120,113; wait 1; shot t3-resp-2; wait 7; shot t3-resp-3" target/fixture-vault
grep "burrow:" shots/t3-resp.log
```
Expected:
- **The log** has `burrow: search: 5000 notes read in ~700 ms, 139.2 MB held (ready ~6700 ms after start)` (debug build), before the `burrow: index: 5000 notes built …` line.
- **`t3-resp-2.png`**, taken while the read is held back: the backlinks button still shows its spinner, but the "Topic 1" folder has expanded and "note audit 322" has opened. The UI answers while the corpus fills.
- **`t3-resp-3.png`**, after the read: the backlinks count shows (15).

Then run `tools/xvfb/down.sh`.

- [x] **Step 7: Commit**

```sh
git add crates
git commit -F - <<'EOF'
feat(app): the search service on a worker thread (NAV-05, NAV-06, PERF-05)

The vault's text lives in a search::Corpus on one worker thread, filled
by its own read at open (and on a rescan) and kept current from every
IndexOp the index gets, queued before any later question (VLT-07,
NOTE-07, FILE-01). Vault::search and Vault::tagged answer windows with
WinMsg::Found; only each window's newest question of a kind runs, and
stale answers are dropped on the main thread. Before the fill (or, for
tags, the index) is ready a window gets Found::Indexing at once and the
answer later. Renames during the fill are read again. burrow-core gains
Corpus::text and Corpus::texts for the tag lines.

A tag answer drops paths the corpus no longer holds; rename destinations
seen during a fill are read again by the worker (Job::Reread); without a
worker, search and tagged answer empty at once.

Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>
EOF
```


### Task 4: The quick switcher

**Requirements:** NAV-04 (board **C1**), §14 (Ctrl+O, window scope), §15,
VLT-07, NOTE-02, §20 "Decided while planning milestone 6" (aliases in the
switcher; the empty query lists recent notes without this window's).

**Files:**
- Create: `crates/burrow/src/app/quick_switcher.rs`
- Modify: `crates/burrow/src/app/suggest.rs` (`rank`, `Ranked`, `folder_of`
  made public; `notes` built on `rank`)
- Modify: `crates/burrow/src/app/vault.rs` (`Vault::recent`)
- Modify: `crates/burrow/src/editor/complete.rs` (`row_for` is `pub(crate)`)
- Modify: `crates/burrow/src/app/window/mod.rs` (`win.quick-switcher`, three
  messages, `quick` field, `quick_switcher`, `quick_choice`)
- Modify: `crates/burrow/src/app/app.rs` (`<Control>o`)
- Modify: `crates/burrow/src/app/mod.rs`, `crates/burrow/src/style.css`,
  `po/POTFILES`, `po/burrow.pot`

**Interfaces:**
```rust
// app/suggest.rs
pub struct Ranked<'a> { pub path: &'a Path, pub label: String, pub positions: Vec<usize>, pub detail: String, pub alias: bool }
pub fn rank<'a>(ix: &'a Index, query: &str, vault: &str, limit: usize, one_per_note: bool) -> Vec<Ranked<'a>>;
pub fn folder_of(path: &Path, vault: &str) -> String;
// app/vault.rs
impl Vault { pub fn recent(&self) -> Vec<PathBuf>; } // newest first, on disk, not pending trash
// app/quick_switcher.rs
pub const MAX_RESULTS: usize = 8;
pub struct Hit { pub path: PathBuf, pub label: String, pub positions: Vec<usize>, pub detail: String }
pub struct Results { pub hits: Vec<Hit>, pub waiting: bool, pub create: Option<String> }
pub fn results(ix: Option<&Index>, recent: &[PathBuf], notes: &[PathBuf], here: Option<&Path>, query: &str, vault: &str) -> Results;
pub fn named_note<'a>(notes: &'a [PathBuf], name: &str) -> Option<&'a Path>; // while indexing: file name or path, any case
pub fn create_target(query: &str) -> Option<&str>;
pub enum Choice { Open { path: PathBuf, new_window: bool }, Create { name: String, new_window: bool } }
pub struct Init { pub lookup: Box<dyn Fn(&str) -> Results>, pub on_choice: Box<dyn Fn(Choice)>, pub on_closed: Box<dyn Fn()> }
pub struct QuickSwitcher; // pub fn refresh(&self)
pub fn present(parent: &impl IsA<gtk::Widget>, init: Init) -> Rc<QuickSwitcher>;
// app/window/mod.rs
WinMsg::QuickSwitcher | WinMsg::QuickChoice(Choice) | WinMsg::QuickClosed
fn follow_create(&mut self, folder: Option<PathBuf>, title: String, new_window: bool, sender: &ComponentSender<Self>, redo: impl FnOnce() -> WinMsg)
// action: win.quick-switcher (accelerator <Control>o)
```

**Verification:** unit tests (`app::suggest`, `app::quick_switcher`,
`app::vault::recent_lists_…`); container-verified with
`tools/xvfb/app.sh` on `tools/sample-vault.sh target/sample-vault-t4`
(screenshots in `task-4-shots/`: recents, `hom`, alias `GP`, Down,
Shift+Enter, Ctrl+Enter new and existing, `Work/Plan`, index building,
refresh, dark, no note open, click and Ctrl+click); fidelity r1 162 PASS,
0 FAIL; pot regenerated.

- [x] **Step 1: Share the link popup's ranking (`suggest::rank`).**

  In `crates/burrow/src/app/suggest.rs`, the module doc comment becomes:

```rust
//! What the wikilink autocomplete offers (ED-16): the vault's notes, ranked
//! against what is typed. Pure: the editor's popover asks for this through
//! `editor::complete::Source` (`app/window/pane.rs`). The quick switcher
//! (NAV-04, `quick_switcher.rs`) ranks with the same `rank`.
```

  Replace everything from `/// The notes (titles and aliases)` up to (not
  including) `/// A wikilink to` — the old `notes` and `folder_of` — with
  the following (`folder_of` is now `pub`):

```rust
/// The notes (titles and aliases) that match `query`, best first, as seen
/// from the note `from`, and whether to offer "Create note “…”". `vault` is
/// what a note at the vault root shows as its folder.
pub fn notes(ix: &Index, from: &Path, query: &str, vault: &str) -> Notes {
    let cat = ix.catalog();
    let items = rank(ix, query, vault, MAX_RESULTS, false)
        .into_iter()
        .map(|r| Suggestion {
            insert: cat.wiki_text(from, r.path),
            alias: r.alias.then(|| r.label.clone()),
            label: r.label,
            positions: r.positions,
            detail: r.detail,
        })
        .collect();
    Notes {
        items,
        create: creatable(ix, from, query),
    }
}

/// One ranked match: a note's title, or one of its aliases.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranked<'a> {
    pub path: &'a Path,
    /// The title or the alias; `positions` (character indices) matched.
    pub label: String,
    pub positions: Vec<usize>,
    /// The folder (the vault's name at the root); for an alias, "Title ·
    /// folder".
    pub detail: String,
    pub alias: bool,
}

/// The best `limit` titles and aliases for `query` (ED-16, NAV-04): best
/// score, a title before an alias, shallower paths, then by path. With
/// `one_per_note`, a note shows once, by its best match (the quick
/// switcher: two rows that open the same note are noise).
pub fn rank<'a>(
    ix: &'a Index,
    query: &str,
    vault: &str,
    limit: usize,
    one_per_note: bool,
) -> Vec<Ranked<'a>> {
    // A hit, before anything is built for it: results are ranked first and
    // only the few that show get their text.
    struct Hit<'a> {
        score: i32,
        alias: bool,
        depth: usize,
        path: &'a Path,
        label: &'a str,
        title: &'a str,
        positions: Vec<usize>,
    }
    // Best score; a title before an alias; shallower paths; then by path.
    let order = |a: &Hit, b: &Hit| {
        (std::cmp::Reverse(a.score), a.alias, a.depth, a.path).cmp(&(
            std::cmp::Reverse(b.score),
            b.alias,
            b.depth,
            b.path,
        ))
    };
    let mut hits: Vec<Hit> = Vec::new();
    for (path, title) in ix.titles() {
        let first = hits.len();
        let mut offer = |label: &'a str, alias: bool| {
            if let Some(m) = fuzzy_match(query, label) {
                hits.push(Hit {
                    score: m.score,
                    alias,
                    depth: path.components().count(),
                    path,
                    label,
                    title,
                    positions: m.positions,
                });
            }
        };
        offer(title, false);
        if let Some(info) = ix.note(path) {
            for a in &info.aliases {
                if !a.trim().is_empty() && !a.eq_ignore_ascii_case(title) {
                    offer(a, true);
                }
            }
        }
        if one_per_note && hits.len() > first + 1 {
            let best = (first..hits.len())
                .min_by(|&i, &j| order(&hits[i], &hits[j]))
                .unwrap_or(first);
            hits.swap(first, best);
            hits.truncate(first + 1);
        }
    }
    if hits.len() > limit {
        hits.select_nth_unstable_by(limit, order);
        hits.truncate(limit);
    }
    hits.sort_by(order);
    hits.into_iter()
        .map(|h| {
            let folder = folder_of(h.path, vault);
            Ranked {
                path: h.path,
                label: h.label.to_string(),
                positions: h.positions,
                detail: if h.alias {
                    format!("{} · {folder}", h.title)
                } else {
                    folder
                },
                alias: h.alias,
            }
        })
        .collect()
}

/// The folder a result shows: its path, or the vault's name at the root.
pub fn folder_of(path: &Path, vault: &str) -> String {
    match path.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(p) => p.to_string_lossy().into_owned(),
        None => vault.to_string(),
    }
}
```

  Add this test to the module's tests, before `an_exact_title_offers_no_create`:

```rust
    #[test]
    fn one_per_note_keeps_a_notes_best_match() {
        let mut ix = Index::default();
        ix.update(
            Path::new("Garden plan.md"),
            "---\naliases: [GP, Garden]\n---\n",
        );
        ix.update(Path::new("Gift ideas.md"), "x\n");
        // "g" matches the title and both aliases of one note.
        let all = rank(&ix, "g", "Notes", 8, false);
        assert_eq!(all.len(), 4);
        let one = rank(&ix, "g", "Notes", 8, true);
        let paths: Vec<&Path> = one.iter().map(|r| r.path).collect();
        assert_eq!(paths.len(), 2);
        assert!(paths.contains(&Path::new("Garden plan.md")));
        // The alias that matches best is the row, named as an alias.
        let gp = rank(&ix, "gp", "Notes", 8, true);
        assert_eq!(gp[0].label, "GP");
        assert!(gp[0].alias);
        assert_eq!(gp[0].detail, "Garden plan · Notes");
    }
```

  Run: `cargo test -q -p burrow suggest` → 16 passed (the link popup's
  tests are unchanged and still pass).

- [x] **Step 2: `Vault::recent()`.**

  In `crates/burrow/src/app/vault.rs`, after `recent_unopened`:

```rust
    /// The recently viewed notes, newest first, that can still be opened:
    /// on disk and not waiting to be trashed (NAV-04's empty query).
    pub fn recent(&self) -> Vec<PathBuf> {
        // One borrow for the list, then the disk without it.
        let (root, listed): (PathBuf, Vec<PathBuf>) = {
            let b = self.0.borrow();
            let shown = b.state.recent.iter().filter(|p| !b.is_hidden(p));
            (b.root.clone(), shown.cloned().collect())
        };
        listed
            .into_iter()
            .filter(|p| root.join(p).is_file())
            .collect()
    }
```

  And in its tests, before `written_hashes_are_remembered_per_note`:

```rust
    #[test]
    fn recent_lists_the_viewed_notes_that_still_exist() {
        let dir = tempfile::tempdir().unwrap();
        for n in ["a.md", "b.md", "c.md"] {
            std::fs::write(dir.path().join(n), n).unwrap();
        }
        let v = vault_in(dir.path());
        assert!(v.recent().is_empty());
        for n in ["a.md", "gone.md", "b.md", "c.md", "a.md"] {
            v.note_viewed(Path::new(n));
        }
        // Newest first; a note open in a window still counts (the switcher
        // leaves out only its own window's note).
        v.claim(WinId(1), Path::new("c.md")).unwrap();
        assert_eq!(
            v.recent(),
            [PathBuf::from("a.md"), "c.md".into(), "b.md".into()]
        );
    }
```

  Run: `cargo test -q -p burrow recent_lists` → 1 passed.

- [x] **Step 3: The dialog, `app/quick_switcher.rs`.**

  In `crates/burrow/src/editor/complete.rs`, make the row builder shared:
  `fn row_for(entry: &Entry)` becomes `pub(crate) fn row_for(entry: &Entry)`.
  In `crates/burrow/src/app/mod.rs` add `pub mod quick_switcher;` after
  `pub mod probe;`. In `po/POTFILES` add
  `crates/burrow/src/app/quick_switcher.rs` after
  `crates/burrow/src/app/move_dialog.rs`.

  Create `crates/burrow/src/app/quick_switcher.rs`:

```rust
//! The quick switcher (NAV-04, Ctrl+O, board C1): an `AdwDialog` with a
//! search entry over the vault's notes, fuzzy-matched on titles and aliases
//! as the link popup ranks them (`suggest::rank`), "Create note “…”" below
//! them, and a footer of key hints. An empty query lists the recently opened
//! notes, newest first, without the note open in this window (§20).
//!
//! The entry keeps the focus: a capture-phase key controller on the dialog
//! moves the selection (Up, Down) and acts on it (Enter, Shift+Enter,
//! Ctrl+Enter, Esc). The window does what was chosen (`Choice`).

use super::suggest::{self, creatable, folder_of};
use crate::editor::complete::{Entry, Suggestion, row_for};
use crate::i18n::{gettext, gettext_f};
use burrow_core::index::Index;
use relm4::adw::prelude::*;
use relm4::gtk::{gdk, glib, pango};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::{adw, gtk, view};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// How many notes the list shows: C1 shows four; eight fit a laptop screen
/// with room to spare and keep the list a glance.
pub const MAX_RESULTS: usize = 8;

/// A note the list offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    /// The title, or the alias that matched; `positions` (character
    /// indices) are highlighted.
    pub label: String,
    pub positions: Vec<usize>,
    /// The folder (the vault's name at the root); for an alias, "Title ·
    /// folder" (§20).
    pub detail: String,
}

/// What the list shows for a query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Results {
    pub hits: Vec<Hit>,
    /// The index is still being built (VLT-07): a spinner row stands in for
    /// the matches.
    pub waiting: bool,
    /// The name "Create note “…”" offers.
    pub create: Option<String>,
}

/// The rows for `query`. `ix` is `None` while the index builds; `recent` is
/// `Vault::recent()` (only read for an empty query); `notes` is
/// `Vault::notes()` (only read while the index builds); `here` is the note
/// open in this window; `vault` is the vault's name, the folder of a note
/// at its root.
pub fn results(
    ix: Option<&Index>,
    recent: &[PathBuf],
    notes: &[PathBuf],
    here: Option<&Path>,
    query: &str,
    vault: &str,
) -> Results {
    if query.trim().is_empty() {
        // §20: the recently opened notes, newest first, without this
        // window's. They need no index.
        let hits = recent
            .iter()
            .filter(|p| Some(p.as_path()) != here)
            .take(MAX_RESULTS)
            .map(|p| Hit {
                path: p.clone(),
                label: stem_of(p),
                positions: Vec::new(),
                detail: folder_of(p, vault),
            })
            .collect();
        return Results {
            hits,
            waiting: false,
            create: None,
        };
    }
    let from = here.unwrap_or(Path::new(""));
    match ix {
        Some(ix) => Results {
            hits: suggest::rank(ix, query, vault, MAX_RESULTS, true)
                .into_iter()
                .map(|r| Hit {
                    path: r.path.to_path_buf(),
                    label: r.label,
                    positions: r.positions,
                    detail: r.detail,
                })
                .collect(),
            waiting: false,
            create: creatable(ix, from, query),
        },
        // VLT-07: nothing can be fuzzy-matched yet. A note the typed name
        // names exactly (by file name) is offered instead of Create, so
        // Create never makes a second note of a name that exists; any other
        // name can still be made.
        None => match create_target(query).and_then(|n| named_note(notes, n)) {
            Some(path) => {
                let label = stem_of(path);
                Results {
                    hits: vec![Hit {
                        positions: (0..label.chars().count()).collect(),
                        label,
                        detail: folder_of(path, vault),
                        path: path.to_path_buf(),
                    }],
                    waiting: true,
                    create: None,
                }
            }
            None => Results {
                hits: Vec::new(),
                waiting: true,
                create: creatable(&Index::default(), from, query),
            },
        },
    }
}

/// The note `name` names without the index (VLT-07): a bare name by file
/// name, a path (`a/b`, `/a/b`, either with `.md`) by vault path, ignoring
/// case. Aliases need the index, so they aren't matched here. Several
/// matches: the shallowest, then the first by path.
pub fn named_note<'a>(notes: &'a [PathBuf], name: &str) -> Option<&'a Path> {
    let name = name.trim().trim_start_matches('/');
    let name = name
        .strip_suffix(".md")
        .or_else(|| name.strip_suffix(".MD"))
        .unwrap_or(name)
        .to_lowercase();
    if name.is_empty() {
        return None;
    }
    let bare = !name.contains('/');
    notes
        .iter()
        .filter(|p| {
            let key = if bare {
                stem_of(p)
            } else {
                p.with_extension("").to_string_lossy().into_owned()
            };
            key.to_lowercase() == name
        })
        .min_by_key(|p| (p.components().count(), p.as_path()))
        .map(PathBuf::as_path)
}

fn stem_of(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What Ctrl+Enter makes (or opens, if a note has that name): the typed
/// name, when a link could name a note with it.
pub fn create_target(query: &str) -> Option<&str> {
    let name = query.trim();
    (!name.is_empty() && !name.contains(['[', ']', '|', '#', '^'])).then_some(name)
}

/// What the user chose; the window acts on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Open this note here (or present the window that has it), or in a new
    /// window.
    Open { path: PathBuf, new_window: bool },
    /// Create a note with this name where new notes go (NOTE-02), or open
    /// the note that has it already (while the index builds, by
    /// `named_note`).
    Create { name: String, new_window: bool },
}

/// What the dialog needs from the window.
pub struct Init {
    /// The rows for a query, from the vault (`results`).
    pub lookup: Box<dyn Fn(&str) -> Results>,
    pub on_choice: Box<dyn Fn(Choice)>,
    /// The dialog closed, chosen or not.
    pub on_closed: Box<dyn Fn()>,
}

/// One row of the list, by index.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Line {
    Note(PathBuf),
    Create(String),
    Waiting,
}

/// The open dialog. The window keeps it while it is open (the dialog's own
/// handlers hold it weakly) and calls `refresh` when the index changes.
pub struct QuickSwitcher {
    init: Init,
    dialog: adw::Dialog,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    scroller: gtk::ScrolledWindow,
    lines: RefCell<Vec<Line>>,
    /// The text the rows were made for: Enter acts on rows for what is
    /// typed now, not on ones a later key hasn't replaced yet.
    built_for: RefCell<String>,
    /// The next button press opens in a new window (Ctrl, or the middle
    /// button).
    new_window_click: Cell<bool>,
}

/// Open the switcher over `parent`.
pub fn present(parent: &impl IsA<gtk::Widget>, init: Init) -> Rc<QuickSwitcher> {
    view! {
        dialog = adw::Dialog {
            // Not shown (there is no header bar); a screen reader reads it.
            set_title: &gettext("Quick Switcher"),
            set_content_width: 560,
            set_follows_content_size: true,
            add_css_class: "quick-switcher",

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_orientation: gtk::Orientation::Vertical,

                #[name = "search"]
                gtk::SearchEntry {
                    set_hexpand: true,
                    set_placeholder_text: Some(&gettext("Go to a note")),
                    // The rows follow every key: ranking is in memory and
                    // quick (PERF-05), and Enter must act on what is typed
                    // (the default 150 ms delay would leave stale rows).
                    set_search_delay: 0,
                    update_property: &[gtk::accessible::Property::Label(&gettext("Note name"))],
                },

                #[name = "scroller"]
                gtk::ScrolledWindow {
                    set_hscrollbar_policy: gtk::PolicyType::Never,
                    set_propagate_natural_height: true,
                    // Eight results and the Create row (C1's 56 px rows).
                    set_max_content_height: 520,

                    #[name = "list"]
                    gtk::ListBox {
                        add_css_class: "navigation-sidebar",
                        set_selection_mode: gtk::SelectionMode::Single,
                        set_activate_on_single_click: false,
                        set_focusable: false,
                        update_property: &[gtk::accessible::Property::Label(&gettext("Notes"))],
                    },
                },

                gtk::Separator {},

                // C1's footer: the keys, as B3's.
                gtk::Box {
                    add_css_class: "complete-hints",
                    set_spacing: 18,

                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: "↑↓",
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Choose"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Enter"),
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Open"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Shift+Enter"),
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Open in new window"),
                            add_css_class: "dim-label",
                        },
                    },
                    gtk::Box {
                        set_spacing: 6,
                        gtk::Label {
                            set_label: &gettext("Esc"),
                            add_css_class: "keycap",
                        },
                        gtk::Label {
                            set_label: &gettext("Close"),
                            add_css_class: "dim-label",
                        },
                    },
                },
            },
        }
    }
    // The separator above "Create note" is the list's header for that row,
    // as in the link popup (B3).
    list.set_header_func(|row, _| {
        let create = row.widget_name() == "create";
        let rule = gtk::Separator::new(gtk::Orientation::Horizontal);
        row.set_header(create.then_some(&rule));
    });

    let qs = Rc::new(QuickSwitcher {
        init,
        dialog: dialog.clone(),
        search: search.clone(),
        list: list.clone(),
        scroller: scroller.clone(),
        lines: RefCell::default(),
        built_for: RefCell::default(),
        new_window_click: Cell::new(false),
    });

    let w = Rc::downgrade(&qs);
    search.connect_search_changed(move |_| {
        if let Some(q) = w.upgrade() {
            q.refresh();
        }
    });
    // A click opens the row; Ctrl+click and a middle click open it in a new
    // window. The press says which; the list activates on the release.
    let click = gtk::GestureClick::new();
    click.set_button(0);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    let w = Rc::downgrade(&qs);
    click.connect_pressed(move |g, _, _, _| {
        if let Some(q) = w.upgrade() {
            let ctrl = g
                .current_event_state()
                .contains(gdk::ModifierType::CONTROL_MASK);
            q.new_window_click
                .set(ctrl || g.current_button() == gdk::BUTTON_MIDDLE);
        }
    });
    let w = Rc::downgrade(&qs);
    click.connect_released(move |g, _, _, y| {
        let Some(q) = w.upgrade() else { return };
        if g.current_button() == gdk::BUTTON_SECONDARY {
            return;
        }
        if let Some(row) = q.list.row_at_y(y as i32)
            && row.is_selectable()
        {
            q.list.select_row(Some(&row));
            q.choose(q.new_window_click.take());
        }
    });
    list.add_controller(click);

    // The entry keeps the focus; these keys are the list's.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let w = Rc::downgrade(&qs);
    keys.connect_key_pressed(move |_, key, _, mods| {
        let Some(q) = w.upgrade() else {
            return glib::Propagation::Proceed;
        };
        q.key(key, mods)
    });
    dialog.add_controller(keys);

    let w = Rc::downgrade(&qs);
    dialog.connect_closed(move |_| {
        if let Some(q) = w.upgrade() {
            (q.init.on_closed)();
        }
    });

    qs.refresh();
    dialog.set_focus(Some(&search));
    dialog.present(Some(parent));
    // Only here is the window known to take the focus.
    glib::idle_add_local_once(move || {
        search.grab_focus();
    });
    qs
}

impl QuickSwitcher {
    /// Make the rows again for what is typed (and after the index changed).
    pub fn refresh(&self) {
        let text = self.search.text().to_string();
        let r = (self.init.lookup)(&text);
        *self.built_for.borrow_mut() = text;
        // A note stays chosen while it is listed; otherwise the first
        // result is (so the index arriving moves the choice off Create).
        let kept = self.selected().filter(|l| matches!(l, Line::Note(_)));
        let mut lines = Vec::new();
        self.list.remove_all();
        if r.waiting {
            self.list.append(&row_for(&Entry::Waiting));
            lines.push(Line::Waiting);
        }
        for h in r.hits {
            let row = row_for(&Entry::Item(Suggestion {
                label: h.label,
                positions: h.positions,
                detail: h.detail,
                insert: String::new(),
                alias: None,
            }));
            self.list.append(&row);
            lines.push(Line::Note(h.path));
        }
        if let Some(name) = r.create {
            self.list.append(&create_row(&name));
            lines.push(Line::Create(name));
        }
        // An empty list says so to a screen reader by having no rows; it
        // hides, so the footer meets the entry.
        self.scroller.set_visible(!lines.is_empty());
        let at = kept
            .and_then(|k| lines.iter().position(|l| *l == k))
            .or_else(|| lines.iter().position(|l| *l != Line::Waiting));
        *self.lines.borrow_mut() = lines;
        self.select(at);
    }

    fn selected(&self) -> Option<Line> {
        let i = self.list.selected_row()?.index();
        self.lines.borrow().get(usize::try_from(i).ok()?).cloned()
    }

    fn select(&self, at: Option<usize>) {
        let row = at.and_then(|i| self.list.row_at_index(i as i32));
        self.list.select_row(row.as_ref());
        // Focus stays in the entry, so a screen reader follows the choice
        // through the entry's active descendant (the combobox pattern).
        match &row {
            Some(r) => self
                .search
                .update_relation(&[gtk::accessible::Relation::ActiveDescendant(r.upcast_ref())]),
            None => self
                .search
                .reset_relation(gtk::AccessibleRelation::ActiveDescendant),
        }
        // Keep it in sight in a list that scrolls, without taking the
        // entry's focus. Laid out rows only: a fresh list starts at the top.
        if let Some(r) = row
            && let Some(b) = r.compute_bounds(&self.list)
        {
            let adj = self.scroller.vadjustment();
            let (top, bottom) = (f64::from(b.y()), f64::from(b.y() + b.height()));
            if top < adj.value() {
                adj.set_value(top);
            } else if bottom > adj.value() + adj.page_size() {
                adj.set_value(bottom - adj.page_size());
            }
        }
    }

    /// Up and Down move through the rows that can be chosen.
    fn step(&self, down: bool) {
        let lines = self.lines.borrow();
        let can: Vec<usize> = (0..lines.len())
            .filter(|&i| lines[i] != Line::Waiting)
            .collect();
        drop(lines);
        let at = self
            .list
            .selected_row()
            .and_then(|r| can.iter().position(|&i| i as i32 == r.index()));
        let next = match (at, down) {
            (None, _) => can.first(),
            (Some(i), true) => can.get(i + 1).or(can.get(i)),
            (Some(i), false) => can.get(i.saturating_sub(1)),
        };
        if let Some(&i) = next {
            self.select(Some(i));
        }
    }

    fn key(&self, key: gdk::Key, mods: gdk::ModifierType) -> glib::Propagation {
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
        // Belt and braces with the zero search delay: never act on rows
        // made for other text.
        if *self.built_for.borrow() != self.search.text().as_str() {
            self.refresh();
        }
        match key {
            gdk::Key::Up | gdk::Key::KP_Up => self.step(false),
            gdk::Key::Down | gdk::Key::KP_Down => self.step(true),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter if ctrl => {
                // Ctrl+Enter makes the typed name, whatever is selected.
                let text = self.search.text();
                if let Some(name) = create_target(&text) {
                    self.finish(Choice::Create {
                        name: name.to_string(),
                        new_window: shift,
                    });
                }
            }
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter => self.choose(shift),
            gdk::Key::Escape => {
                self.dialog.close();
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    }

    /// Act on the selected row.
    fn choose(&self, new_window: bool) {
        let choice = match self.selected() {
            Some(Line::Note(path)) => Choice::Open { path, new_window },
            Some(Line::Create(name)) => Choice::Create { name, new_window },
            Some(Line::Waiting) | None => return,
        };
        self.finish(choice);
    }

    fn finish(&self, choice: Choice) {
        self.dialog.close();
        (self.init.on_choice)(choice);
    }
}

/// C1's "Create note “…”" row, with its key on the right.
fn create_row(name: &str) -> gtk::ListBoxRow {
    let label = gettext_f("Create note “{title}”", &[("title", name)]);
    view! {
        row = gtk::ListBoxRow {
            set_widget_name: "create",
            set_focusable: false,

            #[wrap(Some)]
            set_child = &gtk::Box {
                set_spacing: 10,

                gtk::Image {
                    set_icon_name: Some("list-add-symbolic"),
                },
                gtk::Label {
                    set_xalign: 0.0,
                    set_hexpand: true,
                    set_ellipsize: pango::EllipsizeMode::End,
                    set_label: &label,
                },
                gtk::Label {
                    set_label: &gettext("Ctrl+Enter"),
                    add_css_class: "caption",
                    add_css_class: "dim-label",
                },
            },
        }
    }
    row.update_property(&[gtk::accessible::Property::Label(&label)]);
    row
}
```

  Its tests, at the end of the same file after one blank line:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn ix() -> Index {
        let mut ix = Index::default();
        for (p, t) in [
            ("Homelab/Home server setup.md", "x\n"),
            ("Home insurance renewal.md", "x\n"),
            ("Recipes/Homemade pasta.md", "x\n"),
            ("Homelab/Homelab budget.md", "x\n"),
            (
                "Projects/Garden plan.md",
                "---\naliases: [GP, Veg patch]\n---\n",
            ),
        ] {
            ix.update(Path::new(p), t);
        }
        ix
    }

    fn paths(r: &Results) -> Vec<&str> {
        r.hits.iter().map(|h| h.path.to_str().unwrap()).collect()
    }

    #[test]
    fn an_empty_query_lists_recent_notes_without_this_windows() {
        let recent: Vec<PathBuf> = ["b.md", "Sub/a.md", "c.md"].map(PathBuf::from).into();
        let r = results(
            Some(&ix()),
            &recent,
            &[],
            Some(Path::new("Sub/a.md")),
            "  ",
            "Notes",
        );
        assert_eq!(paths(&r), ["b.md", "c.md"]);
        assert_eq!(r.hits[0].label, "b");
        assert_eq!(r.hits[0].detail, "Notes");
        assert!(r.hits[0].positions.is_empty());
        assert_eq!(r.create, None);
        assert!(!r.waiting);
        // Recents need no index.
        let r = results(None, &recent, &[], None, "", "Notes");
        assert_eq!(paths(&r), ["b.md", "Sub/a.md", "c.md"]);
        assert_eq!(r.hits[1].detail, "Sub");
        assert!(!r.waiting);
    }

    #[test]
    fn recents_stop_at_the_list_size() {
        let recent: Vec<PathBuf> = (0..20).map(|i| PathBuf::from(format!("{i}.md"))).collect();
        assert_eq!(
            results(None, &recent, &[], None, "", "Notes").hits.len(),
            MAX_RESULTS
        );
    }

    #[test]
    fn a_query_matches_titles_with_their_folder_and_offers_create() {
        let r = results(Some(&ix()), &[], &[], None, "hom", "Notes");
        assert_eq!(r.hits.len(), 4);
        assert!(r.hits.iter().all(|h| h.label.starts_with("Hom")));
        let setup = r
            .hits
            .iter()
            .find(|h| h.label == "Home server setup")
            .unwrap();
        assert_eq!(setup.detail, "Homelab");
        assert_eq!(setup.positions, [0, 1, 2]);
        let renewal = r
            .hits
            .iter()
            .find(|h| h.label.starts_with("Home ins"))
            .unwrap();
        assert_eq!(renewal.detail, "Notes");
        assert_eq!(r.create.as_deref(), Some("hom"));
    }

    #[test]
    fn an_alias_shows_as_itself_under_its_note() {
        let r = results(Some(&ix()), &[], &[], None, "GP", "Notes");
        let h = &r.hits[0];
        assert_eq!(h.label, "GP");
        assert_eq!(h.detail, "Garden plan · Projects");
        assert_eq!(h.path, Path::new("Projects/Garden plan.md"));
        // One row per note, though its title matches too.
        assert_eq!(
            r.hits
                .iter()
                .filter(|h| h.path == Path::new("Projects/Garden plan.md"))
                .count(),
            1
        );
    }

    #[test]
    fn the_list_is_capped() {
        let mut ix = Index::default();
        for i in 0..30 {
            ix.update(Path::new(&format!("Note {i}.md")), "x\n");
        }
        let r = results(Some(&ix), &[], &[], None, "note", "Notes");
        assert_eq!(r.hits.len(), MAX_RESULTS);
    }

    #[test]
    fn create_is_offered_as_the_link_popup_offers_it() {
        let ix = ix();
        // An existing title or alias: no Create row (Ctrl+Enter opens it).
        assert_eq!(
            results(Some(&ix), &[], &[], None, "homelab budget", "Notes").create,
            None
        );
        assert_eq!(
            results(Some(&ix), &[], &[], None, "veg patch", "Notes").create,
            None
        );
        // A path makes its folders; a link's own characters can't.
        assert_eq!(
            results(Some(&ix), &[], &[], None, "Work/Plan", "Notes")
                .create
                .as_deref(),
            Some("Work/Plan")
        );
        assert_eq!(
            results(Some(&ix), &[], &[], None, "a#b", "Notes").create,
            None
        );
        assert_eq!(
            results(Some(&ix), &[], &[], None, "../x", "Notes").create,
            None
        );
    }

    #[test]
    fn while_the_index_builds_there_is_a_spinner_and_create() {
        let r = results(None, &[PathBuf::from("a.md")], &[], None, "hom", "Notes");
        assert!(r.waiting);
        assert!(r.hits.is_empty());
        assert_eq!(r.create.as_deref(), Some("hom"));
    }

    #[test]
    fn while_the_index_builds_a_name_that_exists_offers_its_note() {
        let notes: Vec<PathBuf> = [
            "Homelab/Home server setup.md",
            "Home.md",
            "Deep/Down/Home.md",
        ]
        .map(PathBuf::from)
        .into();
        // Any case, anywhere: the note shows instead of Create.
        let r = results(None, &[], &notes, None, "home SERVER setup", "Notes");
        assert!(r.waiting);
        assert_eq!(r.create, None);
        assert_eq!(paths(&r), ["Homelab/Home server setup.md"]);
        assert_eq!(r.hits[0].label, "Home server setup");
        assert_eq!(r.hits[0].detail, "Homelab");
        // A name that matches nothing is still made.
        let r = results(None, &[], &notes, None, "Home server", "Notes");
        assert!(r.hits.is_empty());
        assert_eq!(r.create.as_deref(), Some("Home server"));
    }

    #[test]
    fn named_note_matches_names_and_paths_ignoring_case() {
        let notes: Vec<PathBuf> = ["Deep/Down/Home.md", "Home.md", "Work/Plan.md"]
            .map(PathBuf::from)
            .into();
        // The shallowest of several.
        assert_eq!(named_note(&notes, " home "), Some(Path::new("Home.md")));
        assert_eq!(named_note(&notes, "home.md"), Some(Path::new("Home.md")));
        assert_eq!(
            named_note(&notes, "work/plan"),
            Some(Path::new("Work/Plan.md"))
        );
        assert_eq!(
            named_note(&notes, "/Deep/Down/Home"),
            Some(Path::new("Deep/Down/Home.md"))
        );
        // A path names its own folder only.
        assert_eq!(named_note(&notes, "Other/Plan"), None);
        assert_eq!(named_note(&notes, "Pla"), None);
        assert_eq!(named_note(&notes, ""), None);
    }

    #[test]
    fn ctrl_enter_takes_a_name_a_link_could_hold() {
        assert_eq!(create_target("  Plan "), Some("Plan"));
        assert_eq!(create_target("Work/Plan"), Some("Work/Plan"));
        assert_eq!(create_target(" "), None);
        assert_eq!(create_target("a|b"), None);
        assert_eq!(create_target("[[x"), None);
    }
}
```

  Append to `crates/burrow/src/style.css`:

```css
/* The quick switcher (NAV-04, board C1): the entry inset in the card, rows
   as the link popup's (B3) with 8 px by 10 px of room and an 8 px radius,
   the Create row under a rule, then the key hints under a full-width rule. */
dialog.quick-switcher entry.search {
  margin: 10px 10px 6px 10px;
  min-height: 40px;
}
dialog.quick-switcher list.navigation-sidebar {
  padding: 0 8px 6px 8px;
}
dialog.quick-switcher list.navigation-sidebar > row {
  margin: 0;
  min-height: 0;
  padding: 8px 10px;
  border-radius: 8px;
}
dialog.quick-switcher list.navigation-sidebar > separator {
  margin: 6px 4px;
}
dialog.quick-switcher box.complete-hints {
  margin: 10px 18px 12px 18px;
}
dialog.quick-switcher box.complete-hints label.dim-label {
  font-size: 13px;
}
```

  (GtkSearchEntry's CSS node is `entry.search`, not `searchentry`.)

  Run: `cargo test -q -p burrow quick_switcher` → 10 passed.

- [x] **Step 4: The action, the accelerator and the window's handling.**

  `crates/burrow/src/app/app.rs`, in the accelerator table after
  `win.new-note`:

```rust
            ("win.quick-switcher", &["<Control>o"]),
```

  `crates/burrow/src/app/window/mod.rs`:
  - imports, after `use super::move_dialog;`:
```rust
use super::quick_switcher::{self, Choice, QuickSwitcher};
```
    and after `use super::sidebar::…;`: `use super::suggest;`
  - `WinMsg`, after `NewNote,`:
```rust
    /// NAV-04: Ctrl+O, the quick switcher.
    QuickSwitcher,
    /// The quick switcher's choice.
    QuickChoice(Choice),
    /// The quick switcher closed.
    QuickClosed,
```
  - `NoteWindow`, last field (and `quick: None,` last in `init`'s model):
```rust
    /// NAV-04: the quick switcher while it is open (its handlers hold it
    /// weakly), to refresh when the index changes.
    quick: Option<Rc<QuickSwitcher>>,
```
  - in `init`, after `action("new-note", || WinMsg::NewNote);`:
```rust
        // Ctrl+O (NAV-04, §14): an application accelerator; GtkTextView
        // has no Ctrl+O binding (§6.1 G16).
        action("quick-switcher", || WinMsg::QuickSwitcher);
```
  - in `update`, the `IndexReady | CatalogChanged` arm, after
    `p.links_changed()`'s `if let` block:
```rust
                // NAV-04: the switcher's rows match against the index.
                if let Some(q) = &self.quick {
                    q.refresh();
                }
```
  - in `update`, after `WinMsg::NewNote => …`:
```rust
            WinMsg::QuickSwitcher => self.quick_switcher(root, &sender),
            WinMsg::QuickChoice(choice) => self.quick_choice(choice, &sender),
            WinMsg::QuickClosed => {
                self.quick = None;
                // Focus goes back to the note (a choice that opened one
                // focuses it too).
                if self.page == Page::Note {
                    self.focus = PendingFocus::Body;
                }
            }
```
  - in `impl NoteWindow`, before `fn new_note_folder`:
```rust
    /// NAV-04: the quick switcher, over this window. Not over another
    /// dialog (Unsaved Changes, Move To…), and not twice.
    fn quick_switcher(&mut self, root: &adw::ApplicationWindow, sender: &ComponentSender<Self>) {
        if self.quick.is_some() || root.visible_dialog().is_some() {
            return;
        }
        let (weak, here) = (self.vault.downgrade(), self.shown_rel());
        let (s1, s2) = (sender.input_sender().clone(), sender.input_sender().clone());
        self.quick = Some(quick_switcher::present(
            root,
            quick_switcher::Init {
                lookup: Box::new(move |query| {
                    let Some(vault) = weak.upgrade() else {
                        return quick_switcher::Results::default();
                    };
                    // Recents are stat'ed for an empty query only; the note
                    // list is read only while the index builds.
                    let recent = if query.trim().is_empty() {
                        vault.recent()
                    } else {
                        Vec::new()
                    };
                    let (name, here) = (vault.name(), here.as_deref());
                    vault
                        .with_index(|ix| {
                            quick_switcher::results(Some(ix), &recent, &[], here, query, &name)
                        })
                        .unwrap_or_else(|| {
                            let notes = vault.notes();
                            quick_switcher::results(None, &recent, &notes, here, query, &name)
                        })
                }),
                on_choice: Box::new(move |c| {
                    s1.send(WinMsg::QuickChoice(c)).ok();
                }),
                on_closed: Box::new(move || {
                    s2.send(WinMsg::QuickClosed).ok();
                }),
            },
        ));
    }

    /// NAV-04: open the chosen note as a followed link does (WIN-01: the
    /// window that has it comes forward), or make the typed one as an
    /// unresolved link does (NOTE-02's folder, fixed title); a name that
    /// turns out to exist opens.
    fn quick_choice(&mut self, choice: Choice, sender: &ComponentSender<Self>) {
        match choice {
            Choice::Open { path, new_window } => {
                self.follow_note(path, None, new_window, sender);
            }
            Choice::Create { name, new_window } => {
                let from = self.shown_rel().unwrap_or_default();
                let link = suggest::wiki_link(&name);
                // VLT-07: before the index is built, a note whose file name
                // (or vault path) is the typed name opens, wherever it is,
                // so no second note of that name is made; aliases need the
                // index. Otherwise the name is made.
                let plan = self
                    .vault
                    .with_index(|ix| follow::plan(ix, &from, &link))
                    .unwrap_or_else(|| {
                        let notes = self.vault.notes();
                        match quick_switcher::named_note(&notes, &name) {
                            Some(path) if self.vault.visible(path) => Plan::Note {
                                path: path.to_path_buf(),
                                heading: None,
                            },
                            _ => follow::plan(&Index::default(), &from, &link),
                        }
                    });
                match plan {
                    Plan::Note { path, .. } => self.follow_note(path, None, new_window, sender),
                    Plan::Create { folder, title } => {
                        // After an Unsaved Changes question, the same choice
                        // again (not a followed link, which would need the
                        // index).
                        let again = Choice::Create { name, new_window };
                        self.follow_create(folder, title, new_window, sender, move || {
                            WinMsg::QuickChoice(again)
                        });
                    }
                    _ => self.toast(gettext("Couldn't create a note")),
                }
            }
        }
    }
```

  - `follow_create` takes the new-window flag and the message to resend
    after an Unsaved Changes question, instead of the followed link (so a
    switcher Create is retried as itself, not as a link that needs the
    index). Replace it whole:
```rust
    /// An unresolved wikilink makes its note, fixed, and opens it (ED-10,
    /// NOTE-03): at the vault path the link names, folders and all, or for a
    /// bare name where new notes go (NOTE-02). `redo` is sent to try again
    /// once an Unsaved Changes question is settled.
    fn follow_create(
        &mut self,
        folder: Option<PathBuf>,
        title: String,
        new_window: bool,
        sender: &ComponentSender<Self>,
        redo: impl FnOnce() -> WinMsg,
    ) {
        if !follow::can_name_a_note(&title)
            || folder
                .as_deref()
                .is_some_and(|d| !follow::can_name_folders(d))
        {
            self.toast(gettext("Couldn't create a note"));
            return;
        }
        // §20: no note is made while a move runs.
        if self.vault.move_running() {
            self.toast(gettext("Still updating links. Try again in a moment."));
            return;
        }
        if !new_window {
            // FILE-04: the note being left is saved first, and if it can't
            // be, the question comes before anything is made.
            if !self.leave_ok(sender, redo) {
                return;
            }
        }
        let folder = folder.unwrap_or_else(|| self.new_note_folder());
        let rel = match self.vault.new_named_note(&folder, &title) {
            Ok(rel) => rel,
            // The index was behind the disk: the note is there, so open it.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                folder.join(title::file_name(&title))
            }
            Err(e) if e.kind() == std::io::ErrorKind::ResourceBusy => {
                self.toast(gettext("Still updating links. Try again in a moment."));
                return;
            }
            Err(e) => {
                eprintln!("burrow: can't create {title}: {e}");
                self.toast(gettext("Couldn't create a note"));
                return;
            }
        };
        if new_window {
            self.vault.new_window(Some(rel));
        } else {
            self.open_at(rel, None, sender);
        }
    }
```
    and in `follow`, the `Plan::Create` arm becomes:
```rust
            Plan::Create { folder, title } => {
                let (serial, new_window) = (self.serial, f.new_window);
                self.follow_create(folder, title, new_window, sender, move || {
                    WinMsg::Follow(serial, f)
                });
            }
```

  Run: `tools/i18n/update-pot.sh` (8 new msgids: "Quick Switcher", "Go to a
  note", "Note name", "Open", "Shift+Enter", "Open in new window", "Esc",
  "Ctrl+Enter"), then `cargo fmt --check`,
  `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace` (all pass).

- [x] **Step 5: Verify in the container.**

```sh
export BURROW_XVFB_CONTAINER=burrow-m6-t4
tools/sample-vault.sh target/sample-vault-t4
# Recents after opening two notes, an alias, Esc returns focus to the editor:
tools/xvfb/app.sh qs3 "wait 2; key ctrl+o; wait 1; type garden; wait 1; key Return; wait 1; key ctrl+o; wait 1; type sourdough; key Return; wait 1; key ctrl+o; wait 1; shot qs3-recents; type GP; wait 1; shot qs3-alias; key Escape; wait 1; type ZZZ; wait 1; shot qs3-after-esc" target/sample-vault-t4
# Create, Ctrl+Enter on an existing title, Down, Shift+Enter, a note open elsewhere:
tools/xvfb/app.sh qs4 "wait 2; key ctrl+o; type Quick idea; wait 1; shot qs4-create-offer; key ctrl+Return; wait 1; shot qs4-created; key ctrl+o; type home server; wait 1; shot qs4-existing; key ctrl+Return; wait 1; key ctrl+o; type pa; wait 1; key Down; wait 1; shot qs4-down; key Return; wait 1; key ctrl+o; type pizza; wait 1; key shift+Return; wait 2; list; shot qs4-newwin; win 1; key ctrl+o; type pizza; key Return; wait 2; list" target/sample-vault-t4
# Dark, and the index still building:
BURROW_APP_ENV="ADW_DEBUG_COLOR_SCHEME=prefer-dark BURROW_TRACE_INDEX_DELAY_MS=8000" tools/xvfb/app.sh qs5 "wait 1; key ctrl+o; type hom; wait 1; shot qs5-waiting-dark; key Escape; wait 8; key ctrl+o; type hom; wait 1; shot qs5-hom-dark; key Escape; key ctrl+o; type pizza; wait 1; shot qs5-pizza" target/sample-vault-t4
# Click, Ctrl+click:
tools/xvfb/app.sh qs7 "wait 2; key ctrl+o; type pizza; wait 1; click 500,360; wait 2; shot qs7-clicked; key ctrl+o; wait 1; shot qs7-again; key Escape; key ctrl+o; type sour; wait 1; ctrlclick 500,360; wait 2; list; win 1; wshot qs7-w1; key ctrl+o; wait 1; wshot qs7-w1-again" target/sample-vault-t4
# Refresh when the index is ready; no note open:
BURROW_APP_ENV="BURROW_TRACE_INDEX_DELAY_MS=5000" tools/xvfb/app.sh qs8 "wait 1; key ctrl+o; type hom; wait 1; shot qs8-waiting; wait 6; shot qs8-refreshed; key Escape; wait 1; act trash Journal/2026-11-16.md; wait 2; key ctrl+o; wait 1; shot qs8-none-open; type sour; key Return; wait 1; shot qs8-from-none" target/sample-vault-t4
# Files on disk:
tools/xvfb/app.sh qs9 "wait 2; key ctrl+o; type Quick idea; key ctrl+Return; wait 2; sh ls -la Journal; key ctrl+o; type Work/Plan; wait 1; key Return; wait 2; sh ls -la Work; key ctrl+o; type quick idea; wait 1; shot qs9-quick-exists; key ctrl+Return; wait 1; sh ls Journal; shot qs9-opened-existing" target/sample-vault-t4
# Enter right after typing (keys in one burst, no pause) acts on what is typed:
tools/xvfb/app.sh fx1 "wait 2; key ctrl+o; wait 1; type sourdough; key Return; wait 1; key ctrl+o; wait 1; key g p Return; wait 1; shot fx1-gp-burst; key ctrl+o; wait 1; key h o m e space s Return; wait 1; shot fx1-homes-burst" target/sample-vault-t4
# While the index builds, an existing name opens its note instead of a second one:
BURROW_APP_ENV="BURROW_TRACE_INDEX_DELAY_MS=10000" tools/xvfb/app.sh fx2 "wait 1; key ctrl+o; type home SERVER; wait 1; shot fx2-indexing-existing; key ctrl+Return; wait 1; shot fx2-opened; sh find . -iname 'home server*'; key ctrl+o; type Brand new; key ctrl+Return; wait 1; sh find . -iname 'brand new*'" target/sample-vault-t4
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md
tools/xvfb/down.sh
```

  Expect, next to `design/mockups/C1-Quick-switcher.png`:
  - `qs3-recents`: empty entry with "Go to a note", rows "Garden plan /
    Projects" (selected) and "2026-11-16 / Journal"; Sourdough (open here)
    absent; no Create row.
  - `qs3-alias`: one row "GP" (accent, bold) with "Garden plan · Projects";
    no Create row (the alias names a note).
  - `qs3-after-esc`: dialog gone, "ZZZ" typed at the start of the note body.
  - `qs4-create-offer`: only "+ Create note “Quick idea”" with "Ctrl+Enter"
    dim on the right, selected. `qs4-created`: "Quick idea" open, in the
    sidebar under Journal (NOTE-02: the sidebar's folder); `sh ls` shows
    `Journal/Quick idea.md`, 0 bytes.
  - `qs4-existing`: "Home server / Projects" with all letters highlighted,
    no Create row; Ctrl+Enter opens it.
  - `qs4-down`: for `pa`, the second row (Packing list) selected after Down;
    the alias "Veg patch" shows "Garden plan · Projects"; Create row under a
    rule. Enter opens Packing list.
  - `qs4-newwin` and `list`: two windows, the new one on "Pizza dough";
    after `win 1` and Enter on Pizza dough, still two windows and window 1
    keeps its note (the other window is presented).
  - `qs5-waiting-dark`: dark card; spinner row "Indexing the vault…", then
    the Create row, selected. `qs5-hom-dark`: dark rows with light-accent
    highlights.
  - `qs8-refreshed`: the rows arrived while open, and the first result
    ("Home") is selected, not Create.
  - `qs8-none-open`: over "No Note Open", the switcher opens (the trashed
    note is not offered); `qs8-from-none` shows Sourdough opened.
  - `qs7-clicked`: a click opened Pizza dough; `list` after Ctrl+click shows
    a second window on Sourdough; `qs7-w1-again` shows the switcher opening
    again in window 1.
  - `qs9`: `Work/Plan.md` made (folder created); `quick idea` + Ctrl+Enter
    opens `Journal/Quick idea.md` and makes no second file.
  - `fx1-gp-burst`: Garden plan open (the alias GP), not the recent note
    the empty query listed (the bug this guards against opened
    2026-11-16). `fx1-homes-burst`: Home server open.
  - `fx2-indexing-existing`: spinner row, then "Home server / Projects"
    (all letters highlighted) selected, no Create row. Ctrl+Enter opens it;
    `find` lists only `./Projects/Home server.md`. "Brand new" is made
    (`./Projects/Brand new.md`, the sidebar's folder).
  - Fidelity: 162 PASS, 0 FAIL.

- [x] **Step 6: Commit.** (As built, the review fixes landed as a second
  commit, `fix(app): quick switcher review round 1 (NAV-04, VLT-07)`; one
  commit of the final code is equivalent.)

```sh
git add crates po
git commit -m "feat(app): the quick switcher (NAV-04)"
```


### Task 5: Search in the sidebar, and matches highlighted in the note

**Requirements:** NAV-05 (boards C2, C4), NAV-01 (the sidebar header's search toggle), §14 (Ctrl+Shift+F), §15, VLT-07, VLT-01, §20 "Decided while planning milestone 6" (front-matter matches highlight their property row; every matching note with up to five lines and "{n} more in this note"; title matches first).

**Verification:** container-verified (screenshots `task-5-shots/t5-*.png` next to C2 and C4, light and dark; keyboard-only, click, Ctrl+click, Shift+Enter, front matter, raw mode, edit-clears, indexing, 5,000-note and >10 MB runs), fidelity r1 167 PASS / 0 FAIL (5 new), highlights in other windows cleared when the search closes or changes (`t5-l*`), leak probe PASS with highlights, `cargo test --workspace` 1000 passed. Reproduces `79501f4` and its review fix `3ffb8c7` together (diffs against `0fb63d2`).

**Files:**
- Create: `crates/burrow/src/app/search_view.rs` (the search page: entry, caption, virtualized result list, C4 status page; pure row model, snippet clean-up, caption, selection keeping)
- Modify: `crates/burrow/src/app/mod.rs` (module), `crates/burrow/src/app/window/mod.rs` (toggle, sidebar `gtk::Stack` "tree"/"search", `win.search`, messages, `Found` routing, re-runs, opening results, `next_generation`), `crates/burrow/src/app/app.rs` (`<Control><Shift>f`), `crates/burrow/src/app/window/pane.rs` (`Goto::{Top, Front, After}`, `SearchHits`, `Pane::set_search`, clearing on edit and reload, plain-view `go_to`), `crates/burrow/src/app/window/backlinks.rs` (shared `chipped_all`, `snippet_attrs`), `crates/burrow/src/editor/view.rs` (match layer), `crates/burrow/src/editor/mod.rs` (`LiveEditor::set_matches`, `matches`, cleared on every buffer change), `crates/burrow/src/editor/palette.rs` (`hit_bg`), `crates/burrow/src/properties/mod.rs` and `row.rs` (`PropertiesBlock::set_matches`, `.search-match` class), `crates/burrow/src/app/probe.rs` and `app/vault.rs` (`BURROW_LEAK_PROBE_QUERY`, `Vault::shown_search_hits`), `crates/burrow/src/dev/fidelity.rs` (`search_matches` checks), `crates/burrow/src/style.css`, `po/POTFILES`, `po/burrow.pot`, `docs/superpowers/specs/2026-11-08-burrow-v1-design.md` (§6.1 G21)

**Interfaces (as built):**
- `search_view`: `pub enum Item { Note { title, ranges, folder }, Line { line, col, snippet, ranges, front }, More { n, after } }`, `pub struct Row { path, item }` with `key() -> Key` and `target() -> Goto`; `pub enum Key { Note(PathBuf), Line(PathBuf, i32), More(PathBuf) }`; `pub fn rows(&Results) -> Vec<Row>`, `first_choice(&[Row]) -> Option<usize>`, `keep_selection(&[Row], Option<&Key>) -> Option<usize>`, `caption(total, notes) -> String`, `plain(text, ranges)`, `shorten(text, ranges, max)`, `shown(snippet, ranges)`; `pub struct Open { path, to: Goto, new_window }`; component `SearchView` (`Init = ()`), `SearchMsg { Changed, Activate(bool), Found { query, results: Arc<Results> }, Indexing(String), OpenRow(u32, bool), OpenSelected(bool), IntoList, ToEntry, Focus, Clear, SetText(String), Restyle }`, `SearchOut { Query(String), Open(Open), Close }`. Rows click through the page's action group `search.open` / `search.open-new` (u32 position).
- `pane::Goto` gains `Top`, `Front(Pos)` (front-matter match: the block when it shows, the text with Show Markdown Syntax), `After(i32)` ("{n} more": the first match on a later line). `pane::Hit = (i32, Range<usize>, Option<String>)`; `pane::SearchHits` (`new`, `apply`, `show`, `forget`, `clear_on_change(&Rc<RefCell<SearchHits>>, &Buffer, &PropertiesBlock, &Rc<Cell<bool>>)`, crate-visible; the pane and the fidelity check share `clear_on_change`); `Pane::set_search(Option<&Query>)`, `Pane::search_hit_count()`.
- `LiveEditor::set_matches(Vec<markdown::Range>)`, `LiveEditor::matches()`; any buffer change clears them (no separate `clear`: `set_matches(Vec::new())`). `LiveView::set_matches`, `matches`, `match_widths`.
- `Palette::hit_bg` (C2's `--hit`: light `#f8e45c` at 75%, dark `#f6d32d` at 45%).
- `PropertiesBlock::set_matches(&[String])` (keys), `matched_rows()` (checks); `PropertyRow::set_matched(on, dark)` (classes `search-match`, `search-match-dark`).
- `backlinks::chipped_all(text, &[Range]) -> (String, Vec<Range>)`, `backlinks::snippet_attrs(len, &[Range], bg: RGBA, dim: bool) -> pango::AttrList` (both `pub(crate)`); `chipped` is now a wrapper.
- Window: `WinMsg::{Search, SearchToggled(bool), SearchEvent(SearchOut), SearchFor(String), OpenResult(search_view::Open), Reveal { to: Goto, query: Option<String>, from: (WinId, u64) }, ForgetReveal { from: WinId, before: u64 }}`; fields `search`, `searching`, `generation`, `search_gen`, `search_query`, `revealed: BTreeSet<WinId>`, `revealed_by: Option<(WinId, u64)>`; `fn reveal_forgotten(by, from, before) -> bool` (unit-tested); `fn forget_reveals()`, called when the search closes, its query changes, or the window closes; `fn next_generation(&mut self) -> u64` (Task 6 takes its tag generations from it). The sidebar content is a `gtk::Stack` with pages `"tree"` and `"search"`, chosen by `model.searching` (Task 6 adds its page and turns the bool into an enum).
- `Vault::shown_search_hits(WinId) -> usize` (leak probe only).

**Choices made (user-visible, for Ben):**
- Opening a result keeps keyboard focus on the search page (the list, or the entry after Enter there); the cursor goes to the match start (`go_to_pos`), which reveals the element's hidden syntax (ED-21's rule) without moving focus. A front-matter result with the block shown scrolls to the top (the row is highlighted); with Show Markdown Syntax it goes to the match in the text.
- While the search is open, any note shown in that window (by a result, Back, a link, the switcher) shows the current query's matches: the page still shows that query, so the note agrees with it. They are re-applied only when the query changes, a result is chosen, or a note is shown; a live re-run (`IndexChanged`, which the user's own autosave sends) leaves an edited note clean.
- A result chosen for a note open in another window (or opened in a new one) highlights there too; those highlights go when that note is edited or replaced, or when the search that put them closes or changes its query (Ben's ruling, review round 1: the originating window sends `ForgetReveal` to each window it highlighted, keyed by its id and search generation; a window with its own open search shows its own matches again).
- Ctrl+Shift+F while the search is open focuses the entry and selects its text (it does not close); the toggle button closes. Esc anywhere on the page closes; focus then goes to the note body.
- Snippets drop Markdown markers (as C2 shows "Configure restic backups #todo" for a task line): leading `#`/`>`/bullets/numbers/task boxes, `**` `__` `~~` `==` and backtick pairs, wikilink brackets (alias shown), link URLs. Long snippets are cut to about 120 characters around the first match. A code-block line is shown plain (the result doesn't say it is code).
- The entry's placeholder and accessible label are "Search notes"; the list is "Search results".
- The property highlight tints the whole value cell (36 px tall), not just its text: the value widgets fill the column, so a CSS class can't hug the text.

- [x] **Step 1: The search match colour (THEME-01)**

`hit_bg` in the palette, from the mockup generator's `--hit`, with tests. Apply this diff (against `0fb63d2`):

```diff
diff --git a/crates/burrow/src/editor/palette.rs b/crates/burrow/src/editor/palette.rs
index 6dd4e4a..eb88f15 100644
--- a/crates/burrow/src/editor/palette.rs
+++ b/crates/burrow/src/editor/palette.rs
@@ -62,6 +62,9 @@ pub struct Palette {
     /// An unresolved wikilink: the accent text dimmed (ED-07, board R1's
     /// `.wl.unres` is the accent at 62% opacity), and its dashed underline.
     pub unresolved: RGBA,
+    /// A search match (NAV-05, board C2's `.hit`, the generator's `--hit`):
+    /// GNOME's yellow under the text, in the results and in the note.
+    pub hit_bg: RGBA,
     callouts: [CalloutColors; 4],
 }
 
@@ -96,6 +99,8 @@ impl Palette {
                 tag_bg,
                 mark_bg,
                 unresolved,
+                // GNOME's yellow 3 (`@yellow_3`) at 45%.
+                hit_bg: rgba(0xf6d32d, 0.45),
                 callouts: [
                     CalloutColors {
                         bg: rgba(0x3584e4, 0.17),
@@ -131,6 +136,8 @@ impl Palette {
                 tag_bg,
                 mark_bg,
                 unresolved,
+                // GNOME's yellow 2 (`@yellow_2`) at 75%.
+                hit_bg: rgba(0xf8e45c, 0.75),
                 callouts: [
                     CalloutColors {
                         bg: rgb(0xe6effb),
@@ -199,6 +206,8 @@ mod tests {
         assert_eq!(p.callout(CalloutKind::Warning).fg, rgb(0x7a4d00));
         // Sampled from the highlighted word on board R1.
         assert_eq!(p.highlight_bg, rgb(0xfbef9d));
+        // C2's search match (`--hit`).
+        assert_eq!(p.hit_bg, rgba(0xf8e45c, 0.75));
     }
 
     #[test]
@@ -209,6 +218,7 @@ mod tests {
         assert_eq!(p.callout(CalloutKind::Tip).fg, rgb(0x8ff0a4));
         // Sampled from the highlighted word on board R2.
         assert_eq!(p.highlight_bg, rgb(0x625723));
+        assert_eq!(p.hit_bg, rgba(0xf6d32d, 0.45));
     }
 
     #[test]
```

- [x] **Step 2: Share the snippet chips with backlinks**

`chipped_all` (several ranges) and `snippet_attrs` (any tint, dim or not) replace the private `highlight`; `chipped` wraps `chipped_all`; a new test. Apply this diff (against `0fb63d2`):

```diff
diff --git a/crates/burrow/src/app/window/backlinks.rs b/crates/burrow/src/app/window/backlinks.rs
index eb54999..01571b6 100644
--- a/crates/burrow/src/app/window/backlinks.rs
+++ b/crates/burrow/src/app/window/backlinks.rs
@@ -187,51 +187,75 @@ const CHIP_PAD: char = '\u{202f}';
 /// chip, and the chip's range in the result (byte offsets). A range that
 /// isn't in the text is shown as it is, with no chip.
 pub fn chipped(text: &str, link: &Range<usize>) -> (String, Option<Range<usize>>) {
-    let ok = link.start < link.end
-        && link.end <= text.len()
-        && text.is_char_boundary(link.start)
-        && text.is_char_boundary(link.end);
-    if !ok {
-        return (text.to_string(), None);
-    }
-    let mut out = String::with_capacity(text.len() + 2 * CHIP_PAD.len_utf8());
-    out.push_str(&text[..link.start]);
-    out.push(CHIP_PAD);
-    out.push_str(&text[link.clone()]);
-    out.push(CHIP_PAD);
-    let end = out.len();
-    out.push_str(&text[link.end..]);
-    (out, Some(link.start..end))
+    let (out, chips) = chipped_all(text, std::slice::from_ref(link));
+    (out, chips.into_iter().next())
 }
 
-/// Pango attributes for a snippet (B4): the whole line in the dim text
-/// colour, and the link's chip, the accent's tint under the same text
+/// `chipped` for several ranges (a search snippet's matches, NAV-05):
+/// ascending, not overlapping. Each range that is in the text gets its
+/// padding; one that isn't (empty, past the end, inside a character, or
+/// before the previous one's end) is left out, and its text shows plain.
+pub(crate) fn chipped_all(text: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
+    let mut out = String::with_capacity(text.len() + ranges.len() * 2 * CHIP_PAD.len_utf8());
+    let mut chips = Vec::with_capacity(ranges.len());
+    let mut done = 0;
+    for r in ranges {
+        let ok = r.start < r.end
+            && r.start >= done
+            && r.end <= text.len()
+            && text.is_char_boundary(r.start)
+            && text.is_char_boundary(r.end);
+        if !ok {
+            continue;
+        }
+        out.push_str(&text[done..r.start]);
+        let start = out.len();
+        out.push(CHIP_PAD);
+        out.push_str(&text[r.clone()]);
+        out.push(CHIP_PAD);
+        chips.push(start..out.len());
+        done = r.end;
+    }
+    out.push_str(&text[done..]);
+    (out, chips)
+}
+
+/// A colour as Pango's 16-bit channels.
+fn to16(v: f32) -> u16 {
+    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
+}
+
+/// Pango attributes for a snippet (B4, C2): the whole line in the dim text
+/// colour when `dim`, and each chip with `bg` under the same text
 /// (THEME-01: the palette's colours, which follow the style and accent).
-fn highlight(len: usize, chip: Option<&Range<usize>>) -> pango::AttrList {
-    let p = palette::current();
-    let to16 = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
+pub(crate) fn snippet_attrs(
+    len: usize,
+    chips: &[Range<usize>],
+    bg: gdk::RGBA,
+    dim: bool,
+) -> pango::AttrList {
     let list = pango::AttrList::new();
-    let mut fg = pango::AttrColor::new_foreground(
-        to16(p.dim.red()),
-        to16(p.dim.green()),
-        to16(p.dim.blue()),
-    );
-    fg.set_start_index(0);
-    fg.set_end_index(len as u32);
-    list.insert(fg);
-    if let Some(chip) = chip {
-        let (start, end) = (chip.start as u32, chip.end as u32);
-        let mut bg = pango::AttrColor::new_background(
-            to16(p.mark_bg.red()),
-            to16(p.mark_bg.green()),
-            to16(p.mark_bg.blue()),
+    if dim {
+        let p = palette::current();
+        let mut fg = pango::AttrColor::new_foreground(
+            to16(p.dim.red()),
+            to16(p.dim.green()),
+            to16(p.dim.blue()),
         );
-        let mut alpha = pango::AttrInt::new_background_alpha(to16(p.mark_bg.alpha()));
-        bg.set_start_index(start);
-        bg.set_end_index(end);
+        fg.set_start_index(0);
+        fg.set_end_index(len as u32);
+        list.insert(fg);
+    }
+    for chip in chips {
+        let (start, end) = (chip.start as u32, chip.end as u32);
+        let mut tint =
+            pango::AttrColor::new_background(to16(bg.red()), to16(bg.green()), to16(bg.blue()));
+        let mut alpha = pango::AttrInt::new_background_alpha(to16(bg.alpha()));
+        tint.set_start_index(start);
+        tint.set_end_index(end);
         alpha.set_start_index(start);
         alpha.set_end_index(end);
-        list.insert(bg);
+        list.insert(tint);
         list.insert(alpha);
     }
     list
@@ -318,7 +342,8 @@ impl FactoryComponent for Row {
 
     fn init_model(entry: Entry, _: &DynamicIndex, _: FactorySender<Self>) -> Self {
         let (shown, chip) = chipped(&entry.text, &entry.link);
-        let attrs = highlight(shown.len(), chip.as_ref());
+        let chips: Vec<Range<usize>> = chip.into_iter().collect();
+        let attrs = snippet_attrs(shown.len(), &chips, palette::current().mark_bg, true);
         Row {
             entry,
             shown,
@@ -834,6 +859,18 @@ mod tests {
         assert_eq!(chipped("Ünï", &(1..2)), ("Ünï".to_string(), None));
     }
 
+    #[test]
+    fn every_match_gets_its_own_chip() {
+        let (s, chips) = chipped_all("restic and Restic", &[0..6, 11..17]);
+        let shown: Vec<&str> = chips.iter().map(|c| &s[c.clone()]).collect();
+        assert_eq!(shown, ["\u{202f}restic\u{202f}", "\u{202f}Restic\u{202f}"]);
+        assert_eq!(&s[chips[0].end..chips[1].start], " and ");
+        // A range that isn't in the text, or goes backwards, is left out.
+        let (s, chips) = chipped_all("abc", &[1..2, 0..1, 2..9]);
+        assert_eq!((s.as_str(), chips.len()), ("a\u{202f}b\u{202f}c", 1));
+        assert_eq!(chipped_all("abc", &[]), ("abc".to_string(), Vec::new()));
+    }
+
     #[test]
     fn row_speech_names_the_note_then_the_line() {
         let (list, _) = entries(vec![link(
```

- [x] **Step 3: The editor's match layer (G1/G2-safe)**

Matches are drawn in `draw_decos` after the pills, one rounded box per display-line piece from `pill_segments` (cursor locations only, never `get_iter_location`/`get_iter_at_location`). The editor clears them on every buffer change. Apply this diff (against `0fb63d2`):

```diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index ce49065..7e0bcc1 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -387,6 +387,9 @@ impl LiveEditor {
         let w = Rc::downgrade(&inner);
         inner.buffer.connect_changed(move |_| {
             if let Some(i) = w.upgrade() {
+                // NAV-05: search matches were found in the text as it was;
+                // any change (an edit, a load, a reload) clears them.
+                i.view.set_matches(Vec::new());
                 Inner::schedule(&i);
             }
         });
@@ -596,6 +599,18 @@ impl LiveEditor {
         }
     }
 
+    /// NAV-05: highlight these search matches (byte ranges, each on one
+    /// line) until the text changes, which clears them. Set them after a
+    /// load: loading changes the text.
+    pub fn set_matches(&self, ranges: Vec<Range>) {
+        self.inner.view.set_matches(ranges);
+    }
+
+    /// The search matches drawn now (the fidelity checks).
+    pub fn matches(&self) -> Vec<Range> {
+        self.inner.view.matches()
+    }
+
     /// Replace the text (not undoable), style it, and put the cursor at the
     /// first body position (ED-05).
     pub fn load(&self, text: &str) {
diff --git a/crates/burrow/src/editor/view.rs b/crates/burrow/src/editor/view.rs
index 9df5655..2ca3313 100644
--- a/crates/burrow/src/editor/view.rs
+++ b/crates/burrow/src/editor/view.rs
@@ -86,6 +86,8 @@ mod imp {
         /// Single-line unresolved wikilinks, which get a dashed underline
         /// (ED-07).
         pub unresolved: RefCell<Vec<Range>>,
+        /// Search matches (NAV-05), each on one line, drawn under the text.
+        pub matches: RefCell<Vec<Range>>,
         pub palette: RefCell<Option<Palette>>,
         pub line_width: Cell<LineWidth>,
         pub margin: Cell<i32>,
@@ -189,6 +191,36 @@ impl LiveView {
         }
     }
 
+    /// NAV-05: the search's matches in this note, drawn as C2's yellow
+    /// under the text. Each range is on one line (a multi-line one is
+    /// skipped). Drawn here, not with a tag or GtkSourceView's search
+    /// highlighting: the editor has no style scheme, and a tag's background
+    /// can't round its corners or reach past hidden text (§6.1 G1, G2).
+    pub fn set_matches(&self, ranges: Vec<Range>) {
+        if *self.imp().matches.borrow() != ranges {
+            *self.imp().matches.borrow_mut() = ranges;
+            self.queue_draw();
+        }
+    }
+
+    /// The matches drawn now.
+    pub fn matches(&self) -> Vec<Range> {
+        self.imp().matches.borrow().clone()
+    }
+
+    /// The drawn width of each match, in px, summed over its display-line
+    /// pieces (the fidelity checks: a match beside hidden syntax still has
+    /// its box).
+    pub fn match_widths(&self) -> Vec<i32> {
+        (self.imp().matches.borrow().iter())
+            .map(|r| {
+                (self.pill_segments(*r).iter())
+                    .map(|(a, x2, ..)| x2 - a.x())
+                    .sum()
+            })
+            .collect()
+    }
+
     pub fn set_palette(&self, palette: Palette) {
         *self.imp().palette.borrow_mut() = Some(palette);
         self.queue_draw();
@@ -504,6 +536,25 @@ impl LiveView {
                 }
             }
         }
+        // After the pills, so a match inside one shows on top of its tint.
+        for range in self.imp().matches.borrow().iter() {
+            if range.start.line != range.end.line
+                || range.start.line < first
+                || range.start.line > last
+            {
+                continue;
+            }
+            for (a, x2, starts, ends) in self.pill_segments(*range) {
+                let x1 = a.x() as f32 - if starts { MATCH_PAD } else { 0.0 };
+                let x2 = x2 as f32 + if ends { MATCH_PAD } else { 0.0 };
+                // Hidden text has no width: nothing to draw.
+                if x2 - x1 <= 2.0 * MATCH_PAD && starts && ends {
+                    continue;
+                }
+                let rect = graphene::Rect::new(x1, a.y() as f32, x2 - x1, a.height() as f32);
+                rounded(snapshot, rect, MATCH_RADIUS, &pal.hit_bg);
+            }
+        }
         for (at, kind) in self.imp().icons.borrow().iter() {
             if at.line < first || at.line > last {
                 continue;
@@ -527,6 +578,10 @@ const DASH_GAP: f32 = 2.0;
 /// How far above a line's bottom the dashes sit, in px.
 const UNDERLINE_RISE: f32 = 2.0;
 
+/// A search match's box: C2's `.hit` has 1 px of padding and 3 px corners.
+const MATCH_PAD: f32 = 1.0;
+const MATCH_RADIUS: f32 = 3.0;
+
 /// Gap between two pills, or between a pill and the text beside it, in px.
 /// R1 shows about 4 px between its tag pills.
 pub const PILL_GAP: f32 = 4.0;
```

- [x] **Step 4: Property rows highlighted for front-matter matches (§20)**

The block remembers the matched keys and re-applies them to rows it rebuilds and on a style change (the dark variant is a class, because the app CSS's `prefers-color-scheme` query doesn't follow `AdwStyleManager`). Apply this diff (against `0fb63d2`):

```diff
diff --git a/crates/burrow/src/properties/mod.rs b/crates/burrow/src/properties/mod.rs
index 8ad77df..261a160 100644
--- a/crates/burrow/src/properties/mod.rs
+++ b/crates/burrow/src/properties/mod.rs
@@ -209,6 +209,8 @@ struct Inner {
     parsed: RefCell<Parsed>,
     /// Show Markdown Syntax is on (ED-06).
     raw: Cell<bool>,
+    /// NAV-05: the keys whose values hold a search match (§20).
+    matches: RefCell<Vec<String>>,
     /// False on a note Burrow won't change: values have no editors.
     editable: Cell<bool>,
     on_edit: RefCell<Option<EditHandler>>,
@@ -482,6 +484,7 @@ impl PropertiesBlock {
             add_open: Cell::new(false),
             parsed: RefCell::new(Parsed::None),
             raw: Cell::new(false),
+            matches: RefCell::default(),
             editable: Cell::new(true),
             on_edit: RefCell::default(),
             on_notice: RefCell::default(),
@@ -506,6 +509,7 @@ impl PropertiesBlock {
             let h = sm.connect_notify_local(Some(prop), move |_, _| {
                 if let Some(b) = weak.upgrade() {
                     b.links_changed();
+                    b.show_matches();
                 }
             });
             block.0.style_handlers.borrow_mut().push(h);
@@ -848,6 +852,30 @@ impl PropertiesBlock {
         self.update(types);
     }
 
+    /// NAV-05: highlight the values of these keys' rows (a search match is
+    /// in them, §20); empty clears. Rows made later follow it.
+    pub fn set_matches(&self, keys: &[String]) {
+        *self.0.matches.borrow_mut() = keys.to_vec();
+        self.show_matches();
+    }
+
+    /// The keys highlighted now (the fidelity checks).
+    pub(crate) fn matched_rows(&self) -> Vec<String> {
+        let keys = self.0.matches.borrow();
+        (self.0.rows.borrow().iter())
+            .map(|r| r.model().key.clone())
+            .filter(|k| keys.contains(k))
+            .collect()
+    }
+
+    fn show_matches(&self) {
+        let keys = self.0.matches.borrow();
+        let dark = adw::StyleManager::default().is_dark();
+        for row in self.0.rows.borrow().iter() {
+            row.set_matched(keys.contains(&row.model().key), dark);
+        }
+    }
+
     /// ED-06: Show Markdown Syntax hides the block.
     pub fn set_hidden_for_raw(&self, raw: bool) {
         self.0.raw.set(raw);
@@ -898,6 +926,7 @@ impl PropertiesBlock {
             list.remove(row.widget());
         }
         *self.0.rows.borrow_mut() = rows;
+        self.show_matches();
         if let Some(index) = refocus {
             self.0.focus_near(index);
         }
diff --git a/crates/burrow/src/properties/row.rs b/crates/burrow/src/properties/row.rs
index f6fb957..bd396a2 100644
--- a/crates/burrow/src/properties/row.rs
+++ b/crates/burrow/src/properties/row.rs
@@ -461,6 +461,20 @@ impl PropertyRow {
         }
     }
 
+    /// NAV-05: a search match is in this row's value (§20, milestone 6):
+    /// the value gets C2's yellow (`.search-match` in `style.css`), the
+    /// dark style's when `dark`: the style manager's, which the app's CSS
+    /// media query doesn't follow (§6.1 G21).
+    pub fn set_matched(&self, on: bool, dark: bool) {
+        for (class, want) in [("search-match", on), ("search-match-dark", on && dark)] {
+            if want {
+                self.slot.add_css_class(class);
+            } else {
+                self.slot.remove_css_class(class);
+            }
+        }
+    }
+
     /// Whether keyboard focus is in this row.
     pub fn has_focus(&self) -> bool {
         self.root
```

- [x] **Step 5: The pane's search state and the new `Goto` targets**

`SearchHits` finds `search::matches_in` in the pane's own text and shows them (front-matter ones as rows unless raw); an edit (`connect_changed` while loaded) or a reload forgets them; the load job applies them after the text is in and before the deferred `go_to`; a plain (>10 MB) view gets `plain_go`. `first_after` has a unit test. Apply this diff (against `0fb63d2`):

```diff
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index cefa282..d428062 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -26,7 +26,8 @@ use burrow_core::frontmatter::types::TypesError;
 use burrow_core::frontmatter::{self, PropType};
 use burrow_core::fs::{ContentHash, LineEnding, content_hash, write_note};
 use burrow_core::links::ImageTarget;
-use burrow_core::markdown::Pos;
+use burrow_core::markdown::{Pos, Range};
+use burrow_core::search::{self, Query};
 use burrow_core::title::is_empty_note;
 use relm4::adw;
 use relm4::gtk::{self, gdk, glib, prelude::*};
@@ -139,26 +140,169 @@ impl LoadHooks {
     }
 }
 
-/// Where a followed link or a backlink leads inside a note.
+/// Where a followed link, a backlink or a search result leads inside a note.
 #[derive(Clone, Debug, PartialEq, Eq)]
 pub enum Goto {
     /// LINK-01: a `#Heading`.
     Heading(String),
-    /// LINK-03: the line and column of a link.
+    /// LINK-03: the line and column of a link; NAV-05: of a match.
     Pos(Pos),
+    /// NAV-05: the top of the note (a result that matched only its title).
+    Top,
+    /// NAV-05: a match in a front-matter value (§20): the top, where the
+    /// properties block shows its row, or the match itself when the block
+    /// is hidden (Show Markdown Syntax).
+    Front(Pos),
+    /// NAV-05: "{n} more in this note": the first match on a line after
+    /// this one (the result's last listed line).
+    After(i32),
+}
+
+/// One search match in the note: its line, its bytes in the line, and the
+/// property key when it is in a front-matter value (`search::matches_in`).
+pub type Hit = (i32, std::ops::Range<usize>, Option<String>);
+
+/// NAV-05: the search whose matches this pane shows, and the matches it
+/// found in the text it has. Edits and reloads clear the matches.
+#[derive(Default)]
+pub struct SearchHits {
+    query: Option<Query>,
+    hits: Vec<Hit>,
+}
+
+impl SearchHits {
+    /// The matches of `query`, not found yet (the fidelity checks).
+    pub(crate) fn new(query: Query) -> Self {
+        SearchHits {
+            query: Some(query),
+            hits: Vec::new(),
+        }
+    }
+
+    /// Find the query's matches in `e`'s text, and show them: in the text,
+    /// and as highlighted rows in `block` (§20). With the block showing
+    /// (`raw` off), a front-matter match is the row's, not drawn in the
+    /// (hidden) text.
+    pub(crate) fn apply(&mut self, e: &LiveEditor, block: &PropertiesBlock) {
+        self.hits = match &self.query {
+            Some(q) => search::matches_in(&e.text(), q),
+            None => Vec::new(),
+        };
+        self.show(e, block);
+    }
+
+    /// Show the matches found (again: Show Markdown Syntax was switched).
+    pub(crate) fn show(&self, e: &LiveEditor, block: &PropertiesBlock) {
+        let raw = e.raw();
+        let ranges = (self.hits.iter())
+            .filter(|(.., key)| raw || key.is_none())
+            .map(|(line, r, _)| {
+                Range::new(
+                    Pos::new(*line, r.start as i32),
+                    Pos::new(*line, r.end as i32),
+                )
+            })
+            .collect();
+        e.set_matches(ranges);
+        let mut keys: Vec<String> = self.hits.iter().filter_map(|(.., k)| k.clone()).collect();
+        keys.dedup();
+        block.set_matches(&keys);
+    }
+
+    /// NAV-05: an edit clears the search's matches: the editor clears its
+    /// own, and this handler the block's rows, once `loaded` (the load's
+    /// own text isn't an edit). Weak: the buffer holds the handler, and the
+    /// block lives in the header.
+    pub(crate) fn clear_on_change(
+        hits: &Rc<RefCell<SearchHits>>,
+        buffer: &sourceview5::Buffer,
+        block: &PropertiesBlock,
+        loaded: &Rc<Cell<bool>>,
+    ) {
+        let (hits, block, l) = (hits.clone(), block.downgrade(), loaded.clone());
+        buffer.connect_changed(move |_| {
+            if l.get()
+                && let Some(block) = block.upgrade()
+                && let Ok(mut hits) = hits.try_borrow_mut()
+            {
+                hits.forget(&block);
+            }
+        });
+    }
+
+    /// The text changed: the matches no longer fit it. The editor clears
+    /// its own.
+    pub(crate) fn forget(&mut self, block: &PropertiesBlock) {
+        if !self.hits.is_empty() {
+            self.hits.clear();
+            block.set_matches(&[]);
+        }
+    }
 }
 
 impl Goto {
-    fn go(&self, e: &LiveEditor) {
+    fn go(&self, e: &LiveEditor, hits: &[Hit]) {
         match self {
             Goto::Heading(h) => {
                 e.go_to_heading(h);
             }
             Goto::Pos(p) => e.go_to_pos(*p),
+            Goto::Front(p) if e.raw() => e.go_to_pos(*p),
+            Goto::Top | Goto::Front(_) => go_to_top(e),
+            Goto::After(line) => e.go_to_pos(first_after(hits, *line)),
         }
     }
 }
 
+/// "{n} more in this note" (NAV-05): the first match on a line after
+/// `line`, in the text the pane has now; without one (the note changed),
+/// the start of the line after.
+fn first_after(hits: &[Hit], line: i32) -> Pos {
+    (hits.iter())
+        .find(|(l, ..)| *l > line)
+        .map_or(Pos::new(line + 1, 0), |(l, r, _)| {
+            Pos::new(*l, r.start as i32)
+        })
+}
+
+/// The note's top, with its title and properties block in view (NAV-05);
+/// the cursor goes where a load puts it.
+fn go_to_top(e: &LiveEditor) {
+    e.place_cursor(e.first_body_pos());
+    if let Some(adj) = e.view().vadjustment() {
+        adj.set_value(0.0);
+    }
+}
+
+/// VLT-01: a plain, read-only note has no hidden text, so its own iterator
+/// is safe; the column is clamped as `LiveView::iter_at` clamps (§6.1 G3).
+fn plain_go(v: &gtk::TextView, to: &Goto) {
+    let b = v.buffer();
+    let at = match to {
+        Goto::Pos(p) | Goto::Front(p) => *p,
+        Goto::After(line) => Pos::new(line + 1, 0),
+        Goto::Heading(_) | Goto::Top => Pos::new(0, 0),
+    };
+    let mut it = b
+        .iter_at_line(at.line.max(0))
+        .unwrap_or_else(|| b.end_iter());
+    let mut end = it;
+    if !end.ends_line() {
+        end.forward_to_line_end();
+    }
+    let len = b.text(&it, &end, true).len() as i32;
+    let mut col = at.col.clamp(0, len);
+    let line = b.text(&it, &end, true);
+    while !line.is_char_boundary(col as usize) {
+        col -= 1;
+    }
+    it.set_line_index(col);
+    b.place_cursor(&it);
+    let mark = b.create_mark(None, &it, true);
+    v.scroll_to_mark(&mark, 0.0, true, 0.0, 0.3);
+    b.delete_mark(&mark);
+}
+
 pub struct Pane {
     rel: PathBuf,
     /// The note's path as the editor's resolvers see it: they outlive a
@@ -166,6 +310,8 @@ pub struct Pane {
     link_from: Rc<RefCell<PathBuf>>,
     /// Where to scroll to once the note has loaded (LINK-01, LINK-03).
     heading: Rc<RefCell<Option<Goto>>>,
+    /// NAV-05: the search matches shown in the note.
+    search: Rc<RefCell<SearchHits>>,
     full: PathBuf,
     doc: Rc<RefCell<NoteDoc>>,
     body: Body,
@@ -443,6 +589,7 @@ impl Pane {
         let link_from = Rc::new(RefCell::new(rel.to_path_buf()));
         let note_folder = NoteFolder::default();
         let follow = FollowSlot::default();
+        let search = Rc::new(RefCell::new(SearchHits::default()));
 
         // The text area. A fresh editor, empty until the first paint.
         let (body, view): (Body, gtk::TextView) = match opened.read_only {
@@ -511,6 +658,7 @@ impl Pane {
                 }
             });
             properties.set_editable(opened.read_only.is_none());
+            SearchHits::clear_on_change(&search, editor.buffer(), &properties, &loaded);
             let toast = on_toast.clone();
             properties.connect_notice(move |text| toast(text));
             // Weak: the editor's handler above holds the block.
@@ -569,6 +717,7 @@ impl Pane {
             rel: rel.to_path_buf(),
             link_from,
             heading: Rc::default(),
+            search,
             full,
             doc,
             body,
@@ -606,6 +755,8 @@ impl Pane {
             loaded: self.loaded.clone(),
             raw: self.raw.clone(),
             heading: self.heading.clone(),
+            search: self.search.clone(),
+            block: self.properties.downgrade(),
             rel: self.rel.clone(),
             header: self.header.widget().downgrade(),
             t0,
@@ -678,11 +829,29 @@ impl Pane {
     /// note has loaded.
     pub fn go_to(&self, to: Goto) {
         match &self.body {
-            Body::Live(e) if self.loaded.get() => to.go(e),
+            Body::Live(e) if self.loaded.get() => to.go(e, &self.search.borrow().hits),
+            Body::Plain(v) if self.loaded.get() => plain_go(v, &to),
             _ => *self.heading.borrow_mut() = Some(to),
         }
     }
 
+    /// How many search matches the note holds (the leak probe).
+    pub fn search_hit_count(&self) -> usize {
+        self.search.borrow().hits.len()
+    }
+
+    /// NAV-05: show this search's matches in the note (and its rows in the
+    /// properties block, §20) until the text changes, or none. Applied now,
+    /// or once the note has loaded. A plain, too-large note shows none.
+    pub fn set_search(&self, query: Option<&Query>) {
+        let mut hits = self.search.borrow_mut();
+        hits.query = query.cloned();
+        match &self.body {
+            Body::Live(e) if self.loaded.get() => hits.apply(e, &self.properties),
+            _ => hits.hits.clear(),
+        }
+    }
+
     /// PROP-03: the vault's stored property types changed.
     pub fn property_types_changed(&self) {
         // A value still being typed in a row whose type changed goes in
@@ -774,6 +943,9 @@ impl Pane {
             && let Body::Live(e) = &self.body
         {
             e.set_raw(raw);
+            // NAV-05: front-matter matches move between the text and the
+            // block's rows.
+            self.search.borrow().show(e, &self.properties);
         }
         self.header.sync_top_margin_after_raw_switch();
     }
@@ -832,6 +1004,9 @@ impl Pane {
 
     fn reload_with(&mut self, opened: Opened, how: Reload) {
         self.loaded.set(false);
+        // NAV-05: a reload clears the search's matches, like an edit.
+        *self.search.borrow_mut() = SearchHits::default();
+        self.properties.set_matches(&[]);
         match &self.body {
             Body::Live(e) => {
                 match how {
@@ -1127,6 +1302,8 @@ struct LoadJob {
     loaded: Rc<Cell<bool>>,
     raw: Rc<Cell<bool>>,
     heading: Rc<RefCell<Option<Goto>>>,
+    search: Rc<RefCell<SearchHits>>,
+    block: properties::WeakBlock,
     rel: PathBuf,
     /// The header's overlay, for the trace's clearance check.
     header: glib::WeakRef<gtk::Overlay>,
@@ -1176,6 +1353,10 @@ impl LoadJob {
                 if self.raw.get() {
                     e.set_raw(true);
                 }
+                // NAV-05: the search's matches, in the text as loaded.
+                if let Some(block) = self.block.upgrade() {
+                    self.search.borrow_mut().apply(&e, &block);
+                }
                 // LINK-01: a followed `#Heading` link scrolls to it once the
                 // text is in.
                 // The note header sets the top margin from an idle after the
@@ -1183,14 +1364,15 @@ impl LoadJob {
                 // so the scroll waits for the next frame.
                 if let Some(to) = self.heading.take() {
                     let weak = e.downgrade();
+                    let hits = Rc::downgrade(&self.search);
                     let id = Rc::new(Cell::new(None::<glib::SignalHandlerId>));
                     let id2 = id.clone();
                     let handler = clock.connect_after_paint(move |c| {
                         if let Some(h) = id2.take() {
                             c.disconnect(h);
                         }
-                        if let Some(e) = weak.upgrade() {
-                            to.go(&e);
+                        if let (Some(e), Some(hits)) = (weak.upgrade(), hits.upgrade()) {
+                            to.go(&e, &hits.borrow().hits);
                         }
                     });
                     id.set(Some(handler));
@@ -1199,6 +1381,22 @@ impl LoadJob {
             WeakBody::Plain(v) => {
                 let Some(v) = v.upgrade() else { return };
                 v.buffer().set_text(&self.text);
+                // NAV-05: a search result opens at its line (there are no
+                // highlights: no live editor), once the text is laid out.
+                if let Some(to) = self.heading.take() {
+                    let weak = v.downgrade();
+                    let id = Rc::new(Cell::new(None::<glib::SignalHandlerId>));
+                    let id2 = id.clone();
+                    let handler = clock.connect_after_paint(move |c| {
+                        if let Some(h) = id2.take() {
+                            c.disconnect(h);
+                        }
+                        if let Some(v) = weak.upgrade() {
+                            plain_go(&v, &to);
+                        }
+                    });
+                    id.set(Some(handler));
+                }
             }
         }
         self.loaded.set(true);
@@ -1247,6 +1445,20 @@ mod tests {
         assert!(disk_hash(dir.path()).is_err());
     }
 
+    #[test]
+    fn more_in_this_note_opens_at_the_next_matching_line() {
+        let hits: Vec<Hit> = vec![
+            (2, 0..3, None),
+            (9, 4..7, None),
+            (9, 9..12, None),
+            (14, 1..4, None),
+        ];
+        assert_eq!(first_after(&hits, 2), Pos::new(9, 4));
+        assert_eq!(first_after(&hits, 9), Pos::new(14, 1));
+        // None after it (the note changed): the next line.
+        assert_eq!(first_after(&hits, 14), Pos::new(15, 0));
+    }
+
     #[test]
     fn names_are_stems() {
         assert_eq!(stem(Path::new("Sub/My note.md")), "My note");
```

- [x] **Step 6: The search page**

Create `crates/burrow/src/app/search_view.rs` with exactly this content, and register it:

```rust
//! The sidebar's search page (NAV-05, boards C2 and C4): a search entry over
//! the vault's text, then "N results in M notes" and the matching notes,
//! each with its title, its folder and up to five matching lines, or C4's
//! "No Results".
//!
//! - **Asking.** The entry waits 150 ms after the last keystroke (its own
//!   `search-delay`), then the page tells the window the query
//!   (`SearchOut::Query`). The window asks `Vault::search` with a new
//!   generation and hands the answer back (`SearchMsg::Found`), or says the
//!   vault's text isn't read yet (`SearchMsg::Indexing`).
//! - **The list** is a `gtk::ListView` (virtualized: a common word lists
//!   every note in a 5,000-note vault). Its rows are `Row`s, made by `rows`:
//!   a note's title row, its line rows, then "{n} more in this note".
//! - **Keys.** Down in the entry moves into the list; Up on the first row
//!   goes back. Enter opens the selected row, Shift+Enter (or Ctrl+click, or
//!   a middle click) in a new window. Esc anywhere on the page closes the
//!   search (`SearchOut::Close`).
//! - **Opening** is the window's (`SearchOut::Open`): the note opens at the
//!   row's match, and keyboard focus stays on this page.

use crate::app::window::backlinks::{chipped_all, snippet_attrs};
use crate::app::window::pane::Goto;
use crate::editor::palette;
use crate::i18n::{gettext, gettext_f, ngettext_f};
use burrow_core::markdown::Pos;
use burrow_core::search::{Query, Results};
use relm4::adw::prelude::*;
use relm4::gtk::{gdk, gio, glib, pango};
use relm4::prelude::*;
use relm4::typed_view::list::{RelmListItem, TypedListView};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::{adw, gtk, view};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// NAV-05: searching waits this long after the last keystroke.
pub const DEBOUNCE_MS: u32 = 150;

/// A line row and the "more" row are indented to the title's text: the
/// note icon's 16 px and the 8 px after it (board C2).
const INDENT: i32 = 24;

/// What one row of the results shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// The note: its title (matches in `ranges`, bytes) and its folder
    /// (empty at the vault's root).
    Note {
        title: String,
        ranges: Vec<Range<usize>>,
        folder: String,
    },
    /// A matching line: where its first match is (`col`, bytes), the
    /// snippet with its matches (as search cut it: `shown` makes what the
    /// row shows, only for the rows on screen), and whether it is a
    /// front-matter value's.
    Line {
        line: i32,
        col: i32,
        snippet: String,
        ranges: Vec<Range<usize>>,
        front: bool,
    },
    /// "{n} more in this note", after the note's last listed line.
    More { n: usize, after: i32 },
}

/// A row of the results: a note's, and what it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: PathBuf,
    pub item: Item,
}

/// What a row is, across a re-run of the query: the selection is kept on
/// the row with the same key (NAV-05, live updates).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    Note(PathBuf),
    Line(PathBuf, i32),
    More(PathBuf),
}

impl Row {
    pub fn key(&self) -> Key {
        let path = self.path.clone();
        match &self.item {
            Item::Note { .. } => Key::Note(path),
            Item::Line { line, .. } => Key::Line(path, *line),
            Item::More { .. } => Key::More(path),
        }
    }

    /// Where the note opens for this row (NAV-05): a line at its first
    /// match, a front-matter line at the block (§20), "{n} more" at the
    /// sixth matching line, a title at the top.
    pub fn target(&self) -> Goto {
        match &self.item {
            Item::Note { .. } => Goto::Top,
            Item::Line {
                line,
                col,
                front: true,
                ..
            } => Goto::Front(Pos::new(*line, *col)),
            Item::Line { line, col, .. } => Goto::Pos(Pos::new(*line, *col)),
            Item::More { after, .. } => Goto::After(*after),
        }
    }
}

/// What a line row shows: its snippet without Markdown's markers, cut to
/// about three lines, and its matches there.
pub fn shown(snippet: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let (text, ranges) = plain(snippet, ranges);
    shorten(&text, &ranges, SNIPPET_CHARS)
}

/// The folder a result names: its vault-relative folder, empty at the root.
fn folder_of(path: &Path) -> String {
    path.parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn title_of(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The length of a block marker at the start of `s` (a heading's `#`s, a
/// quote's `>`, a list's bullet or number, a task's box), with the space
/// after it; 0 if there is none.
fn block_marker(s: &str) -> usize {
    let b = s.as_bytes();
    let spaced = |n: usize| (b.get(n) == Some(&b' ')).then_some(n + 1);
    let hashes = b.iter().take_while(|c| **c == b'#').count();
    if (1..=6).contains(&hashes) {
        return spaced(hashes).unwrap_or(0);
    }
    match b.first() {
        Some(b'>') => return spaced(1).unwrap_or(1),
        Some(b'-' | b'*' | b'+') => return spaced(1).unwrap_or(0),
        Some(b'[') if matches!(b.get(1), Some(b' ' | b'x' | b'X')) && b.get(2) == Some(&b']') => {
            return spaced(3).unwrap_or(0);
        }
        _ => {}
    }
    let digits = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if (1..=9).contains(&digits) && matches!(b.get(digits), Some(b'.' | b')')) {
        return spaced(digits + 1).unwrap_or(0);
    }
    0
}

/// A snippet as C2 shows it: plain text, without Markdown's markers (a
/// heading's `#`s, list bullets and task boxes at the start; `**`, `__`,
/// `~~`, `==` and backtick pairs; a wikilink's brackets and target when it
/// has an alias; a link's URL), its matches (`ranges`, bytes) moved with
/// it. A marker inside a match is kept, so no match loses its text. Single
/// `*` and `_` emphasis stays: telling it from `2 * 3` or `snake_case`
/// needs the parser, and a stray mark is harmless here.
pub fn plain(text: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let b = text.as_bytes();
    let mut drop = vec![false; b.len()];
    let mut at = 0;
    loop {
        let n = block_marker(&text[at..]);
        if n == 0 {
            break;
        }
        drop[at..at + n].fill(true);
        at += n;
    }
    let find =
        |from: usize, pat: &str| text.get(from..).and_then(|t| t.find(pat)).map(|i| from + i);
    while at < b.len() {
        let rest = &text.as_bytes()[at..];
        if rest.starts_with(b"[[") || rest.starts_with(b"![[") {
            let open = if rest[0] == b'!' { 3 } else { 2 };
            if let Some(close) = find(at + open, "]]") {
                let inner = &text[at + open..close];
                // `[[target|alias]]` shows the alias, `[[target]]` the target.
                let shown = inner.rfind('|').map_or(at + open, |i| at + open + i + 1);
                drop[at..shown].fill(true);
                drop[close..close + 2].fill(true);
                at = close + 2;
                continue;
            }
        }
        // `[text](url)`: the first `]` after the `[` must open the URL.
        if rest[0] == b'['
            && let Some(mid) = find(at + 1, "]")
            && b.get(mid + 1) == Some(&b'(')
            && let Some(close) = find(mid + 2, ")")
        {
            drop[at] = true;
            if at > 0 && b[at - 1] == b'!' {
                drop[at - 1] = true;
            }
            drop[mid..=close].fill(true);
            at = mid;
            continue;
        }
        let pair = ["**", "__", "~~", "=="]
            .into_iter()
            .find(|d| rest.starts_with(d.as_bytes()));
        if let Some(d) = pair
            && !matches!(b.get(at + 2), None | Some(b' '))
            && let Some(close) = find(at + 2, d)
        {
            drop[at..at + 2].fill(true);
            drop[close..close + 2].fill(true);
            at += 2;
            continue;
        }
        if rest[0] == b'`'
            && let Some(close) = find(at + 1, "`")
            && close > at + 1
        {
            drop[at] = true;
            drop[close] = true;
            at = close + 1;
            continue;
        }
        at += 1;
    }
    for r in ranges {
        if let Some(d) = drop.get_mut(r.clone()) {
            d.fill(false);
        }
    }
    // Where each byte of `text` lands in the result.
    let mut kept = Vec::with_capacity(b.len() + 1);
    let mut out = Vec::with_capacity(b.len());
    for (i, byte) in b.iter().enumerate() {
        kept.push(out.len());
        if !drop[i] {
            out.push(*byte);
        }
    }
    kept.push(out.len());
    // Only ASCII bytes are dropped, so the result is still UTF-8.
    let out = String::from_utf8(out).unwrap_or_else(|_| text.to_string());
    let moved = ranges
        .iter()
        .filter(|r| r.end <= b.len() && r.start < r.end)
        .map(|r| kept[r.start]..kept[r.end])
        .filter(|r| r.start < r.end)
        .collect();
    (out, moved)
}

/// A snippet is cut to about this many characters, a third of them
/// before its first match: three lines or so of the sidebar (C2's are one
/// or two).
const SNIPPET_CHARS: usize = 120;

/// `text` cut to `max` characters around its first match, with "…" where
/// it was cut; the matches that are still whole move with it.
pub fn shorten(text: &str, ranges: &[Range<usize>], max: usize) -> (String, Vec<Range<usize>>) {
    let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let total = starts.len();
    if total <= max {
        return (text.to_string(), ranges.to_vec());
    }
    let first = ranges.first().map_or(0, |r| r.start);
    let at = starts.partition_point(|b| *b < first);
    let to = (at.saturating_sub(max / 3) + max).min(total);
    let from = to.saturating_sub(max);
    let byte = |c: usize| starts.get(c).copied().unwrap_or(text.len());
    let (lo, hi) = (byte(from), byte(to));
    let mut out = String::with_capacity(hi - lo + 6);
    if from > 0 {
        out.push('…');
    }
    let shift = out.len();
    out.push_str(&text[lo..hi]);
    if to < total {
        out.push('…');
    }
    let moved = (ranges.iter())
        .filter(|r| r.start >= lo && r.end <= hi)
        .map(|r| r.start - lo + shift..r.end - lo + shift)
        .collect();
    (out, moved)
}

/// The rows for `results`, in its order (title matches first, §20).
pub fn rows(results: &Results) -> Vec<Row> {
    let mut out = Vec::new();
    for note in &results.notes {
        let title = if note.title.is_empty() {
            title_of(&note.path)
        } else {
            note.title.clone()
        };
        out.push(Row {
            path: note.path.clone(),
            item: Item::Note {
                title,
                ranges: note.title_ranges.clone(),
                folder: folder_of(&note.path),
            },
        });
        for hit in &note.lines {
            out.push(Row {
                path: note.path.clone(),
                item: Item::Line {
                    line: hit.line,
                    col: hit.ranges.first().map_or(0, |r| r.start as i32),
                    snippet: hit.snippet.clone(),
                    ranges: hit.snippet_ranges.clone(),
                    front: hit.property.is_some(),
                },
            });
        }
        if note.more_lines > 0 {
            out.push(Row {
                path: note.path.clone(),
                item: Item::More {
                    n: note.more_lines,
                    after: note.lines.last().map_or(-1, |h| h.line),
                },
            });
        }
    }
    out
}

/// The row selected in a fresh list (NAV-05): the first note's first line,
/// or the first note when only its title matched.
pub fn first_choice(rows: &[Row]) -> Option<usize> {
    let first = rows.first()?;
    match rows.get(1) {
        Some(r) if r.path == first.path && matches!(r.item, Item::Line { .. }) => Some(1),
        _ => Some(0),
    }
}

/// The row to select after a re-run of the same query: the one with the
/// same key; else that note's first row; else the first choice.
pub fn keep_selection(rows: &[Row], was: Option<&Key>) -> Option<usize> {
    let Some(was) = was else {
        return first_choice(rows);
    };
    if let Some(i) = rows.iter().position(|r| &r.key() == was) {
        return Some(i);
    }
    let path = match was {
        Key::Note(p) | Key::Line(p, _) | Key::More(p) => p,
    };
    rows.iter()
        .position(|r| &r.path == path)
        .or_else(|| first_choice(rows))
}

/// C2's caption, "4 results in 2 notes", each number with its own plural.
pub fn caption(total: usize, notes: usize) -> String {
    let count = |n: usize| n.min(u32::MAX as usize) as u32;
    let results = ngettext_f(
        "{n} result",
        "{n} results",
        count(total),
        &[("n", &total.to_string())],
    );
    ngettext_f(
        "{results} in {n} note",
        "{results} in {n} notes",
        count(notes),
        &[("results", &results), ("n", &notes.to_string())],
    )
}

/// What a row says to a screen reader.
fn spoken(row: &Row) -> String {
    match &row.item {
        Item::Note { title, folder, .. } if folder.is_empty() => title.clone(),
        Item::Note { title, folder, .. } => {
            gettext_f("{title}, {folder}", &[("title", title), ("folder", folder)])
        }
        Item::Line {
            snippet, ranges, ..
        } => shown(snippet, ranges).0,
        Item::More { n, .. } => more_text(*n),
    }
}

fn more_text(n: usize) -> String {
    ngettext_f(
        "{n} more in this note",
        "{n} more in this note",
        n.min(u32::MAX as usize) as u32,
        &[("n", &n.to_string())],
    )
}

/// One row of the list (the typed list's item).
pub struct ResultRow(Row);

pub struct RowWidgets {
    /// The list item: screen readers name the row from its label.
    item: glib::WeakRef<gtk::ListItem>,
    note: gtk::Box,
    title: gtk::Label,
    folder: gtk::Label,
    line: gtk::Label,
    more: gtk::Label,
}

impl RelmListItem for ResultRow {
    type Root = gtk::Box;
    type Widgets = RowWidgets;

    fn setup(item: &gtk::ListItem) -> (gtk::Box, RowWidgets) {
        // The row's own gesture opens it (below): the list's Enter is the
        // page's key controller's, and a double click opens it once.
        item.set_activatable(false);
        view! {
            root = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                add_css_class: "search-row",

                #[name = "note"]
                gtk::Box {
                    set_spacing: 8,

                    gtk::Image {
                        set_icon_name: Some("text-x-generic-symbolic"),
                    },
                    #[name = "title"]
                    gtk::Label {
                        set_xalign: 0.0,
                        set_hexpand: true,
                        set_ellipsize: pango::EllipsizeMode::End,
                        add_css_class: "heading",
                    },
                    #[name = "folder"]
                    gtk::Label {
                        set_xalign: 1.0,
                        set_ellipsize: pango::EllipsizeMode::Start,
                        set_max_width_chars: 14,
                        add_css_class: "dim-label",
                        add_css_class: "search-folder",
                    },
                },
                #[name = "line"]
                gtk::Label {
                    set_xalign: 0.0,
                    set_margin_start: INDENT,
                    set_wrap: true,
                    set_wrap_mode: pango::WrapMode::WordChar,
                    set_max_width_chars: 10,
                    add_css_class: "search-snippet",
                },
                #[name = "more"]
                gtk::Label {
                    set_xalign: 0.0,
                    set_margin_start: INDENT,
                    add_css_class: "dim-label",
                    add_css_class: "search-more",
                },
            }
        }
        // A plain click opens the row; Ctrl+click and a middle click open
        // it in a new window, as backlinks and the tree do (WIN-01). A
        // modifier click is claimed at the press, so the list doesn't
        // toggle its selection. The page's `search.open` actions do it.
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let weak = item.downgrade();
        click.connect_pressed(move |g, _, _, _| {
            let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
            let middle = g.current_button() == gdk::BUTTON_MIDDLE;
            if !(middle || mods == gdk::ModifierType::CONTROL_MASK) {
                return;
            }
            g.set_state(gtk::EventSequenceState::Claimed);
            if let (Some(item), Some(w)) = (weak.upgrade(), g.widget()) {
                w.activate_action("search.open-new", Some(&item.position().to_variant()))
                    .ok();
            }
        });
        let weak = item.downgrade();
        click.connect_released(move |g, n_press, _, _| {
            let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
            if n_press != 1 || g.current_button() != gdk::BUTTON_PRIMARY || !mods.is_empty() {
                return;
            }
            if let (Some(item), Some(w)) = (weak.upgrade(), g.widget()) {
                w.activate_action("search.open", Some(&item.position().to_variant()))
                    .ok();
            }
        });
        root.add_controller(click);
        let widgets = RowWidgets {
            item: item.downgrade(),
            note,
            title,
            folder,
            line,
            more,
        };
        (root, widgets)
    }

    fn bind(&mut self, w: &mut RowWidgets, root: &mut gtk::Box) {
        let row = &self.0;
        let hit = palette::current().hit_bg;
        // The row's padding is its kind's (`style.css`, C2's spacing).
        for (class, on) in [
            ("note", matches!(row.item, Item::Note { .. })),
            ("line", matches!(row.item, Item::Line { .. })),
            ("more", matches!(row.item, Item::More { .. })),
        ] {
            if on {
                root.add_css_class(class);
            } else {
                root.remove_css_class(class);
            }
        }
        w.note.set_visible(matches!(row.item, Item::Note { .. }));
        w.line.set_visible(matches!(row.item, Item::Line { .. }));
        w.more.set_visible(matches!(row.item, Item::More { .. }));
        match &row.item {
            Item::Note {
                title,
                ranges,
                folder,
            } => {
                let (shown, chips) = chipped_all(title, ranges);
                w.title.set_label(&shown);
                w.title
                    .set_attributes(Some(&snippet_attrs(shown.len(), &chips, hit, false)));
                w.folder.set_label(folder);
                w.folder.set_visible(!folder.is_empty());
            }
            Item::Line {
                snippet, ranges, ..
            } => {
                let (text, ranges) = shown(snippet, ranges);
                let (shown, chips) = chipped_all(&text, &ranges);
                w.line.set_label(&shown);
                w.line
                    .set_attributes(Some(&snippet_attrs(shown.len(), &chips, hit, true)));
                if let Some(item) = w.item.upgrade() {
                    item.set_accessible_label(&text);
                }
            }
            Item::More { n, .. } => w.more.set_label(&more_text(*n)),
        }
        // A line row's label is set above, from the text it shows.
        if !matches!(row.item, Item::Line { .. })
            && let Some(item) = w.item.upgrade()
        {
            item.set_accessible_label(&spoken(row));
        }
    }
}

/// Which page of the search shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// No query: nothing.
    Empty,
    /// The vault's text isn't read yet (VLT-07).
    Indexing,
    Results,
    /// C4.
    NoResults,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Page::Empty => "empty",
            Page::Indexing => "indexing",
            Page::Results => "results",
            Page::NoResults => "none",
        }
    }
}

/// The window opens `path` at `to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub path: PathBuf,
    pub to: Goto,
    pub new_window: bool,
}

#[derive(Debug)]
pub enum SearchMsg {
    /// The entry's text changed (after its delay).
    Changed,
    /// Enter (or Shift+Enter: a new window) in the entry.
    Activate(bool),
    /// The answer for `query`.
    Found {
        query: String,
        results: Arc<Results>,
    },
    /// The vault's text isn't read yet; the answer for `query` follows.
    Indexing(String),
    /// Open row `pos` (a click, Enter in the list), in a new window or not.
    OpenRow(u32, bool),
    /// Enter or Shift+Enter in the list: the selected row.
    OpenSelected(bool),
    /// Down in the entry: into the list.
    IntoList,
    /// Up on the list's first row: back to the entry.
    ToEntry,
    /// The search opened, or Ctrl+Shift+F again: the entry takes focus,
    /// its text selected.
    Focus,
    /// The search closed: no text, no results.
    Clear,
    /// Search for this (the leak probe).
    SetText(String),
    /// The dark style or the accent changed: draw the rows again.
    Restyle,
}

#[derive(Debug)]
pub enum SearchOut {
    /// Search for this (empty: nothing).
    Query(String),
    Open(Open),
    /// Esc: close the search.
    Close,
}

pub struct SearchView {
    entry: gtk::SearchEntry,
    list: TypedListView<ResultRow, gtk::SingleSelection>,
    /// What the list shows.
    rows: Vec<Row>,
    page: Page,
    /// The query the list's rows answer.
    shown: String,
    /// The query last told to the window.
    asked: String,
    caption: String,
    no_results: String,
    /// Enter came before the answer for the entry's text: open the
    /// selected row when it arrives (in a new window or not).
    pending: Option<bool>,
    style_ids: Vec<glib::SignalHandlerId>,
}

impl SearchView {
    /// The text as asked: the entry's, or empty if it has no terms.
    fn query(&self) -> String {
        let text = self.entry.text().to_string();
        if Query::parse(&text).is_empty() {
            String::new()
        } else {
            text
        }
    }

    fn ask(&mut self, sender: &ComponentSender<Self>) {
        let q = self.query();
        if q == self.asked {
            return;
        }
        self.asked = q.clone();
        // An Enter made for the text before this one is dropped: it chose
        // a row of an answer that will never show.
        self.pending = None;
        if q.is_empty() {
            self.show_rows(Vec::new(), None);
            self.page = Page::Empty;
            self.shown.clear();
            self.pending = None;
        }
        sender.output(SearchOut::Query(q)).ok();
    }

    fn selected(&self) -> Option<u32> {
        let s = self.list.selection_model.selected();
        (s != gtk::INVALID_LIST_POSITION).then_some(s)
    }

    /// Whether keyboard focus is in the list.
    fn list_focused(&self) -> bool {
        (self.list.view.state_flags()).contains(gtk::StateFlags::FOCUS_WITHIN)
    }

    /// Put `rows` in the list and select `select`.
    fn show_rows(&mut self, rows: Vec<Row>, select: Option<usize>) {
        self.list.clear();
        self.list
            .extend_from_iter(rows.iter().cloned().map(ResultRow));
        self.rows = rows;
        let at = select.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
        self.list.selection_model.set_selected(at);
    }

    /// The selected row in view: a fresh list from its top (the first
    /// note's title shows above its selected line), a kept selection where
    /// it is.
    /// `focus`: the list had keyboard focus, which goes back to the
    /// selected row (the rebuild destroyed the focused row widget).
    fn reveal(&self, fresh: bool, focus: bool) {
        let flags = if focus {
            gtk::ListScrollFlags::FOCUS
        } else {
            gtk::ListScrollFlags::NONE
        };
        match self.selected() {
            Some(i) if !fresh => self.list.view.scroll_to(i, flags, None),
            _ if !self.rows.is_empty() => self.list.view.scroll_to(0, flags, None),
            _ => {}
        }
    }

    fn found(&mut self, query: String, results: &Results, sender: &ComponentSender<Self>) {
        // An answer for a query the entry no longer has is dropped (the
        // window drops older generations; this is the entry's own text).
        if query != self.asked {
            return;
        }
        let t0 = std::time::Instant::now();
        let rows = rows(results);
        let again = query == self.shown && self.page == Page::Results;
        // A re-run with the same rows (an unrelated note was saved): the
        // list, its selection, focus and scroll stay as they are.
        if again && rows == self.rows {
            self.caption = caption(results.total, results.notes.len());
            if let Some(new_window) = self.pending.take() {
                self.open_selected(new_window, sender);
            }
            return;
        }
        let select = if again {
            let was = self
                .selected()
                .and_then(|i| self.rows.get(i as usize))
                .map(Row::key);
            keep_selection(&rows, was.as_ref())
        } else {
            first_choice(&rows)
        };
        self.caption = caption(results.total, results.notes.len());
        self.no_results = gettext_f("No notes contain “{query}”.", &[("query", query.trim())]);
        self.page = if rows.is_empty() {
            Page::NoResults
        } else {
            Page::Results
        };
        self.shown = query;
        let count = rows.len();
        let built = t0.elapsed();
        let focus = self.list_focused();
        self.show_rows(rows, select);
        self.reveal(!again, focus);
        if crate::app::vault::trace_index() {
            eprintln!(
                "burrow: search: {count} rows shown in {:.1} ms ({:.1} ms making them)",
                t0.elapsed().as_secs_f64() * 1000.0,
                built.as_secs_f64() * 1000.0
            );
        }
        if let Some(new_window) = self.pending.take() {
            self.open_selected(new_window, sender);
        }
    }

    fn open(&self, pos: u32, new_window: bool, sender: &ComponentSender<Self>) {
        let Some(row) = self.rows.get(pos as usize) else {
            return;
        };
        sender
            .output(SearchOut::Open(Open {
                path: row.path.clone(),
                to: row.target(),
                new_window,
            }))
            .ok();
    }

    fn open_selected(&self, new_window: bool, sender: &ComponentSender<Self>) {
        if let Some(pos) = self.selected() {
            self.open(pos, new_window, sender);
        }
    }
}

#[relm4::component(pub)]
impl Component for SearchView {
    type Init = ();
    type Input = SearchMsg;
    type Output = SearchOut;
    type CommandOutput = ();

    view! {
        #[root]
        gtk::Box {
            set_orientation: gtk::Orientation::Vertical,
            add_css_class: "search-page",

            // Esc anywhere on the page closes the search (NAV-05); the
            // capture phase sees it before the entry does.
            add_controller = gtk::EventControllerKey {
                set_propagation_phase: gtk::PropagationPhase::Capture,
                connect_key_pressed[sender] => move |_, key, _, mods| {
                    if key == gdk::Key::Escape && mods.is_empty() {
                        sender.output(SearchOut::Close).ok();
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                },
            },

            #[local_ref]
            entry -> gtk::SearchEntry {
                set_search_delay: DEBOUNCE_MS,
                set_placeholder_text: Some(&gettext("Search notes")),
                update_property: &[gtk::accessible::Property::Label(&gettext("Search notes"))],
                add_css_class: "search-entry",
                connect_search_changed[sender] => move |_| {
                    sender.input_sender().send(SearchMsg::Changed).ok();
                },
                connect_activate[sender] => move |_| {
                    sender.input_sender().send(SearchMsg::Activate(false)).ok();
                },
                add_controller = gtk::EventControllerKey {
                    set_propagation_phase: gtk::PropagationPhase::Capture,
                    connect_key_pressed[sender] => move |_, key, _, mods| {
                        let enter = matches!(
                            key,
                            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                        );
                        if enter && mods == gdk::ModifierType::SHIFT_MASK {
                            sender.input_sender().send(SearchMsg::Activate(true)).ok();
                            return glib::Propagation::Stop;
                        }
                        if matches!(key, gdk::Key::Down | gdk::Key::KP_Down) && mods.is_empty() {
                            sender.input_sender().send(SearchMsg::IntoList).ok();
                            return glib::Propagation::Stop;
                        }
                        glib::Propagation::Proceed
                    },
                },
            },

            gtk::Stack {
                set_vexpand: true,
                set_hhomogeneous: false,
                set_vhomogeneous: false,

                add_named[Some(Page::Empty.name())] = &gtk::Box {},

                // VLT-07: the vault's text is still being read.
                add_named[Some(Page::Indexing.name())] = &gtk::Box {
                    set_spacing: 10,
                    set_valign: gtk::Align::Start,
                    add_css_class: "search-indexing",

                    adw::Spinner {},
                    gtk::Label {
                        set_xalign: 0.0,
                        set_label: &gettext("Indexing the vault…"),
                        add_css_class: "dim-label",
                    },
                },

                add_named[Some(Page::Results.name())] = &gtk::Box {
                    set_orientation: gtk::Orientation::Vertical,

                    gtk::Label {
                        #[watch]
                        set_label: &model.caption,
                        set_xalign: 0.0,
                        add_css_class: "caption",
                        add_css_class: "dim-label",
                        add_css_class: "search-caption",
                    },
                    gtk::ScrolledWindow {
                        set_vexpand: true,
                        set_hscrollbar_policy: gtk::PolicyType::Never,

                        #[local_ref]
                        list_view -> gtk::ListView {
                            add_css_class: "navigation-sidebar",
                            add_css_class: "search-results",
                            update_property: &[gtk::accessible::Property::Label(&gettext("Search results"))],
                            // Enter and Shift+Enter open the selected row
                            // (the rows aren't activatable: their own
                            // gesture opens them); Up on the first row goes
                            // back to the entry.
                            add_controller = gtk::EventControllerKey {
                                set_propagation_phase: gtk::PropagationPhase::Capture,
                                connect_key_pressed[sender, selection] => move |_, key, _, mods| {
                                    let enter = matches!(
                                        key,
                                        gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                                    );
                                    if enter && (mods.is_empty() || mods == gdk::ModifierType::SHIFT_MASK) {
                                        sender.input_sender().send(SearchMsg::OpenSelected(!mods.is_empty())).ok();
                                        return glib::Propagation::Stop;
                                    }
                                    let up = matches!(key, gdk::Key::Up | gdk::Key::KP_Up);
                                    if up && mods.is_empty() && selection.selected() == 0 {
                                        sender.input_sender().send(SearchMsg::ToEntry).ok();
                                        return glib::Propagation::Stop;
                                    }
                                    glib::Propagation::Proceed
                                },
                            },
                        },
                    },
                },

                // C4.
                add_named[Some(Page::NoResults.name())] = &adw::StatusPage {
                    set_icon_name: Some("system-search-symbolic"),
                    set_title: &gettext("No Results"),
                    #[watch]
                    set_description: Some(&model.no_results),
                    add_css_class: "compact",
                    set_valign: gtk::Align::Start,
                },

                #[watch]
                set_visible_child_name: model.page.name(),
            },
        }
    }

    fn init(_: (), root: Self::Root, sender: ComponentSender<Self>) -> ComponentParts<Self> {
        let list = TypedListView::<ResultRow, gtk::SingleSelection>::new();
        // A fresh list selects its first row itself; `found` chooses.
        list.selection_model.set_autoselect(false);
        list.selection_model.set_can_unselect(true);
        let selection = list.selection_model.clone();
        let entry = gtk::SearchEntry::new();
        let list_view = list.view.clone();
        let mut model = SearchView {
            entry: entry.clone(),
            list,
            rows: Vec::new(),
            page: Page::Empty,
            shown: String::new(),
            asked: String::new(),
            caption: String::new(),
            no_results: String::new(),
            pending: None,
            style_ids: Vec::new(),
        };
        // The rows' clicks (`ResultRow::setup`) come back through these.
        let actions = gio::SimpleActionGroup::new();
        for (name, new_window) in [("open", false), ("open-new", true)] {
            let act = gio::SimpleAction::new(name, Some(glib::VariantTy::UINT32));
            let s = sender.input_sender().clone();
            act.connect_activate(move |_, p| {
                if let Some(pos) = p.and_then(|p| p.get::<u32>()) {
                    s.send(SearchMsg::OpenRow(pos, new_window)).ok();
                }
            });
            actions.add_action(&act);
        }
        root.insert_action_group("search", Some(&actions));
        // THEME-01: the highlight's colours are read when a row is bound.
        let sm = adw::StyleManager::default();
        for prop in ["dark", "accent-color"] {
            let s = sender.input_sender().clone();
            model
                .style_ids
                .push(sm.connect_notify_local(Some(prop), move |_, _| {
                    s.send(SearchMsg::Restyle).ok();
                }));
        }
        let widgets = view_output!();
        // Typing while the list has focus goes on in the entry.
        model.entry.set_key_capture_widget(Some(&root));
        ComponentParts { model, widgets }
    }

    fn shutdown(&mut self, _: &mut Self::Widgets, _: relm4::Sender<Self::Output>) {
        let sm = adw::StyleManager::default();
        for id in self.style_ids.drain(..) {
            sm.disconnect(id);
        }
    }

    fn update(&mut self, msg: SearchMsg, sender: ComponentSender<Self>, _: &Self::Root) {
        match msg {
            SearchMsg::Changed => self.ask(&sender),
            SearchMsg::Activate(new_window) => {
                // The entry's text may be newer than the rows (Enter inside
                // the delay): ask now, and open when the answer comes.
                self.ask(&sender);
                if self.asked.is_empty() {
                    return;
                }
                if self.shown == self.asked && self.page != Page::Indexing {
                    self.open_selected(new_window, &sender);
                } else {
                    self.pending = Some(new_window);
                }
            }
            SearchMsg::Found { query, results } => self.found(query, &results, &sender),
            SearchMsg::Indexing(query) => {
                // A re-run while results show keeps them until the answer.
                if query == self.asked && !(query == self.shown && self.page == Page::Results) {
                    self.page = Page::Indexing;
                }
            }
            SearchMsg::OpenRow(pos, new_window) => self.open(pos, new_window, &sender),
            SearchMsg::OpenSelected(new_window) => self.open_selected(new_window, &sender),
            SearchMsg::IntoList => {
                if self.page == Page::Results {
                    let at = self.selected().unwrap_or(0);
                    // `scroll_to`'s FOCUS moves focus within the list only:
                    // the list takes it first.
                    self.list.view.grab_focus();
                    self.list.view.scroll_to(
                        at,
                        gtk::ListScrollFlags::FOCUS | gtk::ListScrollFlags::SELECT,
                        None,
                    );
                }
            }
            SearchMsg::ToEntry => {
                self.entry.grab_focus();
                self.entry.set_position(-1);
            }
            SearchMsg::Focus => {
                self.entry.grab_focus();
                self.entry.select_region(0, -1);
            }
            SearchMsg::Clear => {
                self.entry.set_text("");
                self.asked.clear();
                self.shown.clear();
                self.pending = None;
                self.show_rows(Vec::new(), None);
                self.page = Page::Empty;
            }
            SearchMsg::SetText(text) => {
                self.entry.set_text(&text);
                self.ask(&sender);
            }
            SearchMsg::Restyle => {
                // The rows bind again with the new colours; the selection,
                // and focus if the list had it, come back into view.
                let select = self.selected().map(|i| i as usize);
                let focus = self.list_focused();
                let rows = std::mem::take(&mut self.rows);
                self.show_rows(rows, select);
                self.reveal(false, focus);
            }
        }
    }
}

#[cfg(test)]
// One match per line reads best as `vec![a..b]`.
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;
    use burrow_core::search::{LineHit, NoteResult};

    fn hit(line: i32, at: usize, text: &str) -> LineHit {
        LineHit {
            line,
            ranges: vec![at..at + 3],
            snippet: text.to_string(),
            snippet_ranges: vec![0..3],
            property: None,
        }
    }

    fn note(path: &str, lines: Vec<LineHit>, more: usize) -> NoteResult {
        NoteResult {
            path: PathBuf::from(path),
            title: title_of(Path::new(path)),
            title_ranges: Vec::new(),
            matches: lines.len() + more,
            lines,
            more_lines: more,
        }
    }

    fn results() -> Results {
        let mut fm = hit(1, 8, "res");
        fm.property = Some("status".into());
        Results {
            total: 9,
            notes: vec![
                NoteResult {
                    title_ranges: vec![0..6],
                    ..note("Restic.md", Vec::new(), 0)
                },
                note(
                    "Homelab/Home server.md",
                    vec![
                        fm,
                        hit(4, 2, "res"),
                        hit(5, 0, "res"),
                        hit(9, 0, "res"),
                        hit(12, 0, "res"),
                    ],
                    2,
                ),
            ],
        }
    }

    #[test]
    fn a_note_is_its_title_then_its_lines_then_how_many_more() {
        let r = rows(&results());
        let keys: Vec<Key> = r.iter().map(Row::key).collect();
        let home = PathBuf::from("Homelab/Home server.md");
        assert_eq!(
            keys,
            [
                Key::Note("Restic.md".into()),
                Key::Note(home.clone()),
                Key::Line(home.clone(), 1),
                Key::Line(home.clone(), 4),
                Key::Line(home.clone(), 5),
                Key::Line(home.clone(), 9),
                Key::Line(home.clone(), 12),
                Key::More(home.clone()),
            ]
        );
        assert_eq!(
            r[0].item,
            Item::Note {
                title: "Restic".into(),
                ranges: vec![0..6],
                folder: String::new(),
            }
        );
        assert!(matches!(&r[1].item, Item::Note { folder, .. } if folder == "Homelab"));
        assert_eq!(r[7].item, Item::More { n: 2, after: 12 });
    }

    #[test]
    fn each_row_opens_where_its_match_is() {
        let r = rows(&results());
        // A title: the top. A front-matter value: the block (§20).
        assert_eq!(r[0].target(), Goto::Top);
        assert_eq!(r[1].target(), Goto::Top);
        assert_eq!(r[2].target(), Goto::Front(Pos::new(1, 8)));
        assert_eq!(r[3].target(), Goto::Pos(Pos::new(4, 2)));
        // "{n} more": the first match after the last listed line.
        assert_eq!(r[7].target(), Goto::After(12));
    }

    #[test]
    fn the_first_line_is_chosen_or_a_title_only_note() {
        let r = rows(&results());
        // The first note matched only its title.
        assert_eq!(first_choice(&r), Some(0));
        // Without it, the first note's first line.
        assert_eq!(first_choice(&r[1..]), Some(1));
        assert_eq!(first_choice(&[]), None);
    }

    #[test]
    fn a_re_run_keeps_the_selected_row_by_note_and_line() {
        let before = rows(&results());
        let was = before[4].key();
        // A note added in front, and a line gone, in the next answer.
        let mut next = results();
        next.notes
            .insert(0, note("A.md", vec![hit(0, 0, "res")], 0));
        next.notes[2].lines.remove(1);
        let after = rows(&next);
        let at = keep_selection(&after, Some(&was)).unwrap();
        assert_eq!(after[at].key(), was);
        // The line went: the same note's first row.
        let gone = before[3].key();
        let at = keep_selection(&after, Some(&gone)).unwrap();
        assert_eq!(after[at].key(), Key::Note("Homelab/Home server.md".into()));
        // The note went: the first choice.
        let at = keep_selection(&rows(&next), Some(&Key::Note("Gone.md".into())));
        assert_eq!(at, first_choice(&after));
        assert_eq!(keep_selection(&after, None), first_choice(&after));
    }

    #[test]
    fn snippets_show_without_markdown_markers() {
        let p = |t: &str, r: Vec<Range<usize>>| {
            let (s, r) = plain(t, &r);
            let hits: Vec<String> = r.iter().map(|r| s[r.clone()].to_string()).collect();
            (s, hits)
        };
        // C2: a task, its bold, and the tag kept.
        assert_eq!(
            p("- [ ] Configure **restic** backups #todo", vec![18..24]),
            (
                "Configure restic backups #todo".into(),
                vec!["restic".into()]
            )
        );
        assert_eq!(p("## Backups", vec![3..10]).0, "Backups");
        assert_eq!(p("12. restic init", vec![4..10]).1, ["restic"]);
        assert_eq!(p("> quoted `code` here", vec![]).0, "quoted code here");
        // Links show their text.
        assert_eq!(
            p("for [[Home server setup]] and [[NAS|the box]]", vec![]).0,
            "for Home server setup and the box"
        );
        assert_eq!(
            p("see [the docs](https://x.y/restic) now", vec![5..13]),
            ("see the docs now".into(), vec!["the docs".into()])
        );
        // A marker inside a match stays, and so does a lone or spaced one.
        assert_eq!(p("a **b** c", vec![2..5]).1, ["**b"]);
        assert_eq!(p("x == y and 2 * 3", vec![]).0, "x == y and 2 * 3");
        assert_eq!(p("snake_case_name", vec![]).0, "snake_case_name");
        // A bracket that isn't a link's stays.
        assert_eq!(
            p("see [x] and [docs](u) now", vec![]).0,
            "see [x] and docs now"
        );
        // Multibyte text around markers.
        assert_eq!(
            p("é **ünï** ü", vec![5..10]),
            ("é ünï ü".into(), vec!["ünï".into()])
        );
    }

    #[test]
    fn a_long_snippet_is_cut_around_its_first_match() {
        let text = format!("{}restic and restic{}", "a ".repeat(100), " b".repeat(100));
        let at = text.find("restic").unwrap();
        let (s, r) = shorten(&text, &[at..at + 6, at + 11..at + 17], 40);
        assert!(s.starts_with('…') && s.ends_with('…'), "{s}");
        assert_eq!(s.chars().count(), 42);
        let shown: Vec<&str> = r.iter().map(|r| &s[r.clone()]).collect();
        assert_eq!(shown, ["restic", "restic"]);
        // A match the cut leaves out is dropped; a short line is left alone.
        let (_, r) = shorten(&text, &[at..at + 6, text.len() - 2..text.len()], 40);
        assert_eq!(r.len(), 1);
        assert_eq!(
            shorten("short", &[0..2], 40),
            ("short".to_string(), vec![0..2])
        );
    }

    #[test]
    fn the_caption_counts_results_and_notes_each_in_its_plural() {
        assert_eq!(caption(4, 2), "4 results in 2 notes");
        assert_eq!(caption(1, 1), "1 result in 1 note");
        assert_eq!(caption(3, 1), "3 results in 1 note");
        assert_eq!(caption(198_157, 4970), "198157 results in 4970 notes");
    }

    #[test]
    fn rows_are_spoken_with_their_note() {
        let r = rows(&results());
        assert_eq!(spoken(&r[0]), "Restic");
        assert_eq!(spoken(&r[1]), "Home server, Homelab");
        assert_eq!(spoken(&r[3]), "res");
        assert_eq!(spoken(&r[7]), "2 more in this note");
    }
}
```

```diff
diff --git a/crates/burrow/src/app/mod.rs b/crates/burrow/src/app/mod.rs
index b9840b4..a0b5674 100644
--- a/crates/burrow/src/app/mod.rs
+++ b/crates/burrow/src/app/mod.rs
@@ -11,6 +11,7 @@ pub mod move_dialog;
 pub mod probe;
 pub mod quick_switcher;
 pub mod search_service;
+pub mod search_view;
 pub mod sidebar;
 pub mod suggest;
 pub mod switcher;
```

Run `cargo test -p burrow search_view`. Expected: 8 passed (`a_note_is_its_title_then_its_lines_then_how_many_more`, `each_row_opens_where_its_match_is`, `the_first_line_is_chosen_or_a_title_only_note`, `a_re_run_keeps_the_selected_row_by_note_and_line`, `snippets_show_without_markdown_markers`, `a_long_snippet_is_cut_around_its_first_match`, `the_caption_counts_results_and_notes_each_in_its_plural`, `rows_are_spoken_with_their_note`).

- [x] **Step 7: The window: toggle, stack, Ctrl+Shift+F, answers, re-runs, opening results**

Apply:

```diff
diff --git a/crates/burrow/src/app/app.rs b/crates/burrow/src/app/app.rs
index f321076..07aef7f 100644
--- a/crates/burrow/src/app/app.rs
+++ b/crates/burrow/src/app/app.rs
@@ -274,6 +274,7 @@ pub fn run() -> gtk::glib::ExitCode {
             ("win.new-window", &["<Control><Shift>n"]),
             ("win.new-note", &["<Control>n"]),
             ("win.quick-switcher", &["<Control>o"]),
+            ("win.search", &["<Control><Shift>f"]),
             ("win.show-syntax", &["<Control>m"]),
             ("win.backlinks", &["<Control><Shift>b"]),
             ("win.toggle-sidebar", &["F9"]),
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index ebed5c4..c8b757f 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -15,6 +15,8 @@ use super::folder_popover;
 use super::follow::{self, Plan};
 use super::move_dialog;
 use super::quick_switcher::{self, Choice, QuickSwitcher};
+use super::search_service::Found;
+use super::search_view::{self, SearchMsg, SearchOut, SearchView};
 use super::sidebar::{Sidebar, SidebarEvent, can_drop};
 use super::suggest;
 use super::switcher::{Switcher, SwitcherInit};
@@ -30,6 +32,7 @@ use crate::note_header::TitleEvent;
 use burrow_core::history::{History, Step};
 use burrow_core::index::Index;
 use burrow_core::markdown::Pos;
+use burrow_core::search::Query;
 use burrow_core::title;
 use burrow_core::trash::count_files;
 use burrow_core::vault::state::{NewNotesIn, WindowState};
@@ -209,7 +212,40 @@ pub enum WinMsg {
     IndexChanged(std::sync::Arc<[PathBuf]>),
     /// NAV-05, NAV-06: the answer to this window's `Vault::search` or
     /// `Vault::tagged` (only the newest it asked of each kind arrives).
-    Found(crate::app::search_service::Found),
+    Found(Found),
+    /// NAV-05: Ctrl+Shift+F (`win.search`): the search page, its entry
+    /// focused.
+    Search,
+    /// NAV-05: the header's search toggle was pressed (on or off).
+    SearchToggled(bool),
+    /// What the search page asks for.
+    SearchEvent(SearchOut),
+    /// Open the search with this text (the leak probe).
+    SearchFor(String),
+    /// NAV-05: a search result was chosen: open the note there.
+    OpenResult(search_view::Open),
+    /// NAV-05: another window chose a result in the note this window shows
+    /// (or opened it here, in a new window): go there and show `query`'s
+    /// matches until the note is edited or replaced, or `from`'s search
+    /// (that window, at that search generation) closes or changes.
+    Reveal {
+        to: Goto,
+        query: Option<String>,
+        from: (WinId, u64),
+    },
+    /// NAV-05: window `from`'s search closed or changed: matches it put
+    /// here at a generation before `before` go.
+    ForgetReveal {
+        from: WinId,
+        before: u64,
+    },
+}
+
+/// NAV-05: whether matches another window put here (`by`: that window and
+/// its search generation then) go when window `from` says its searches
+/// before generation `before` are over.
+fn reveal_forgotten(by: Option<(WinId, u64)>, from: WinId, before: u64) -> bool {
+    by.is_some_and(|(win, generation)| win == from && generation < before)
 }
 
 pub struct NoteWindow {
@@ -262,6 +298,25 @@ pub struct NoteWindow {
     /// NAV-04: the quick switcher while it is open (its handlers hold it
     /// weakly), to refresh when the index changes.
     quick: Option<Rc<QuickSwitcher>>,
+    /// NAV-05: the sidebar's search page.
+    search: Controller<SearchView>,
+    /// The search page shows in place of the tree.
+    searching: bool,
+    /// The last question generation this window used, for searches and tag
+    /// lookups alike (`next_generation`), so `Found::Indexing` names one
+    /// question.
+    generation: u64,
+    /// The generation of the newest search asked, and its query (empty: no
+    /// search). Answers for any other generation are dropped.
+    search_gen: u64,
+    search_query: String,
+    /// NAV-05: the windows this window's search put matches in (a result
+    /// opened there): told to forget them when the search closes or its
+    /// query changes.
+    revealed: std::collections::BTreeSet<WinId>,
+    /// The window (and its search generation) whose search put the shown
+    /// note's matches here, if another's did.
+    revealed_by: Option<(WinId, u64)>,
 }
 
 /// Focus to give once the widgets have caught up with the model.
@@ -473,9 +528,31 @@ impl Component for NoteWindow {
                                     set_action_name: Some("win.new-note"),
                                     set_focus_on_click: false,
                                 },
+                                // NAV-05: between the vault switcher and New
+                                // Note (C1 to C4), on while the search shows.
+                                pack_end = &gtk::ToggleButton {
+                                    set_icon_name: "system-search-symbolic",
+                                    set_tooltip_text: Some(&gettext("Search")),
+                                    update_property: &[gtk::accessible::Property::Label(&gettext("Search"))],
+                                    set_focus_on_click: false,
+                                    #[watch]
+                                    #[block_signal(search_toggled)]
+                                    set_active: model.searching,
+                                    connect_toggled[sender] => move |b| {
+                                        sender.input_sender().send(WinMsg::SearchToggled(b.is_active())).ok();
+                                    } @search_toggled,
+                                },
                                 set_title_widget: Some(model.switcher.widget()),
                             },
-                            set_content: Some(model.sidebar.widget()),
+                            // The tree, or the search page in its place
+                            // (NAV-05); the tree keeps its state meanwhile.
+                            #[wrap(Some)]
+                            set_content = &gtk::Stack {
+                                add_named[Some("tree")] = &model.sidebar.widget().clone() {},
+                                add_named[Some("search")] = &model.search.widget().clone() {},
+                                #[watch]
+                                set_visible_child_name: if model.searching { "search" } else { "tree" },
+                            },
                         },
                     },
 
@@ -656,6 +733,9 @@ impl Component for NoteWindow {
         // Ctrl+O (NAV-04, §14): an application accelerator; GtkTextView
         // has no Ctrl+O binding (§6.1 G16).
         action("quick-switcher", || WinMsg::QuickSwitcher);
+        // Ctrl+Shift+F (NAV-05, §14): an application accelerator; no widget
+        // in the window binds the key (§6.1 G16).
+        action("search", || WinMsg::Search);
         action("retry-save", || WinMsg::RetrySave);
         // On while a note shows.
         let rename = action("rename-note", || WinMsg::RenameNote);
@@ -755,6 +835,9 @@ impl Component for NoteWindow {
         let backlinks = backlinks::Backlinks::builder()
             .launch(init.vault.clone())
             .forward(sender.input_sender(), WinMsg::OpenBacklink);
+        let search = SearchView::builder()
+            .launch(())
+            .forward(sender.input_sender(), WinMsg::SearchEvent);
         let toasts = adw::ToastOverlay::new();
         let mut model = NoteWindow {
             id: init.id,
@@ -783,6 +866,13 @@ impl Component for NoteWindow {
             progress_toast: None,
             backlinks,
             quick: None,
+            search,
+            searching: false,
+            generation: 0,
+            search_gen: 0,
+            search_query: String::new(),
+            revealed: Default::default(),
+            revealed_by: None,
         };
         let mut widgets = view_output!();
         match init.note {
@@ -890,6 +980,11 @@ impl Component for NoteWindow {
             // VLT-07, LINK-05: links resolve against something else now.
             WinMsg::IndexReady | WinMsg::CatalogChanged(_) => {
                 let ready = matches!(msg, WinMsg::IndexReady);
+                // NAV-05: the search runs again on the finished index (a
+                // rescan's refill names no paths, Task 3's review).
+                if ready {
+                    self.rerun_search();
+                }
                 if let Some(p) = self.shown.borrow().as_ref() {
                     p.links_changed();
                 }
@@ -912,9 +1007,42 @@ impl Component for NoteWindow {
                     .sender()
                     .send(backlinks::Msg::Changed(paths))
                     .ok();
+                // NAV-05: what the notes say changed: ask again.
+                self.rerun_search();
+            }
+            WinMsg::Found(found) => self.found(found),
+            WinMsg::Search => self.open_search(root),
+            WinMsg::SearchToggled(true) => self.open_search(root),
+            WinMsg::SearchToggled(false) => self.close_search(),
+            WinMsg::SearchEvent(SearchOut::Query(q)) => self.ask_search(q),
+            WinMsg::SearchEvent(SearchOut::Open(o)) | WinMsg::OpenResult(o) => {
+                self.open_result(o, &sender);
+            }
+            WinMsg::SearchEvent(SearchOut::Close) => self.close_search(),
+            WinMsg::SearchFor(text) => {
+                self.open_search(root);
+                self.search.sender().send(SearchMsg::SetText(text)).ok();
+            }
+            WinMsg::Reveal { to, query, from } => {
+                if let Some(p) = self.shown.borrow().as_ref() {
+                    if let Some(q) = query {
+                        p.set_search(Some(&Query::parse(&q)));
+                        self.revealed_by = Some(from);
+                    }
+                    p.go_to(to);
+                }
+            }
+            WinMsg::ForgetReveal { from, before } => {
+                if reveal_forgotten(self.revealed_by, from, before) {
+                    self.revealed_by = None;
+                    // This window's own search, if it has one, shows again.
+                    let own = Query::parse(&self.search_query);
+                    let own = (self.searching && !own.is_empty()).then_some(&own);
+                    if let Some(p) = self.shown.borrow().as_ref() {
+                        p.set_search(own);
+                    }
+                }
             }
-            // Tasks 5 and 6 show it (the search page, the tag filter).
-            WinMsg::Found(_) => {}
             WinMsg::ShowBacklinks => {
                 self.backlinks.sender().send(backlinks::Msg::Popup).ok();
             }
@@ -1017,6 +1145,8 @@ impl Component for NoteWindow {
                     return;
                 }
                 self.closed = true;
+                // NAV-05: this window's search closes with it.
+                self.forget_reveals();
                 // NOTE-03: an empty note doesn't outlive its window.
                 let blank = self.blank_current();
                 *self.shown.borrow_mut() = None;
@@ -1066,6 +1196,13 @@ impl NoteWindow {
                 new_window: false,
             }),
             Some(Goto::Heading(h)) => WinMsg::OpenAt(again, Some(h)),
+            Some(to @ (Goto::Top | Goto::Front(_) | Goto::After(_))) => {
+                WinMsg::OpenResult(search_view::Open {
+                    path: again,
+                    to,
+                    new_window: false,
+                })
+            }
             None => WinMsg::OpenAt(again, None),
         }) {
             // The sidebar already moved its selection to the row clicked.
@@ -1082,6 +1219,156 @@ impl NoteWindow {
         false
     }
 
+    /// A new question generation, for a search or a tag lookup (Task 6
+    /// shares it): `Found::Indexing { generation }` names one question.
+    fn next_generation(&mut self) -> u64 {
+        self.generation += 1;
+        self.generation
+    }
+
+    /// NAV-05: Ctrl+Shift+F or the toggle: the search page in place of the
+    /// tree (the sidebar shows if it was hidden), its entry focused. Again
+    /// while it is open: the entry takes focus, its text selected.
+    fn open_search(&mut self, root: &adw::ApplicationWindow) {
+        if !self.sidebar_shown {
+            self.set_sidebar_shown(true, root);
+        }
+        self.searching = true;
+        self.search.sender().send(SearchMsg::Focus).ok();
+    }
+
+    /// NAV-05 Closing: the toggle again, or Esc: the search clears, the
+    /// tree is back, the matches go from the note, and the note takes focus.
+    fn close_search(&mut self) {
+        if !self.searching {
+            return;
+        }
+        self.searching = false;
+        self.search.sender().send(SearchMsg::Clear).ok();
+        // A late answer is for a search that is gone.
+        self.search_gen = self.next_generation();
+        self.search_query.clear();
+        self.forget_reveals();
+        if let Some(p) = self.shown.borrow().as_ref() {
+            p.set_search(None);
+        }
+        if self.page == Page::Note {
+            self.focus = PendingFocus::Body;
+        }
+    }
+
+    /// The search page asks for `q` (empty: no search): a new generation,
+    /// and the note's matches follow the query at once (they are found in
+    /// the pane's own text, `Pane::set_search`).
+    fn ask_search(&mut self, q: String) {
+        self.search_gen = self.next_generation();
+        // Another query: the matches the old one put in other windows go.
+        self.forget_reveals();
+        self.search_query = q;
+        let query = Query::parse(&self.search_query);
+        if let Some(p) = self.shown.borrow().as_ref() {
+            p.set_search((!query.is_empty()).then_some(&query));
+        }
+        if !query.is_empty() {
+            self.vault
+                .search(self.id, self.search_gen, &self.search_query);
+        }
+    }
+
+    /// NAV-05 "until the search closes": every window this search put
+    /// matches in forgets those from before the current generation.
+    fn forget_reveals(&mut self) {
+        for id in std::mem::take(&mut self.revealed) {
+            self.vault.send(
+                id,
+                WinMsg::ForgetReveal {
+                    from: self.id,
+                    before: self.search_gen,
+                },
+            );
+        }
+    }
+
+    /// NAV-05 live updates: the open search asks again (the page keeps its
+    /// selection). The note's matches stay as they are: an edit cleared
+    /// them, and only a new query or an opened result brings them back.
+    fn rerun_search(&mut self) {
+        if self.searching && !self.search_query.is_empty() {
+            self.search_gen = self.next_generation();
+            self.vault
+                .search(self.id, self.search_gen, &self.search_query);
+        }
+    }
+
+    /// An answer from the search service: the newest search's goes to the
+    /// page; anything else is stale (or Task 6's).
+    fn found(&mut self, found: Found) {
+        match found {
+            Found::Search {
+                generation,
+                query,
+                results,
+            } if self.searching && generation == self.search_gen => {
+                self.search
+                    .sender()
+                    .send(SearchMsg::Found { query, results })
+                    .ok();
+            }
+            Found::Indexing { generation } if self.searching && generation == self.search_gen => {
+                self.search
+                    .sender()
+                    .send(SearchMsg::Indexing(self.search_query.clone()))
+                    .ok();
+            }
+            Found::Search { .. } | Found::Indexing { .. } | Found::Tagged { .. } => {}
+        }
+    }
+
+    /// NAV-05: a result was chosen. The note opens here (saving the one
+    /// shown first), or the window that has it comes forward (WIN-01), or a
+    /// new window opens it; it scrolls to the match, and every match of the
+    /// query in it is highlighted. Keyboard focus stays on the search page,
+    /// so the next result is a key away.
+    fn open_result(&mut self, o: search_view::Open, sender: &ComponentSender<Self>) {
+        let search_view::Open {
+            path,
+            to,
+            new_window,
+        } = o;
+        let query = (!self.search_query.is_empty()).then(|| self.search_query.clone());
+        let from = (self.id, self.search_gen);
+        let reveal = |vault: &Vault, id: WinId| {
+            vault.send(
+                id,
+                WinMsg::Reveal {
+                    to: to.clone(),
+                    query: query.clone(),
+                    from,
+                },
+            );
+        };
+        if new_window {
+            let id = self.vault.new_window(Some(path));
+            reveal(&self.vault, id);
+            self.revealed.extend(query.is_some().then_some(id));
+        } else if self.shown_rel().as_ref() == Some(&path) {
+            // Shown here: the matches again (an edit may have cleared them).
+            if let Some(p) = self.shown.borrow().as_ref() {
+                if let Some(q) = &query {
+                    p.set_search(Some(&Query::parse(q)));
+                }
+                p.go_to(to);
+            }
+        } else if let Some(owner) = self.vault.owner_of(&path) {
+            self.vault.present(owner);
+            reveal(&self.vault, owner);
+            self.revealed.extend(query.is_some().then_some(owner));
+        } else if self.open_at(path, Some(to), sender) {
+            // `show` gave the note its matches; focus stays in the list.
+            self.focus = PendingFocus::None;
+        }
+    }
+
     fn toast(&self, title: String) {
         self.toasts
             .add_toast(adw::Toast::builder().title(title).use_markup(false).build());
@@ -2478,6 +2765,13 @@ impl NoteWindow {
         pane.connect_follow(move |f| {
             s4.send(WinMsg::Follow(serial, f)).ok();
         });
+        // NAV-05: matches another window put in the old note went with it.
+        self.revealed_by = None;
+        // NAV-05: while the search is open, the note shown shows its
+        // matches, whichever way it was opened.
+        if self.searching && !self.search_query.is_empty() {
+            pane.set_search(Some(&Query::parse(&self.search_query)));
+        }
         // NOTE-02: a note made from the link autocomplete goes where a new
         // note does. The vault is held weakly: it owns this window.
         let (weak, sidebar) = (self.vault.downgrade(), self.sidebar.clone());
@@ -2604,6 +2898,18 @@ mod tests {
         assert_eq!(stem(Path::new("v1.2 plan.MD")), "v1.2 plan");
     }
 
+    #[test]
+    fn revealed_matches_go_with_the_search_that_put_them() {
+        let (a, b) = (WinId(1), WinId(2));
+        // Put by window 1's search at generation 3; window 1 moved on to 4.
+        assert!(reveal_forgotten(Some((a, 3)), a, 4));
+        // A later search of window 1 put them: they stay.
+        assert!(!reveal_forgotten(Some((a, 4)), a, 4));
+        // Another window's search, or none: they stay.
+        assert!(!reveal_forgotten(Some((b, 3)), a, 4));
+        assert!(!reveal_forgotten(None, a, 4));
+    }
+
     #[test]
     fn home_becomes_a_tilde() {
         let home = Path::new("/home/ben");
```

- [x] **Step 8: Leak probe with highlights**

`BURROW_LEAK_PROBE_QUERY=word` opens the search first; the report names the matches in the shown note.

```diff
diff --git a/crates/burrow/src/app/probe.rs b/crates/burrow/src/app/probe.rs
index 959bc33..8652ef4 100644
--- a/crates/burrow/src/app/probe.rs
+++ b/crates/burrow/src/app/probe.rs
@@ -3,6 +3,8 @@
 //! keeps a weak reference to each pane's editor, buffer, view and header, and
 //! prints whether every pane but the one on show was freed (spike findings
 //! §6: a leaked pane is a whole editor per note switch).
+//! `BURROW_LEAK_PROBE_QUERY=word` opens the search with that query first,
+//! so every pane switched to holds search highlights (NAV-05).
 
 use super::vault::{Vault, WinId};
 use super::window::WinMsg;
@@ -56,6 +58,9 @@ pub fn run(vault: &Vault, switches: u32) {
         return;
     }
     let vault = vault.clone();
+    if let Ok(q) = std::env::var("BURROW_LEAK_PROBE_QUERY") {
+        vault.send(WinId(1), WinMsg::SearchFor(q));
+    }
     let mut i = 0u32;
     glib::timeout_add_local(Duration::from_millis(60), move || {
         if i < switches {
@@ -71,7 +76,8 @@ pub fn run(vault: &Vault, switches: u32) {
             let (old, counts) = alive_in_old_panes();
             let leaked: usize = counts.iter().map(|(_, n)| n).sum();
             eprintln!(
-                "LEAK PROBE: {switches} switches, {old} old panes, alive: {counts:?} -> {}",
+                "LEAK PROBE: {switches} switches, {old} old panes, alive: {counts:?}, search matches in the shown note: {} -> {}",
+                vault.shown_search_hits(WinId(1)),
                 if leaked == 0 { "PASS" } else { "FAIL" }
             );
             vault.close_all();
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index 14e81e1..2996c18 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -651,6 +651,14 @@ impl Vault {
         }
     }
 
+    /// The leak probe: how many search matches window `win`'s note holds
+    /// (NAV-05).
+    pub fn shown_search_hits(&self, win: WinId) -> usize {
+        let slot = self.0.borrow().windows.get(&win).map(|w| w.slot.clone());
+        slot.and_then(|s| s.borrow().as_ref().map(Pane::search_hit_count))
+            .unwrap_or(0)
+    }
+
     /// The window has been destroyed: forget it. Its controller is dropped
     /// from an idle, because this runs inside that component's own `update`.
     pub fn window_closed(&self, win: WinId) {
```

- [x] **Step 9: Style and translations**

```diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index e63475c..f922aa8 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -387,3 +387,45 @@ dialog.quick-switcher box.complete-hints {
 dialog.quick-switcher box.complete-hints label.dim-label {
   font-size: 13px;
 }
+
+/* The sidebar's search page (NAV-05, boards C2 and C4): the entry under the
+   header with the sidebar's 10 px inset, the caption under it, then the
+   results. Rows open through their own gesture (not activatable), so they
+   take the tree's hover and press tints. */
+.search-page entry.search-entry { margin: 2px 10px 6px 10px; }
+.search-page label.search-caption { margin: 4px 19px 6px 19px; }
+.search-page .search-indexing { margin: 12px 19px; }
+.navigation-sidebar.search-results > row { min-height: 0; padding: 0 8px; }
+.search-row.note { padding: 8px 0 3px 0; }
+.search-row.line { padding: 7px 0; }
+.search-row.more { padding: 5px 0 7px 0; }
+.navigation-sidebar.search-results > row:hover {
+  background-color: color-mix(in srgb, currentColor 7%, transparent);
+}
+.navigation-sidebar.search-results > row:active {
+  background-color: color-mix(in srgb, currentColor 16%, transparent);
+}
+.navigation-sidebar.search-results > row:selected:hover {
+  background-color: color-mix(in srgb, currentColor 13%, transparent);
+}
+.search-row label.search-snippet { font-size: 14px; }
+.search-row label.search-more { font-size: 13px; }
+.search-row label.search-folder { font-size: 13px; }
+/* C4's status page sits near the top of the sidebar, not centred, with a
+   48 px icon. */
+.search-page statuspage.compact > scrolledwindow > viewport > box { margin-top: 84px; }
+.search-page statuspage.compact .icon { -gtk-icon-size: 48px; margin-bottom: 0; }
+
+/* NAV-05, §20: a property row whose value holds a search match: the value
+   on C2's yellow (the generator's `--hit`: GNOME's yellow 2 at 75%, yellow 3
+   at 45% in dark). The tint reaches 6 px left of the text; the margin gives
+   that back, so nothing moves. */
+.property-value.search-match {
+  background-color: alpha(@yellow_2, 0.75);
+  border-radius: 6px;
+  margin-left: -6px;
+  padding-left: 6px;
+}
+/* Dark: a class from the style manager, not `@media (prefers-color-scheme)`,
+   which the app's provider doesn't follow (spec §6.1 G21). */
+.property-value.search-match.search-match-dark { background-color: alpha(@yellow_3, 0.45); }
diff --git a/po/POTFILES b/po/POTFILES
index f7f7388..3a4c10b 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -15,6 +15,7 @@ crates/burrow/src/app/vault/moving.rs
 crates/burrow/src/app/folder_popover.rs
 crates/burrow/src/app/move_dialog.rs
 crates/burrow/src/app/quick_switcher.rs
+crates/burrow/src/app/search_view.rs
 crates/burrow/src/app/context_menu.rs
 crates/burrow/src/app/vault/trashing.rs
 crates/burrow/src/properties/mod.rs
```

Then run `tools/i18n/update-pot.sh`. Expected: `po/burrow.pot: 186 entries`; the new msgids are "Search", "{n} result"/"{n} results", "{results} in {n} note"/"{results} in {n} notes", "{title}, {folder}", "{n} more in this note" (both forms), "No notes contain “{query}”.", "Search notes", "Search results", "No Results" ("Indexing the vault…" already exists).

- [x] **Step 9b: Log the CSS finding in spec §6.1 (G21)**

```diff
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 5216646..fe7dbe6 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -707,6 +707,7 @@ comment at each workaround that points at this section.
 | G18 | A `GtkPopoverMenu` closes before the clicked item's action has run, and one unparented in its `closed` signal no longer finds the window's `win.*` actions: the click does nothing. Disposing the row it is parented to while it is still parented crashes ("Finalizing GtkTreeExpander, but it still has children") | Unparent the menu from an idle after `closed`; the row that owns it keeps it in `Anchored` until then, so a row that goes in between (Move to Trash) dismisses it (NAV-02) |
 | G19 | A `GtkPopoverMenu` opened with nothing else changing in the window keeps the height of its first layout, which is short of its natural height (the D5 menu got 166 px of 179 px, so its last item was cut off). A menu opened on a row escapes this only because selecting the row causes another layout | After `popup()`, from an idle, `queue_resize()` and `present()` the popover while it is still open |
 | G20 | A top-margin change makes GtkTextView re-measure every line and keep in place the line it last recorded as first on screen. With zero-height hidden lines above (front matter), that is a body line even at the top, so the view moves by their height when they show; on a short note the adjustment can't follow and the text draws out of step with GTK's idea of where it is | After a margin change with the header in view, put the scroll value back after GTK's validation idles, and emit `value-changed` if it is unchanged |
+| G21 | In the app's own CSS provider (`relm4::set_global_css`), `@media (prefers-color-scheme: dark)` doesn't follow `AdwStyleManager`'s scheme: with a forced dark scheme (`ADW_DEBUG_COLOR_SCHEME=prefer-dark`) the light rule applies. libadwaita's own stylesheets switch; the app's media query doesn't | Choose the dark variant in code from `AdwStyleManager::is_dark()` (a CSS class, set again on `notify::dark`) or draw with the palette (THEME-01) |
 
 ### 6.2 Performance (MUST)
 
```

- [x] **Step 10: Fidelity checks for the match layer**

```diff
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index f8c1709..66d247e 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -2,12 +2,13 @@
 //! Each check prints `PASS name` or `FAIL name: why`; the process exits 1
 //! if any failed. Run it under Xvfb: `tools/xvfb/run.sh --fidelity FILE`.
 
-use crate::app::window::pane::apply_property_edit;
+use crate::app::window::pane::{SearchHits, apply_property_edit};
 use crate::editor::LiveEditor;
 use crate::note_header::NoteHeader;
 use crate::properties::PropertiesBlock;
-use burrow_core::frontmatter::{Parsed, PropType};
+use burrow_core::frontmatter::{self, Parsed, PropType};
 use burrow_core::markdown::{ElementKind, Pos, Style};
+use burrow_core::search::Query;
 use relm4::gtk::{self, prelude::*};
 use std::cell::Cell;
 use std::rc::Rc;
@@ -133,9 +134,84 @@ pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -
     ed.load(original);
     properties_block(ed, header, &mut r);
     ed.load(original);
+    search_matches(ed, header, original, &mut r);
+    ed.load(original);
     r
 }
 
+/// NAV-05, §20: the search's match layer, as a pane uses it
+/// (`SearchHits`): set from `matches_in`, drawn with a box on a line with
+/// hidden syntax and no G11 break, a front-matter match as its property
+/// row's highlight (drawn in the text only with Show Markdown Syntax), and
+/// cleared by an edit.
+fn search_matches(ed: &LiveEditor, header: &NoteHeader, original: &str, r: &mut Report) {
+    let name = "search matches";
+    let Some(line) = original.lines().position(|l| l.contains("**bold**")) else {
+        r.skip(name, "no **bold** line to search");
+        return;
+    };
+    if !original.contains("status: In progress") {
+        r.skip(name, "no status: In progress property to search");
+        return;
+    }
+    let line = line as i32;
+    let block = PropertiesBlock::new();
+    header.append_row(block.widget());
+    ed.load(original);
+    ed.set_raw(false);
+    block.show(&frontmatter::parse(original), &|_| None);
+    // Wired as the pane wires it: an edit clears the rows through the
+    // pane's own handler.
+    let hits = Rc::new(std::cell::RefCell::new(SearchHits::new(Query::parse(
+        "bold progress",
+    ))));
+    SearchHits::clear_on_change(&hits, ed.buffer(), &block, &Rc::new(Cell::new(true)));
+    hits.borrow_mut().apply(ed, &block);
+    settle();
+    let lines: Vec<i32> = ed.matches().iter().map(|m| m.start.line).collect();
+    r.check(
+        "search matches are drawn in the text, front matter's as its row",
+        lines.contains(&line)
+            && !lines.contains(&1)
+            && block.matched_rows() == ["status".to_string()],
+        || format!("lines {lines:?}, rows {:?}", block.matched_rows()),
+    );
+    let widths = ed.view().match_widths();
+    r.check(
+        "a match beside hidden syntax has its box",
+        ed.hidden_or_styled_chars(line) > 0 && !widths.is_empty() && widths.iter().all(|w| *w > 0),
+        || format!("widths {widths:?}"),
+    );
+    g11_guard(ed, "with search matches", r);
+    ed.set_raw(true);
+    hits.borrow().show(ed, &block);
+    let raw_lines: Vec<i32> = ed.matches().iter().map(|m| m.start.line).collect();
+    ed.set_raw(false);
+    hits.borrow().show(ed, &block);
+    r.check(
+        "with Show Markdown Syntax a front-matter match is drawn in the text",
+        raw_lines.contains(&1) && raw_lines.contains(&line),
+        || format!("lines {raw_lines:?}"),
+    );
+    let b = ed.buffer().clone();
+    b.begin_user_action();
+    b.insert(&mut ed.view().iter_at(Pos::new(line, 0)), "x");
+    b.end_user_action();
+    settle();
+    r.check(
+        "an edit clears the search matches",
+        ed.matches().is_empty() && block.matched_rows().is_empty(),
+        || {
+            format!(
+                "{} matches, rows {:?}",
+                ed.matches().len(),
+                block.matched_rows()
+            )
+        },
+    );
+    block.widget().set_visible(false);
+}
+
 /// The text field inside a property row.
 fn row_entry(row: &gtk::Widget) -> Option<gtk::Entry> {
     let mut stack = vec![row.clone()];
```

- [x] **Step 11: Verify**

```sh
cd /home/ben/source/burrow-m6-draft
cargo test --workspace                                   # 1000 passed, 0 failed
cargo clippy --workspace --all-targets -- -D warnings    # clean
cargo fmt --check                                        # clean
export BURROW_XVFB_CONTAINER=burrow-m6-draft
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md       # 167 PASS, 0 FAIL
```

The five new fidelity lines: `search matches are drawn in the text, front matter's as its row`, `a match beside hidden syntax has its box`, `no line mixes hidden text and space below (with search matches)`, `with Show Markdown Syntax a front-matter match is drawn in the text`, `an edit clears the search matches`.

Mutation check: comment out `i.view.set_matches(Vec::new());` in the editor's `connect_changed` (editor/mod.rs) and rerun fidelity: expected `FAIL an edit clears the search matches: 1 matches, rows []`. Restore it. Second mutation: in `SearchHits::clear_on_change`, replace `hits.forget(&block);` with `let _ = (&mut hits, &block);`: expected `FAIL an edit clears the search matches: 0 matches, rows ["status"]`. Restore it.

Container vault: the sample vault plus three notes sharing "restic":

~~~sh
tools/sample-vault.sh target/sample-vault-t5
cd target/sample-vault-t5 && mkdir -p Homelab
cat > "Homelab/Home server setup.md" <<'EOF'
---
status: In progress
tags: [homelab, linux]
backup tool: restic
due: 2026-11-14
---
Running on the old ThinkPad in the hall cupboard. Backups go to the [[NAS]] every night, and the VLAN layout is in [[Home server|the network notes]]. #homelab

## To do
- [x] Install **Fedora Server** on the SSD
- [x] Set up Tailscale
- [x] Move Jellyfin to Podman
- [x] Configure **restic** backups #todo

## Backups
Nightly restic snapshots go to the NAS over SFTP.

```sh
restic -r sftp:nas:/backups/home backup /srv
```
EOF
printf '# NAS\n\nNightly restic target for [[Home server setup]].\n' > Homelab/NAS.md
printf '# Restic notes\n\n1. restic init makes the repository.\n2. restic backup takes a snapshot.\n3. restic forget prunes old snapshots.\n4. restic check verifies the repository.\n5. restic restore brings files back.\n6. restic mount shows snapshots as a folder.\n7. restic stats counts what is stored.\n' > "Homelab/Restic notes.md"
cd ../..
mkdir target/vault-t5-big && cp target/sample-vault-t5/Homelab/*.md target/vault-t5-big/
python3 -c "open('target/vault-t5-big/Restic log.md','w').write(''.join(f'line {i} restic snapshot saved\n' for i in range(400000)))"
~~~

Runs (window 1000×760; coordinates are the window's):

```sh
# Keyboard only (C2 light): t5-b1 (results, first snippet selected, note highlighted, Backup tool row yellow),
# t5-b2 (Enter opened Restic notes, focus still in the entry), t5-b3 (Esc: tree back, highlights gone)
tools/xvfb/app.sh t5-b "wait 2; key ctrl+shift+f; wait 0.5; type restic; wait 1.5; wshot t5-b1; key Down; wait 0.3; key Down; wait 0.3; key Down; wait 0.3; key Return; wait 1.5; wshot t5-b2; key Escape; wait 1; wshot t5-b3" target/sample-vault-t5
# Down moves into the list and along it, Enter opens the row: t5-c2 (row 3 focused), t5-c3 (Restic notes)
tools/xvfb/app.sh t5-c "wait 2; key ctrl+shift+f; wait 0.5; type restic; wait 1.5; key Down; wait 0.5; wshot t5-c1; key Down; wait 0.3; key Down; wait 0.5; wshot t5-c2; key Return; wait 1.5; wshot t5-c3" target/sample-vault-t5
# Clicks: "3 more" (t5-d1), a NAS line (t5-d2), Ctrl+click opens a new window at the bold match (t5-d4: ** revealed)
tools/xvfb/app.sh t5-d "wait 2; key ctrl+shift+f; wait 0.5; type restic; wait 1.5; click 100,369; wait 1.5; wshot t5-d1; key Escape; wait 1; wshot t5-d1b; key ctrl+shift+f; wait 0.5; type restic; wait 1.5; click 140,637; wait 1.5; wshot t5-d2; ctrlclick 150,465; wait 2.5; list; wshot t5-d3; win 2; wait 0.5; wshot t5-d4" target/sample-vault-t5
# Dark, while the vault's text is held back: spinner (t5-f1), then results (t5-f2), then C4 (t5-f3)
BURROW_APP_ENV="ADW_DEBUG_COLOR_SCHEME=prefer-dark BURROW_TRACE_INDEX=1 BURROW_TRACE_INDEX_DELAY_MS=12000" tools/xvfb/app.sh t5-f "key ctrl+shift+f; type restic; wait 0.5; wshot t5-f1-indexing-dark; wait 12; wshot t5-f2-c2-dark; key ctrl+a; type kubernetes; wait 1.2; wshot t5-f3-c4-dark" target/sample-vault-t5
# Front matter: the block's row (t5-g1); raw mode draws it in the text (t5-g2); an edit clears every highlight and
# the list re-runs (t5-g3, "SFTxP"); choosing a result brings them back (t5-g4)
tools/xvfb/app.sh t5-g "wait 1; key ctrl+shift+f; type restic; wait 1.5; click 140,432; wait 1; wshot t5-g1-front; key ctrl+m; wait 1; wshot t5-g2-raw; key ctrl+m; wait 0.5; click 700,632; wait 0.3; type x; wait 1; wshot t5-g3-edited; click 140,465; wait 1; wshot t5-g4-again" target/sample-vault-t5
# 5,000 notes: "server" lists 4970 notes (t5-h1), End/Page_Up/Home scroll (t5-h2, t5-h3), C4 light (t5-h5)
BURROW_APP_ENV="BURROW_TRACE_INDEX=1" tools/xvfb/app.sh t5-h "wait 4; key ctrl+shift+f; type server; wait 3; wshot t5-h1-5000; key Down; wait 0.3; key End; wait 1; wshot t5-h2-end; key Page_Up Page_Up Page_Up; wait 0.5; wshot t5-h3-pgup; key Home; wait 0.5; wshot t5-h4-home; click 140,70; key ctrl+a; type kubernetes; wait 2; wshot t5-h5-c4" target/fixture-vault
grep "rows shown" shots/t5-h.log     # e.g. "24146 rows shown in 48.1 ms (5.4 ms making them)" (debug build)
# Typing in the list goes on in the entry (t5-j2: "resticx"); Shift+Enter opens a new window (list: two windows)
tools/xvfb/app.sh t5-j "wait 2; key ctrl+shift+f; type restic; wait 2; wshot t5-j1; key Down; wait 0.3; key Up; wait 0.3; type x; wait 1; wshot t5-j2-typed; key BackSpace; wait 1.5; key shift+Return; wait 2.5; list; wshot t5-j3-shiftenter" target/vault-t5-big
# The toggle closes (t5-k1); a title-only hit on a 13 MB note opens it read-only at the top, no highlights (t5-k3)
tools/xvfb/app.sh t5-k "wait 2; key ctrl+shift+f; type restic; wait 2; click 213,27; wait 1; wshot t5-k1-closed; click 213,27; wait 0.5; type restic; wait 2; wshot t5-k2-reopened; click 100,143; wait 3; wshot t5-k3-biglog" target/vault-t5-big
# Highlights in another window go with the search: Ctrl+click opens a second window highlighted (t5-l1); Esc in
# window 1 clears it (t5-l2); revealed again (t5-l3); a new query in window 1 clears it (t5-l4); window 1 (t5-l5)
tools/xvfb/app.sh t5-l "wait 2; key ctrl+shift+f; type restic; wait 1.5; click 140,637; wait 1.5; ctrlclick 150,465; wait 2.5; win 2; size 700,500; wmove 400,600; wait 1; wshot t5-l1-revealed; win 1; wait 1; key Escape; wait 1; win 2; wait 0.5; wshot t5-l2-after-esc; win 1; wait 1; key ctrl+shift+f; type restic; wait 1.5; ctrlclick 150,465; wait 2; win 2; wait 0.5; wshot t5-l3-revealed-again; win 1; wait 1; key ctrl+a; type nas; wait 1.5; win 2; wait 0.5; wshot t5-l4-after-query; win 1; wait 0.5; wshot t5-l5-win1" target/sample-vault-t5
# Leak probe with highlights: "... alive: [all 0], search matches in the shown note: 4 -> PASS"
BURROW_APP_ENV="BURROW_LEAK_PROBE=20 BURROW_LEAK_PROBE_QUERY=the" tools/xvfb/app.sh t5-leak "wait 4" target/sample-vault-t5
grep LEAK shots/t5-leak.log
tools/xvfb/down.sh
```

Look at each screenshot next to `design/mockups/C2-Search.png` and `C4-No-results.png`: the toggle pressed between the vault switcher and New Note; the entry under the header; the dim caption; note rows with the document icon, bold title (match tinted) and dim folder on the right; dim snippets indented to the title, matches in yellow; the first snippet selected; C4's icon, "No Results" and “query” near the top.

- [x] **Step 12: Commit**

```sh
git add -A crates po docs
git commit -m "feat(app): search the vault from the sidebar (NAV-05)"   # body and Co-Authored-By trailer as in 79501f4 and 3ffb8c7
```


### Task 6: The Tags section, the tag filter, and tag clicks

**Requirements:** NAV-01 (Tags section, A1), NAV-06 (C3), ED-10 (tag clicks, Alt+Enter, active-element rules), PROP-02 (tag chips), LINK-04, §15, §20 "Decided while planning milestone 6".

**Files:**
- Create: `crates/burrow/src/app/tag_view.rs` (Tags section rows and heading; the tag filter page `TagView`)
- Modify: `crates/burrow/src/app/mod.rs`, `app/sidebar.rs` (the Tags section in the tree's list), `app/window/mod.rs` (`Side` enum, tag messages), `app/window/pane.rs` (`connect_tag`), `editor/restyle.rs` (`LineIndex::tags`), `editor/links.rs` and `editor/mod.rs` (tag hit-test, click, Alt+Enter), `properties/links.rs` (`text_at`, `connect_text_click`), `properties/chips.rs`, `properties/mod.rs` (`Lookup::tag`, `Host::tag`), `dev/fidelity.rs`, `style.css`, `po/POTFILES`, `po/burrow.pot` (regenerated), `tools/sample-vault.sh`, spec §6.1 (G22)

**Interfaces:**
- `editor::links::TagHandler = Rc<dyn Fn(String)>`; `LiveEditor::connect_tag(impl Fn(String))`. For checks: `LiveEditor::tag_at(x, y) -> Option<TagRef>` and `LiveEditor::tag_pieces() -> Vec<(TagRef, (left, right, y))>`. `follow_at_cursor` also opens the tag under the cursor (Alt+Enter and Ctrl+Alt+Enter alike).
- `burrow_core::tags::tag_key(&str)`; `Vault::tags(changed: Option<&[PathBuf]>) -> Option<Rc<Vec<(String, usize)>>>` (made again only when a change touched tags); `search_view::key_mods`, `search_view::title_of` (`pub(crate)`).
- `LineIndex::tags(m, first, last)`: the pill tags (not in table cells), in line order.
- `properties::Lookup` gains `tag: Box<dyn Fn(String)>`; `Host::tag(&str)`; `LinkText::text_at` and `LinkText::connect_text_click`; `properties::links` is now `pub(crate)`.
- `Pane::connect_tag(impl Fn(String))`.
- `SidebarEvent::Tag(String)`; `Sidebar::set_tags(Vec<TagEntry>)`.
- `tag_view`: `TagEntry { name, count }`, `entries`, `spoken`, `count_text`, `tags_heading`, `tag_row`, `bind_tag_row`, `NoteRow`, `rows`, `keep_selection`, and `TagView` (`TagMsg::{Show, Found, Indexing, OpenRow, OpenSelected, Restyle}`, `TagOut::{Open(search_view::Open), Close}`).
- `WinMsg::{ShowTag(String), TagEvent(TagOut)}`. Window fields `tags`, `side: Side {Tree, Search, Tag}` (replaces `searching`), `tag_gen`, `tag_name`; methods `refresh_tags`, `show_tag`, `close_tag`, `rerun_tag`. Tag lookups share `next_generation()` with search.

**Verification:** container-verified (screenshots `task-6-shots/t6-*.png`, runs in the last steps); fidelity r1 179 PASS, 0 FAIL; `cargo test --workspace` 1008 passed.

The steps reproduce commits `fec7624` and `eb258cd` (review round 1) together, on top of `2e62394`: the new file whole, then each modified file's diff, verbatim from the commit (apply each with `git apply`; 4 lines of context).

- [x] **Step 1: Create `crates/burrow/src/app/tag_view.rs`**

```rust
//! Tags in the sidebar (NAV-01, NAV-06, boards A1 and C3).
//!
//! - **The Tags section** (A1) sits under the tree, in the tree's own list
//!   (`sidebar.rs` flattens the two), so it scrolls with the tree: a "Tags"
//!   heading, then one row per tag with its note count. This module makes
//!   the rows' widgets ([`tag_row`], [`bind_tag_row`]) and the heading
//!   ([`tags_heading`]); [`TagEntry`] is what a row shows.
//! - **The tag filter** (C3) replaces the tree: a back button, the tag as a
//!   pill and "N notes", then one row per note using the tag (its title, the
//!   line the tag is on, the pill). [`TagView`] is that page. The window
//!   asks `Vault::tagged` and hands the answer back (`TagMsg::Found`).
//! - **Keys.** Enter opens the selected note, Shift+Enter (or Ctrl+click, or
//!   a middle click) in a new window. Esc anywhere on the page, and the back
//!   button, close the filter (`TagOut::Close`).

use crate::app::search_view::{self, Open, key_mods, title_of};
use crate::app::window::pane::Goto;
use crate::i18n::{gettext, gettext_f, ngettext_f};
use burrow_core::markdown::Pos;
use burrow_core::tags::TagLine;
use relm4::adw::prelude::*;
use relm4::gtk::{gdk, gio, glib, pango};
use relm4::prelude::*;
use relm4::typed_view::list::{RelmListItem, TypedListView};
// `view!` by its own name, so xgettext sees the strings in it (§15).
use relm4::{adw, gtk, view};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One row of the Tags section: a tag and how many notes carry it
/// (`Index::tags()`: `a/b` is its own row and counts under `a` too, §20).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagEntry {
    pub name: String,
    pub count: usize,
}

/// The Tags section's rows, from `Index::tags()` (already in name order).
pub fn entries(tags: Vec<(String, usize)>) -> Vec<TagEntry> {
    tags.into_iter()
        .map(|(name, count)| TagEntry { name, count })
        .collect()
}

fn count32(n: usize) -> u32 {
    n.min(u32::MAX as usize) as u32
}

/// What a tag row says to a screen reader: "Tag homelab, 3 notes".
pub fn spoken(entry: &TagEntry) -> String {
    ngettext_f(
        "Tag {name}, {n} note",
        "Tag {name}, {n} notes",
        count32(entry.count),
        &[("name", &entry.name), ("n", &entry.count.to_string())],
    )
}

/// C3's count: "5 notes".
pub fn count_text(n: usize) -> String {
    ngettext_f(
        "{n} note",
        "{n} notes",
        count32(n),
        &[("n", &n.to_string())],
    )
}

/// The Tags section's heading (A1): a dim caption over the rows.
pub fn tags_heading() -> gtk::Label {
    view! {
        label = gtk::Label {
            set_label: &gettext("Tags"),
            set_xalign: 0.0,
            add_css_class: "caption-heading",
            add_css_class: "dim-label",
            add_css_class: "tags-heading",
        }
    }
    label
}

/// A Tags section row's widget (A1): `#`, the name, and the count, dim and
/// at the end. `bind_tag_row` fills it.
pub fn tag_row() -> gtk::Box {
    view! {
        row = gtk::Box {
            set_spacing: 10,
            add_css_class: "tag-row",

            gtk::Label {
                set_label: "#",
                add_css_class: "tag-hash",
            },
            gtk::Label {
                set_xalign: 0.0,
                set_hexpand: true,
                set_ellipsize: pango::EllipsizeMode::End,
            },
            gtk::Label {
                set_xalign: 1.0,
                add_css_class: "dim-label",
                add_css_class: "numeric",
                add_css_class: "tag-count",
            },
        }
    }
    row
}

/// Show `entry` in a row made by `tag_row`.
pub fn bind_tag_row(row: &gtk::Box, entry: &TagEntry) {
    let name = row.first_child().and_then(|h| h.next_sibling());
    let count = name.as_ref().and_then(|n| n.next_sibling());
    if let Some(l) = name.and_downcast::<gtk::Label>() {
        l.set_label(&entry.name);
    }
    if let Some(l) = count.and_downcast::<gtk::Label>() {
        l.set_label(&entry.count.to_string());
    }
}

/// One note of the tag filter (C3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteRow {
    pub path: PathBuf,
    pub title: String,
    /// The line of the note's first body use, as the filter shows it (no
    /// tag of the filter, markers dropped); empty for none (a front-matter
    /// tag, or a line that is only the tag), and the row has no snippet.
    pub snippet: String,
    /// Where the note opens: its first body use, else the top.
    pub to: Goto,
}

/// The filter's rows, one per note in the answer's (path) order. A note's
/// first body use gives its snippet and where it opens; a note with only a
/// front-matter use (or none placed) opens at the top, with no snippet.
pub fn rows(notes: &[(PathBuf, String, Vec<TagLine>)]) -> Vec<NoteRow> {
    notes
        .iter()
        .map(|(path, title, lines)| {
            let body = lines.iter().find(|l| !l.in_front_matter);
            let title = if title.is_empty() {
                title_of(path)
            } else {
                title.clone()
            };
            let snippet = body.map_or_else(String::new, |l| search_view::shown(&l.snippet, &[]).0);
            let to = body.map_or(Goto::Top, |l| {
                Goto::Pos(Pos::new(l.line, l.range.start as i32))
            });
            NoteRow {
                path: path.clone(),
                title,
                snippet,
                to,
            }
        })
        .collect()
}

/// The row to select after the filter's notes changed: the same note's,
/// else the first.
pub fn keep_selection(rows: &[NoteRow], was: Option<&Path>) -> Option<usize> {
    if rows.is_empty() {
        return None;
    }
    was.and_then(|p| rows.iter().position(|r| r.path == p))
        .or(Some(0))
}

/// What a row says to a screen reader: the title, then the line.
fn row_spoken(row: &NoteRow) -> String {
    if row.snippet.is_empty() {
        row.title.clone()
    } else {
        gettext_f(
            "{title}, {line}",
            &[("title", &row.title), ("line", &row.snippet)],
        )
    }
}

/// One row of the filter's list (the typed list's item): the note, and the
/// pill it shows ("#todo").
pub struct FilterRow(NoteRow, String);

pub struct FilterRowWidgets {
    item: glib::WeakRef<gtk::ListItem>,
    title: gtk::Label,
    snippet: gtk::Label,
    pill: gtk::Label,
}

impl RelmListItem for FilterRow {
    type Root = gtk::Box;
    type Widgets = FilterRowWidgets;

    fn setup(item: &gtk::ListItem) -> (gtk::Box, FilterRowWidgets) {
        // The row's own gesture opens it (below), as in the search's list.
        item.set_activatable(false);
        view! {
            root = gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                add_css_class: "tag-note",

                #[name = "title"]
                gtk::Label {
                    set_xalign: 0.0,
                    set_ellipsize: pango::EllipsizeMode::End,
                    add_css_class: "heading",
                },
                #[name = "snippet"]
                gtk::Label {
                    set_xalign: 0.0,
                    set_wrap: true,
                    set_wrap_mode: pango::WrapMode::WordChar,
                    set_max_width_chars: 10,
                    add_css_class: "dim-label",
                    add_css_class: "tag-snippet",
                },
                #[name = "pill"]
                gtk::Label {
                    set_halign: gtk::Align::Start,
                    set_ellipsize: pango::EllipsizeMode::End,
                    add_css_class: "tag-pill",
                },
            }
        }
        // A plain click opens the note; Ctrl+click and a middle click open
        // it in a new window (WIN-01), claimed at the press so the list
        // doesn't toggle its selection.
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let weak = item.downgrade();
        click.connect_pressed(move |g, _, _, _| {
            let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
            let middle = g.current_button() == gdk::BUTTON_MIDDLE;
            if !(middle || mods == gdk::ModifierType::CONTROL_MASK) {
                return;
            }
            g.set_state(gtk::EventSequenceState::Claimed);
            if let (Some(item), Some(w)) = (weak.upgrade(), g.widget()) {
                w.activate_action("tagfilter.open-new", Some(&item.position().to_variant()))
                    .ok();
            }
        });
        let weak = item.downgrade();
        click.connect_released(move |g, n_press, _, _| {
            let mods = g.current_event_state() & gtk::accelerator_get_default_mod_mask();
            if n_press != 1 || g.current_button() != gdk::BUTTON_PRIMARY || !mods.is_empty() {
                return;
            }
            if let (Some(item), Some(w)) = (weak.upgrade(), g.widget()) {
                w.activate_action("tagfilter.open", Some(&item.position().to_variant()))
                    .ok();
            }
        });
        root.add_controller(click);
        let widgets = FilterRowWidgets {
            item: item.downgrade(),
            title,
            snippet,
            pill,
        };
        (root, widgets)
    }

    fn bind(&mut self, w: &mut FilterRowWidgets, _: &mut gtk::Box) {
        let row = &self.0;
        w.title.set_label(&row.title);
        w.snippet.set_label(&row.snippet);
        w.snippet.set_visible(!row.snippet.is_empty());
        w.pill.set_label(&self.1);
        if let Some(item) = w.item.upgrade() {
            item.set_accessible_label(&row_spoken(row));
        }
    }
}

/// Which page of the filter shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    /// A new tag's answer hasn't come yet: nothing shows.
    Waiting,
    /// The index isn't built yet (VLT-07).
    Indexing,
    Notes,
    /// No note uses the tag (it went, or isn't saved yet).
    NoNotes,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Page::Waiting => "waiting",
            Page::Indexing => "indexing",
            Page::Notes => "notes",
            Page::NoNotes => "none",
        }
    }
}

#[derive(Debug)]
pub enum TagMsg {
    /// Show the filter for `tag` (as shown: no `#`). `focus`: the page
    /// takes keyboard focus, and its first row once the notes are in.
    Show { tag: String, focus: bool },
    /// The notes using `tag`.
    Found {
        tag: String,
        notes: Arc<[(PathBuf, String, Vec<TagLine>)]>,
    },
    /// The index isn't built yet; the answer follows.
    Indexing,
    /// Open row `pos` (a click), in a new window or not.
    OpenRow(u32, bool),
    /// Enter or Shift+Enter in the list: the selected row.
    OpenSelected(bool),
    /// The dark style changed (the pill's tint, §6.1 G21).
    Restyle,
}

#[derive(Debug)]
pub enum TagOut {
    Open(Open),
    /// Back, or Esc: close the filter.
    Close,
}

pub struct TagView {
    list: TypedListView<FilterRow, gtk::SingleSelection>,
    back: gtk::Button,
    /// The tag as shown (no `#`), and its pill's text.
    tag: String,
    pill: String,
    count: String,
    no_notes: String,
    rows: Vec<NoteRow>,
    page: Page,
    /// The list takes focus when the notes come in.
    want_focus: bool,
    dark: bool,
    style_id: Option<glib::SignalHandlerId>,
}

impl TagView {
    fn selected(&self) -> Option<u32> {
        let s = self.list.selection_model.selected();
        (s != gtk::INVALID_LIST_POSITION).then_some(s)
    }

    fn list_focused(&self) -> bool {
        (self.list.view.state_flags()).contains(gtk::StateFlags::FOCUS_WITHIN)
    }

    fn show_rows(&mut self, rows: Vec<NoteRow>, select: Option<usize>) {
        self.list.clear();
        let pill = self.pill.clone();
        self.list
            .extend_from_iter(rows.iter().cloned().map(|r| FilterRow(r, pill.clone())));
        self.rows = rows;
        let at = select.map_or(gtk::INVALID_LIST_POSITION, |i| i as u32);
        self.list.selection_model.set_selected(at);
    }

    fn found(&mut self, tag: String, notes: &[(PathBuf, String, Vec<TagLine>)]) {
        if tag != self.tag {
            return;
        }
        let rows = rows(notes);
        self.count = count_text(rows.len());
        let again = self.page == Page::Notes;
        if again && rows == self.rows {
            return;
        }
        let was = if again {
            self.selected()
                .and_then(|i| self.rows.get(i as usize))
                .map(|r| r.path.clone())
        } else {
            None
        };
        let select = keep_selection(&rows, was.as_deref());
        self.page = if rows.is_empty() {
            Page::NoNotes
        } else {
            Page::Notes
        };
        let focus = self.list_focused() || std::mem::take(&mut self.want_focus);
        self.show_rows(rows, select);
        if let Some(i) = select {
            let flags = if focus {
                // `scroll_to`'s FOCUS moves focus within the list only: the
                // list takes it first.
                self.list.view.grab_focus();
                gtk::ListScrollFlags::FOCUS
            } else {
                gtk::ListScrollFlags::NONE
            };
            self.list.view.scroll_to(i as u32, flags, None);
        } else if focus {
            self.back.grab_focus();
        }
    }

    fn open(&self, pos: u32, new_window: bool, sender: &ComponentSender<Self>) {
        let Some(row) = self.rows.get(pos as usize) else {
            return;
        };
        sender
            .output(TagOut::Open(Open {
                path: row.path.clone(),
                to: row.to.clone(),
                new_window,
            }))
            .ok();
    }
}

#[relm4::component(pub)]
impl Component for TagView {
    type Init = ();
    type Input = TagMsg;
    type Output = TagOut;
    type CommandOutput = ();

    view! {
        #[root]
        gtk::Box {
            set_orientation: gtk::Orientation::Vertical,
            add_css_class: "tag-filter",
            #[watch]
            set_class_active: ("tag-filter-dark", model.dark),

            // Esc anywhere on the page closes the filter (NAV-06).
            add_controller = gtk::EventControllerKey {
                set_propagation_phase: gtk::PropagationPhase::Capture,
                connect_key_pressed[sender] => move |_, key, _, mods| {
                    let mods = key_mods(mods);
                    if key == gdk::Key::Escape && mods.is_empty() {
                        sender.output(TagOut::Close).ok();
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                },
            },

            // C3: back, the tag's pill, and the count at the end.
            gtk::Box {
                set_spacing: 6,
                add_css_class: "tag-filter-header",

                #[local_ref]
                back -> gtk::Button {
                    set_icon_name: "go-previous-symbolic",
                    set_tooltip_text: Some(&gettext("Back")),
                    update_property: &[gtk::accessible::Property::Label(&gettext("Back"))],
                    add_css_class: "flat",
                    set_valign: gtk::Align::Center,
                    connect_clicked[sender] => move |_| {
                        sender.output(TagOut::Close).ok();
                    },
                },
                gtk::Label {
                    #[watch]
                    set_label: &model.pill,
                    set_valign: gtk::Align::Center,
                    set_ellipsize: pango::EllipsizeMode::End,
                    add_css_class: "tag-pill",
                },
                gtk::Label {
                    #[watch]
                    set_label: &model.count,
                    #[watch]
                    set_visible: model.page == Page::Notes,
                    set_hexpand: true,
                    set_xalign: 1.0,
                    add_css_class: "dim-label",
                    add_css_class: "tag-filter-count",
                },
            },

            gtk::Stack {
                set_vexpand: true,
                set_hhomogeneous: false,
                set_vhomogeneous: false,

                add_named[Some(Page::Waiting.name())] = &gtk::Box {},

                // VLT-07: the index is still being built.
                add_named[Some(Page::Indexing.name())] = &gtk::Box {
                    set_spacing: 10,
                    set_valign: gtk::Align::Start,
                    add_css_class: "search-indexing",

                    adw::Spinner {},
                    gtk::Label {
                        set_xalign: 0.0,
                        set_label: &gettext("Indexing the vault…"),
                        add_css_class: "dim-label",
                    },
                },

                add_named[Some(Page::Notes.name())] = &gtk::ScrolledWindow {
                    set_vexpand: true,
                    set_hscrollbar_policy: gtk::PolicyType::Never,

                    #[local_ref]
                    list_view -> gtk::ListView {
                        add_css_class: "navigation-sidebar",
                        add_css_class: "tag-notes",
                        #[watch]
                        update_property: &[gtk::accessible::Property::Label(&gettext_f(
                            "Notes tagged {tag}",
                            &[("tag", &model.pill)],
                        ))],
                        // Enter and Shift+Enter open the selected note (the
                        // rows open through their own gesture).
                        add_controller = gtk::EventControllerKey {
                            set_propagation_phase: gtk::PropagationPhase::Capture,
                            connect_key_pressed[sender] => move |_, key, _, mods| {
                                let mods = key_mods(mods);
                                let enter = matches!(
                                    key,
                                    gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                                );
                                if enter && (mods.is_empty() || mods == gdk::ModifierType::SHIFT_MASK) {
                                    sender.input_sender().send(TagMsg::OpenSelected(!mods.is_empty())).ok();
                                    return glib::Propagation::Stop;
                                }
                                glib::Propagation::Proceed
                            },
                        },
                    },
                },

                // The tag isn't on any note (any more, or not saved yet).
                add_named[Some(Page::NoNotes.name())] = &adw::StatusPage {
                    set_icon_name: Some("burrow-prop-tags-symbolic"),
                    set_title: &gettext("No Notes"),
                    #[watch]
                    set_description: Some(&model.no_notes),
                    add_css_class: "compact",
                    set_valign: gtk::Align::Start,
                },

                #[watch]
                set_visible_child_name: model.page.name(),
            },
        }
    }

    fn init(_: (), root: Self::Root, sender: ComponentSender<Self>) -> ComponentParts<Self> {
        let list = TypedListView::<FilterRow, gtk::SingleSelection>::new();
        list.selection_model.set_autoselect(false);
        list.selection_model.set_can_unselect(true);
        let list_view = list.view.clone();
        let back = gtk::Button::new();
        let sm = adw::StyleManager::default();
        let mut model = TagView {
            list,
            back: back.clone(),
            tag: String::new(),
            pill: String::new(),
            count: String::new(),
            no_notes: String::new(),
            rows: Vec::new(),
            page: Page::Waiting,
            want_focus: false,
            dark: sm.is_dark(),
            style_id: None,
        };
        // The rows' clicks (`FilterRow::setup`) come back through these.
        let actions = gio::SimpleActionGroup::new();
        for (name, new_window) in [("open", false), ("open-new", true)] {
            let act = gio::SimpleAction::new(name, Some(glib::VariantTy::UINT32));
            let s = sender.input_sender().clone();
            act.connect_activate(move |_, p| {
                if let Some(pos) = p.and_then(|p| p.get::<u32>()) {
                    s.send(TagMsg::OpenRow(pos, new_window)).ok();
                }
            });
            actions.add_action(&act);
        }
        root.insert_action_group("tagfilter", Some(&actions));
        let s = sender.input_sender().clone();
        model.style_id = Some(sm.connect_dark_notify(move |_| {
            s.send(TagMsg::Restyle).ok();
        }));
        let widgets = view_output!();
        ComponentParts { model, widgets }
    }

    fn shutdown(&mut self, _: &mut Self::Widgets, _: relm4::Sender<Self::Output>) {
        if let Some(id) = self.style_id.take() {
            adw::StyleManager::default().disconnect(id);
        }
    }

    fn update(&mut self, msg: TagMsg, sender: ComponentSender<Self>, _: &Self::Root) {
        match msg {
            TagMsg::Show { tag, focus } => {
                let same = tag == self.tag && self.page == Page::Notes;
                self.pill = format!("#{tag}");
                self.no_notes = gettext_f("No notes are tagged “{tag}”.", &[("tag", &self.pill)]);
                if !same {
                    self.tag = tag;
                    self.count.clear();
                    self.show_rows(Vec::new(), None);
                    // "Indexing" only when the window says so: the worker
                    // may just be busy with something else.
                    self.page = Page::Waiting;
                }
                self.want_focus = focus;
                if focus {
                    if same && let Some(i) = self.selected() {
                        self.list.view.grab_focus();
                        self.list
                            .view
                            .scroll_to(i, gtk::ListScrollFlags::FOCUS, None);
                        self.want_focus = false;
                    } else {
                        self.back.grab_focus();
                    }
                }
            }
            TagMsg::Found { tag, notes } => self.found(tag, &notes),
            TagMsg::Indexing => {
                // A re-run while notes show keeps them until the answer.
                if self.page != Page::Notes {
                    self.page = Page::Indexing;
                }
            }
            TagMsg::OpenRow(pos, new_window) => self.open(pos, new_window, &sender),
            TagMsg::OpenSelected(new_window) => {
                if let Some(pos) = self.selected() {
                    self.open(pos, new_window, &sender);
                }
            }
            TagMsg::Restyle => self.dark = adw::StyleManager::default().is_dark(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(line: i32, start: usize, snippet: &str, front: bool) -> TagLine {
        TagLine {
            line,
            range: start..start + 5,
            snippet: snippet.to_string(),
            in_front_matter: front,
        }
    }

    #[test]
    fn the_tags_section_lists_the_index_tags_with_their_counts() {
        let e = entries(vec![("homelab".into(), 3), ("todo".into(), 1)]);
        assert_eq!(
            e,
            [
                TagEntry {
                    name: "homelab".into(),
                    count: 3
                },
                TagEntry {
                    name: "todo".into(),
                    count: 1
                },
            ]
        );
        assert_eq!(spoken(&e[0]), "Tag homelab, 3 notes");
        assert_eq!(spoken(&e[1]), "Tag todo, 1 note");
    }

    #[test]
    fn the_count_has_its_plural() {
        assert_eq!(count_text(1), "1 note");
        assert_eq!(count_text(5), "5 notes");
        assert_eq!(count_text(0), "0 notes");
    }

    #[test]
    fn a_note_shows_its_first_body_use_and_opens_there() {
        let notes = vec![
            (
                PathBuf::from("Homelab/Home server.md"),
                "Home server setup".to_string(),
                vec![
                    line(2, 0, "", true),
                    line(9, 26, "Configure **restic** backups", false),
                    line(12, 0, "Later", false),
                ],
            ),
            (
                PathBuf::from("Gift ideas.md"),
                String::new(),
                vec![line(1, 3, "", true)],
            ),
            (PathBuf::from("Bare.md"), "Bare".to_string(), Vec::new()),
            (
                PathBuf::from("Only.md"),
                "Only".to_string(),
                vec![line(4, 0, "", false)],
            ),
        ];
        let r = rows(&notes);
        assert_eq!(r[0].title, "Home server setup");
        // The body use, not the front matter's; markers dropped.
        assert_eq!(r[0].snippet, "Configure restic backups");
        assert_eq!(r[0].to, Goto::Pos(Pos::new(9, 26)));
        // Front matter only: no snippet, the top; an empty title is the
        // file's name.
        assert_eq!(r[1].title, "Gift ideas");
        assert_eq!(r[1].snippet, "");
        assert_eq!(r[1].to, Goto::Top);
        // No use placed: the top.
        assert_eq!(r[2].to, Goto::Top);
        // A line that is only the tag: no snippet, but it opens there.
        assert_eq!(r[3].snippet, "");
        assert_eq!(r[3].to, Goto::Pos(Pos::new(4, 0)));
        assert_eq!(
            row_spoken(&r[0]),
            "Home server setup, Configure restic backups"
        );
        assert_eq!(row_spoken(&r[1]), "Gift ideas");
    }

    #[test]
    fn a_new_answer_keeps_the_selected_note() {
        let row = |p: &str| NoteRow {
            path: PathBuf::from(p),
            title: p.into(),
            snippet: String::new(),
            to: Goto::Top,
        };
        let r = vec![row("A.md"), row("B.md"), row("C.md")];
        assert_eq!(keep_selection(&r, Some(Path::new("B.md"))), Some(1));
        assert_eq!(keep_selection(&r, Some(Path::new("Gone.md"))), Some(0));
        assert_eq!(keep_selection(&r, None), Some(0));
        assert_eq!(keep_selection(&[], None), None);
    }
}
```

- [x] **Step 2: `tag_key`, test first (`crates/burrow-core/src/tags.rs`)**

```diff
diff --git a/crates/burrow-core/src/tags.rs b/crates/burrow-core/src/tags.rs
index 88ce474..5c4cddf 100644
--- a/crates/burrow-core/src/tags.rs
+++ b/crates/burrow-core/src/tags.rs
@@ -22,8 +22,15 @@ pub struct TagLine {
     /// True for a front-matter `tags` entry.
     pub in_front_matter: bool,
 }
 
+/// What two spellings of a tag share when they are the same tag (LINK-04):
+/// without its `#` and a trailing `/`, case-folded and in NFC, as the index
+/// compares them.
+pub fn tag_key(tag: &str) -> String {
+    fold(tag.trim_start_matches('#').trim_end_matches('/'))
+}
+
 /// Whether `name` is the already folded `wanted` or nested under it.
 pub(crate) fn tag_is_under(name: &str, wanted: &str) -> bool {
     let name = fold(name.trim_end_matches('/'));
     !wanted.is_empty()
@@ -206,8 +213,17 @@ fn marker_len(s: &str) -> usize {
 }
 
 #[cfg(test)]
 mod tests {
+
+    #[test]
+    fn a_tag_key_ignores_case_hash_trailing_slash_and_normal_form() {
+        assert_eq!(tag_key("#Homelab/"), tag_key("homelab"));
+        // "café" typed decomposed (NFD) is the composed tag.
+        assert_eq!(tag_key("cafe\u{301}"), tag_key("Café"));
+        assert_ne!(tag_key("a/b"), tag_key("a"));
+    }
+
     use super::*;
 
     fn lines(text: &str, tag: &str) -> Vec<(i32, String, bool)> {
         tag_lines(text, tag)
```

- [x] **Step 3: The pill-tag index (`crates/burrow/src/editor/restyle.rs`)**

```diff
diff --git a/crates/burrow/src/editor/restyle.rs b/crates/burrow/src/editor/restyle.rs
index 3c1623b..3c95200 100644
--- a/crates/burrow/src/editor/restyle.rs
+++ b/crates/burrow/src/editor/restyle.rs
@@ -138,8 +138,12 @@ pub(super) struct LineIndex {
     /// those in a table cell, which the grid shows as raw text (ED-12).
     link_ids: Vec<u32>,
     link_off: Vec<u32>,
     link_rows: Vec<u32>,
+    /// The tags that show as pills (ED-10's clicks and Alt+Enter): every
+    /// `Model::tags` entry except those in a table cell, which the grid
+    /// shows as raw text (LINK-04). In line order, as the parser finds them.
+    tag_ids: Vec<u32>,
     /// Per element: the index of its widget, or `u32::MAX`.
     widget_of: Vec<u32>,
     /// Widget indices and the lines their overlays hang from, by line.
     by_anchor: Vec<(i32, u32)>,
@@ -198,8 +202,12 @@ impl LineIndex {
         let link_ids: Vec<u32> = (0..m.links.len())
             .filter(|i| !in_table(m.links[*i].range.start.line))
             .map(|i| i as u32)
             .collect();
+        let tag_ids: Vec<u32> = (0..m.tags.len())
+            .filter(|i| !in_table(m.tags[*i].range.start.line))
+            .map(|i| i as u32)
+            .collect();
         let (link_off, link_rows) = rows(
             link_ids.iter().map(|i| {
                 let r = m.links[*i as usize].range;
                 (r.start.line, r.end.line)
@@ -226,8 +234,9 @@ impl LineIndex {
             elements,
             link_ids,
             link_off,
             link_rows,
+            tag_ids,
             widget_of,
             by_anchor,
         }
     }
@@ -299,8 +308,24 @@ impl LineIndex {
         })
         .map(|i| self.link_ids[i] as usize)
     }
 
+    /// Each pill tag (an index into `Model::tags`) on lines `first..=last`.
+    /// A tag is one line, and the model lists them in line order.
+    pub(super) fn tags<'a>(
+        &'a self,
+        m: &'a Model,
+        first: i32,
+        last: i32,
+    ) -> impl Iterator<Item = usize> + 'a {
+        let line = move |i: &u32| m.tags[*i as usize].range.start.line;
+        let start = self.tag_ids.partition_point(|i| line(i) < first);
+        self.tag_ids[start..]
+            .iter()
+            .take_while(move |i| line(i) <= last)
+            .map(|i| *i as usize)
+    }
+
     /// The widget belonging to element `i`.
     pub(super) fn widget_of(&self, i: usize) -> Option<usize> {
         self.widget_of
             .get(i)
```

- [x] **Step 4: Tag hit-testing, clicks and Alt+Enter (`crates/burrow/src/editor/links.rs`)**

```diff
diff --git a/crates/burrow/src/editor/links.rs b/crates/burrow/src/editor/links.rs
index a75ea11..184c3c3 100644
--- a/crates/burrow/src/editor/links.rs
+++ b/crates/burrow/src/editor/links.rs
@@ -1,20 +1,24 @@
 //! Links in the editor (spec ED-07, ED-10, ED-11, LINK-01): which wikilinks
-//! don't resolve, what a click or Alt+Enter on a link asks for, and where
-//! `#Heading` is.
+//! don't resolve, what a click or Alt+Enter on a link or a tag asks for,
+//! and where `#Heading` is.
 //!
 //! The editor stays testable without the app: it asks a resolver callback
 //! whether a wikilink resolves and where an image is, and reports a followed
 //! link through a handler. The window pane supplies all three from the
 //! vault's index (`app/window/pane.rs`).
 //!
-//! Clicks are hit-tested against the links' own display rectangles
-//! (`LiveView::pill_segments`, which uses cursor locations), never with
-//! `get_iter_at_location` (§6.1 G1, G2).
+//! Clicks are hit-tested against the links' and tags' own display rectangles
+//! (`LiveView::pill_segments`, which uses cursor locations; a tag's pill
+//! padding counts as the tag), never with `get_iter_at_location` (§6.1 G1,
+//! G2).
 
 use super::images::{self, Located};
+use super::view::{pill_pad_x, pill_pad_y};
 use super::{Inner, LiveEditor, to_pos};
-use burrow_core::markdown::{Cursor, ImageSource, LineSpan, LinkKind, LinkRef, Pos, merge_spans};
+use burrow_core::markdown::{
+    Cursor, ImageSource, LineSpan, LinkKind, LinkRef, PillKind, Pos, Range, TagRef, merge_spans,
+};
 use relm4::gtk::{self, gdk, prelude::*};
 use std::rc::Rc;
 
 /// Whether a wikilink's target is a note (ED-07: unresolved ones are dimmed
@@ -44,11 +48,23 @@ pub struct Follow {
 }
 
 pub type FollowHandler = Rc<dyn Fn(Follow)>;
 
-/// A press on a link that a release will follow.
+/// ED-10, NAV-06: a tag was clicked, or Alt+Entered: its name, without the
+/// `#` (`TagRef::name`). The tag filter opens in this window; a tag has no
+/// new-window meaning.
+pub type TagHandler = Rc<dyn Fn(String)>;
+
+/// What a press went down on.
+#[derive(Clone, Debug)]
+enum Target {
+    Link(LinkRef),
+    Tag(TagRef),
+}
+
+/// A press on a link or tag that a release will follow.
 pub(super) struct Press {
-    link: LinkRef,
+    target: Target,
     button: u32,
     new_window: bool,
 }
 
@@ -218,14 +234,40 @@ impl Inner {
         }
         None
     }
 
-    /// ED-03: the link is active when the caret touches it or the selection
-    /// overlaps it.
-    fn link_active(&self, l: &LinkRef) -> bool {
+    /// The pill tag drawn at (x, y), in the view's widget coordinates: its
+    /// text or the pill's padding around it (ED-07's pill, as `draw_decos`
+    /// draws it from the same segments).
+    pub(super) fn tag_at(&self, x: f64, y: f64) -> Option<TagRef> {
+        self.reparse_if_stale();
+        let (bx, by) =
+            self.view
+                .window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
+        let (bx, by) = (bx as f32, by as f32);
+        let (padx, pady) = (pill_pad_x(PillKind::Tag), pill_pad_y(PillKind::Tag));
+        let (first, last) = self.view.visible_lines();
+        let st = self.state.borrow();
+        for i in st.index.tags(&st.model, first, last) {
+            let t = &st.model.tags[i];
+            for (a, x2, starts, ends) in self.view.pill_segments(t.range) {
+                let x1 = a.x() as f32 - if starts { padx } else { 0.0 };
+                let x2 = x2 as f32 + if ends { padx } else { 0.0 };
+                let (top, bottom) = (a.y() as f32 + pady, (a.y() + a.height()) as f32 - pady);
+                if by >= top && by < bottom && bx >= x1 && bx < x2 {
+                    return Some(t.clone());
+                }
+            }
+        }
+        None
+    }
+
+    /// ED-03: a link or tag is active when the caret touches it or the
+    /// selection overlaps it.
+    fn is_active(&self, r: Range) -> bool {
         match self.cursor() {
-            Cursor::Caret(c) => l.range.touches(c),
-            Cursor::Selection(a, b) => l.range.overlaps(a, b),
+            Cursor::Caret(c) => r.touches(c),
+            Cursor::Selection(a, b) => r.overlaps(a, b),
         }
     }
 
     /// A pointer press at (x, y) (§6.1 G5: the view's capture-phase click
@@ -236,8 +278,12 @@ impl Inner {
     /// ED-10: a plain click on a link that isn't active follows it; a click
     /// on an active one just places the cursor. ED-06: in Show Markdown
     /// Syntax mode a plain click always places the cursor. Ctrl+click and
     /// middle-click open in a new window (WIN-01) wherever the cursor is.
+    ///
+    /// A tag is the same, except that it opens the tag filter (NAV-06) in
+    /// this window, so Ctrl+click and a middle click open the filter too,
+    /// active or not, rather than paste or toggle the selection.
     pub(super) fn link_pressed(
         &self,
         button: u32,
         mods: gdk::ModifierType,
@@ -247,17 +293,25 @@ impl Inner {
         *self.press.borrow_mut() = None;
         if !matches!(button, 1 | 2) || mods.contains(gdk::ModifierType::SHIFT_MASK) {
             return false;
         }
-        let Some(link) = self.link_at(x, y) else {
-            return false;
+        let target = match self.link_at(x, y) {
+            Some(link) => Target::Link(link),
+            None => match self.tag_at(x, y) {
+                Some(tag) => Target::Tag(tag),
+                None => return false,
+            },
+        };
+        let range = match &target {
+            Target::Link(l) => l.range,
+            Target::Tag(t) => t.range,
         };
         let new_window = button == 2 || mods.contains(gdk::ModifierType::CONTROL_MASK);
-        if !new_window && (self.state.borrow().raw || self.link_active(&link)) {
+        if !new_window && (self.state.borrow().raw || self.is_active(range)) {
             return false;
         }
         *self.press.borrow_mut() = Some(Press {
-            link,
+            target,
             button,
             new_window,
         });
         new_window
@@ -281,9 +335,12 @@ impl Inner {
             && (d.0 - u.0).hypot(d.1 - u.1) > CLICK_SLOP
         {
             return;
         }
-        self.follow(press.link, press.new_window);
+        match press.target {
+            Target::Link(link) => self.follow(link, press.new_window),
+            Target::Tag(tag) => self.show_tag(tag.name),
+        };
     }
 
     /// Report `link` as followed. False if nobody listens.
     fn follow(&self, link: LinkRef, new_window: bool) -> bool {
@@ -296,11 +353,24 @@ impl Inner {
             None => false,
         }
     }
 
+    /// NAV-06: report `name` as a tag to filter by. False if nobody listens.
+    fn show_tag(&self, name: String) -> bool {
+        let handler = self.on_tag.borrow().clone();
+        match handler {
+            Some(f) => {
+                f(name);
+                true
+            }
+            None => false,
+        }
+    }
+
     /// ED-10: Alt+Enter (and Ctrl+Alt+Enter, `new_window`) follows the link
-    /// under the cursor. False when the cursor isn't in one, and the key
-    /// goes on.
+    /// under the cursor, or opens the filter for the tag there (both keys:
+    /// a tag has no new-window meaning). False when the cursor is in
+    /// neither, and the key goes on.
     pub(super) fn follow_at_cursor(&self, new_window: bool) -> bool {
         self.reparse_if_stale();
         let at = to_pos(&self.buffer.iter_at_mark(&self.buffer.get_insert()));
         let link = {
@@ -317,12 +387,20 @@ impl Inner {
                     )
                 })
                 .cloned()
         };
-        match link {
-            Some(l) => self.follow(l, new_window),
-            None => false,
+        if let Some(l) = link {
+            return self.follow(l, new_window);
         }
+        let tag = {
+            let st = self.state.borrow();
+            st.index
+                .tags(&st.model, at.line, at.line)
+                .map(|i| &st.model.tags[i])
+                .find(|t| t.range.contains_inclusive(at))
+                .map(|t| t.name.clone())
+        };
+        tag.is_some_and(|name| self.show_tag(name))
     }
 
     /// LINK-01: put the cursor on the heading `wanted` names and scroll to
     /// it. False if the note has no such heading.
@@ -382,8 +460,14 @@ impl LiveEditor {
     pub fn connect_follow(&self, f: impl Fn(Follow) + 'static) {
         *self.inner.on_follow.borrow_mut() = Some(Rc::new(f));
     }
 
+    /// ED-10, NAV-06: called with a tag's name (no `#`) when the user clicks
+    /// it or presses Alt+Enter in it.
+    pub fn connect_tag(&self, f: impl Fn(String) + 'static) {
+        *self.inner.on_tag.borrow_mut() = Some(Rc::new(f));
+    }
+
     /// LINK-01: scroll to the heading `wanted` and put the cursor on it.
     pub fn go_to_heading(&self, wanted: &str) -> bool {
         self.inner.go_to_heading(wanted)
     }
@@ -437,8 +521,40 @@ impl LiveEditor {
             })
             .collect()
     }
 
+    /// For tests: the pill tag drawn at (x, y) in widget coordinates.
+    pub fn tag_at(&self, x: f64, y: f64) -> Option<TagRef> {
+        self.inner.tag_at(x, y)
+    }
+
+    /// For tests: each visible pill tag, with its first display piece in
+    /// widget coordinates: (left, right, centre y), the pill's padding
+    /// left out.
+    pub fn tag_pieces(&self) -> Vec<(TagRef, (f64, f64, f64))> {
+        let inner = &self.inner;
+        inner.reparse_if_stale();
+        let (first, last) = inner.view.visible_lines();
+        let st = inner.state.borrow();
+        st.index
+            .tags(&st.model, first, last)
+            .map(|i| &st.model.tags[i])
+            .filter_map(|t| {
+                let (a, x2, ..) = inner.view.pill_segments(t.range).into_iter().next()?;
+                let y = a.y() + a.height() / 2;
+                let (left, y) =
+                    inner
+                        .view
+                        .buffer_to_window_coords(gtk::TextWindowType::Widget, a.x(), y);
+                let (right, _) =
+                    inner
+                        .view
+                        .buffer_to_window_coords(gtk::TextWindowType::Widget, x2, 0);
+                Some((t.clone(), (left as f64, right as f64, y as f64)))
+            })
+            .collect()
+    }
+
     /// For tests: which wikilinks (by target) have the unresolved style.
     pub fn unresolved_targets(&self) -> Vec<String> {
         let st = self.inner.state.borrow();
         st.index
```

- [x] **Step 5: The editor's tag handler slot (`crates/burrow/src/editor/mod.rs`)**

```diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index 7e0bcc1..57d38a4 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -150,8 +150,10 @@ struct Inner {
     /// Where each image source was found, kept the same way.
     image_located: RefCell<HashMap<burrow_core::markdown::ImageSource, images::Located>>,
     /// ED-10: called when a link is followed.
     on_follow: RefCell<Option<links::FollowHandler>>,
+    /// NAV-06: where a clicked tag goes (`LiveEditor::connect_tag`).
+    on_tag: RefCell<Option<links::TagHandler>>,
     /// A press on a link that its release will follow (ED-10).
     press: RefCell<Option<links::Press>>,
     /// Where the last button went down, on the surface, to tell a click
     /// from a drag.
@@ -246,8 +248,9 @@ impl LiveEditor {
             image_resolver: RefCell::default(),
             link_states: RefCell::default(),
             image_located: RefCell::default(),
             on_follow: RefCell::default(),
+            on_tag: RefCell::default(),
             press: RefCell::default(),
             press_at: Cell::new(None),
             complete,
             on_front_matter: RefCell::new(None),
```

- [x] **Step 6: A click on a value's text (`crates/burrow/src/properties/links.rs`)**

```diff
diff --git a/crates/burrow/src/properties/links.rs b/crates/burrow/src/properties/links.rs
index 6c1b7ad..5e01f01 100644
--- a/crates/burrow/src/properties/links.rs
+++ b/crates/burrow/src/properties/links.rs
@@ -227,23 +227,34 @@ impl LinkText {
     pub fn has_links(&self) -> bool {
         !self.imp().links.borrow().is_empty()
     }
 
-    /// The link drawn at `x`, `y` (this widget's coordinates).
-    pub fn link_at(&self, x: f64, y: f64) -> Option<ValueLink> {
-        let imp = self.imp();
-        if imp.links.borrow().is_empty() {
-            return None;
-        }
+    /// The byte of the label's text drawn at `x`, `y` (this widget's
+    /// coordinates), if a character is drawn there.
+    fn index_at(&self, x: f64, y: f64) -> Option<usize> {
         let label = self.label();
         let p = self.compute_point(&label, &graphene::Point::new(x as f32, y as f32))?;
         let (ox, oy) = label.layout_offsets();
         let scale = pango::SCALE as f32;
         let (inside, index, _) = label.layout().xy_to_index(
             ((p.x() - ox as f32) * scale) as i32,
             ((p.y() - oy as f32) * scale) as i32,
         );
-        let index = usize::try_from(index).ok().filter(|_| inside)?;
+        usize::try_from(index).ok().filter(|_| inside)
+    }
+
+    /// Whether `x`, `y` (this widget's coordinates) is on the text itself.
+    pub fn text_at(&self, x: f64, y: f64) -> bool {
+        self.index_at(x, y).is_some()
+    }
+
+    /// The link drawn at `x`, `y` (this widget's coordinates).
+    pub fn link_at(&self, x: f64, y: f64) -> Option<ValueLink> {
+        let imp = self.imp();
+        if imp.links.borrow().is_empty() {
+            return None;
+        }
+        let index = self.index_at(x, y)?;
         imp.links
             .borrow()
             .iter()
             .find(|(l, _)| l.shown.contains(&index))
@@ -309,5 +320,55 @@ impl LinkText {
             }
         });
         self.add_controller(motion);
     }
+
+    /// NAV-06 (§20): a click on the text itself (a tag chip's name) runs
+    /// `on_click`, with any button that would follow a link: a tag has no
+    /// new-window meaning. A press beside the text goes on to the widgets
+    /// underneath (the chip, which takes focus).
+    pub fn connect_text_click(&self, on_click: impl Fn() + 'static) {
+        let click = gtk::GestureClick::new();
+        click.set_button(0);
+        click.set_propagation_phase(gtk::PropagationPhase::Capture);
+        let down: std::rc::Rc<std::cell::Cell<Option<(f64, f64)>>> = Default::default();
+        let d = down.clone();
+        click.connect_pressed(move |g, _, x, y| {
+            let Some(me) = g.widget().and_downcast::<LinkText>() else {
+                return;
+            };
+            let button = g.current_button();
+            let ours = matches!(button, gdk::BUTTON_PRIMARY | gdk::BUTTON_MIDDLE);
+            if ours && me.text_at(x, y) {
+                g.set_state(gtk::EventSequenceState::Claimed);
+                d.set(Some((x, y)));
+            } else {
+                d.set(None);
+            }
+        });
+        let d = down.clone();
+        click.connect_released(move |g, n_press, x, y| {
+            let Some(me) = g.widget().and_downcast::<LinkText>() else {
+                return;
+            };
+            let Some((px, py)) = d.take() else { return };
+            // The second click of a double click opens nothing more.
+            if n_press == 1 && (x - px).hypot(y - py) <= CLICK_SLOP && me.text_at(x, y) {
+                on_click();
+            }
+        });
+        click.connect_cancel(move |_, _| down.set(None));
+        self.add_controller(click);
+        let motion = gtk::EventControllerMotion::new();
+        motion.connect_motion(|m, x, y| {
+            if let Some(me) = m.widget().and_downcast::<LinkText>() {
+                me.set_cursor_from_name(me.text_at(x, y).then_some("pointer"));
+            }
+        });
+        motion.connect_leave(|m| {
+            if let Some(w) = m.widget() {
+                w.set_cursor_from_name(None);
+            }
+        });
+        self.add_controller(motion);
+    }
 }
```

- [x] **Step 7: `Lookup::tag`, `Host::tag`, `links` crate-visible (`crates/burrow/src/properties/mod.rs`)**

```diff
diff --git a/crates/burrow/src/properties/mod.rs b/crates/burrow/src/properties/mod.rs
index 261a160..5f9cadf 100644
--- a/crates/burrow/src/properties/mod.rs
+++ b/crates/burrow/src/properties/mod.rs
@@ -8,9 +8,9 @@ mod date;
 mod dates;
 pub mod display;
 mod editors;
 mod link_entry;
-mod links;
+pub(crate) mod links;
 mod rename;
 mod row;
 mod suggest;
 mod types_menu;
@@ -171,8 +171,11 @@ pub struct Lookup {
     /// `None` until the index is built: no suggestions then.
     pub values: ValuesFn,
     /// ED-10: the user followed a link in a value.
     pub follow: Box<dyn Fn(Follow)>,
+    /// NAV-06 (§20): the user clicked a tag chip's name, or pressed Enter
+    /// on a focused tag chip: the tag (no `#`) to filter by.
+    pub tag: Box<dyn Fn(String)>,
     /// PROP-04: the property names the vault uses, for Add property's
     /// suggestions. Empty until the index is built.
     pub names: Box<dyn Fn() -> Vec<PropertyName>>,
     /// PROP-03: the type stored for a key.
@@ -341,8 +344,16 @@ impl Host {
     pub(crate) fn values(&self, key: &str) -> Option<Vec<(String, usize)>> {
         self.lookup().and_then(|l| (l.values)(key))
     }
 
+    /// NAV-06: open the tag filter for `tag`, as a click on a tag in the
+    /// body does.
+    pub(crate) fn tag(&self, tag: &str) {
+        if let Some(lookup) = self.lookup() {
+            (lookup.tag)(tag.to_string());
+        }
+    }
+
     /// ED-10: follow a link in a value, as a click in the body does.
     pub(crate) fn follow(&self, link: &ValueLink, new_window: bool) {
         let Some(lookup) = self.lookup() else { return };
         let at = Pos::new(0, 0);
```

- [x] **Step 8: Tag chips open the filter (`crates/burrow/src/properties/chips.rs`)**

```diff
diff --git a/crates/burrow/src/properties/chips.rs b/crates/burrow/src/properties/chips.rs
index 4fa98ae..b3f5bee 100644
--- a/crates/burrow/src/properties/chips.rs
+++ b/crates/burrow/src/properties/chips.rs
@@ -8,8 +8,11 @@
 //! and recipient entries: the row is one Tab stop, the entry. Left at the
 //! entry's start, or Backspace in the empty entry, moves to the last chip;
 //! Left and Right move between chips and back to the entry; Backspace or
 //! Delete on a chip removes it. Tab and Shift+Tab leave the row.
+//!
+//! A tag chip opens the tag filter (NAV-06, §20): a click on its name, or
+//! Enter while it has focus. A click beside the name selects the chip.
 
 use super::display::{RowModel, ValueLink};
 use super::editors::{Commit, flatten};
 use super::link_entry::{EntryLinks, KeyOutcome};
@@ -184,18 +187,24 @@ glib::wrapper! {
         @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
 }
 
 impl Chip {
-    fn new(shown: &str, resolves: &dyn Fn(&str) -> bool) -> Self {
+    /// A chip showing `shown`. A tag chip (`tag`) shows its name as plain
+    /// text: a tag is a name, not a link.
+    fn new(shown: &str, resolves: &dyn Fn(&str) -> bool, tag: bool) -> Self {
         let chip: Self = glib::Object::builder()
             .property("accessible-role", gtk::AccessibleRole::ListItem)
             .property("focusable", true)
             .build();
         chip.add_css_class("property-chip");
         let text = LinkText::new();
         let label = text.label();
         label.set_ellipsize(pango::EllipsizeMode::End);
-        text.set_value(shown, resolves);
+        if tag {
+            text.set_plain(shown);
+        } else {
+            text.set_value(shown, resolves);
+        }
         text.set_parent(&chip);
         // Outside `view!`: xgettext skips a macro called by its path (§15).
         let remove_label = gettext_f("Remove “{item}”", &[("item", &label.label())]);
         relm4::view! {
@@ -211,9 +220,11 @@ impl Chip {
             }
         }
         remove.set_parent(&chip);
         // What the chip's keys do, since a list item doesn't say (M4).
-        let keys = if text.has_links() {
+        let keys = if tag {
+            gettext("Tag. Press Enter to show its notes, or Delete to remove it.")
+        } else if text.has_links() {
             gettext("Link. Press Enter to open it, or Delete to remove it.")
         } else {
             gettext("Press Delete to remove it.")
         };
@@ -523,11 +534,12 @@ impl ChipState {
         let resolves = |t: &str| host.resolves(t);
         let items = self.items.borrow().clone();
         let mut chips = Vec::with_capacity(items.len());
         for item in &items {
-            let chip = Chip::new(chip_text(item, self.tags), &resolves);
+            let shown = chip_text(item, self.tags);
+            let chip = Chip::new(shown, &resolves, self.tags);
             self.wrap.insert_child_after(&chip, chips.last());
-            self.connect_chip(&chip);
+            self.connect_chip(&chip, shown);
             chips.push(chip);
         }
         *self.chips.borrow_mut() = chips;
         self.sync_width();
@@ -535,9 +547,10 @@ impl ChipState {
             self.entry.grab_focus_without_selecting();
         }
     }
 
-    fn connect_chip(self: &Rc<Self>, chip: &Chip) {
+    /// `shown` is the chip's text: for a tag chip, the tag.
+    fn connect_chip(self: &Rc<Self>, chip: &Chip, shown: &str) {
         let weak = Rc::downgrade(self);
         chip.remove_button().connect_clicked(move |b| {
             let Some(st) = weak.upgrade() else { return };
             let chip = b.parent().and_downcast::<Chip>();
@@ -545,11 +558,17 @@ impl ChipState {
                 st.remove(at);
             }
         });
         let host = self.host.clone();
-        chip.text().connect_follow(move |link, new_window| {
-            host.follow(link, new_window);
-        });
+        if self.tags {
+            let tag = shown.to_string();
+            chip.text().connect_text_click(move || host.tag(&tag));
+        } else {
+            chip.text().connect_follow(move |link, new_window| {
+                host.follow(link, new_window);
+            });
+        }
+        let tag = self.tags.then(|| shown.to_string());
         let keys = gtk::EventControllerKey::new();
         let weak = Rc::downgrade(self);
         keys.connect_key_pressed(move |ctl, key, _, mods| {
             let (Some(st), Some(chip)) = (weak.upgrade(), ctl.widget().and_downcast::<Chip>())
@@ -582,8 +601,12 @@ impl ChipState {
                 }
                 gdk::Key::Escape if !ctrl => {
                     st.entry.grab_focus_without_selecting();
                 }
+                // NAV-06 (§20): Enter on a tag chip opens the tag filter.
+                gdk::Key::Return | gdk::Key::KP_Enter if tag.is_some() => {
+                    st.host.tag(tag.as_deref().unwrap_or_default());
+                }
                 // ED-10's keyboard follow, for a chip that is a link.
                 gdk::Key::Return | gdk::Key::KP_Enter => {
                     let link: Option<ValueLink> = chip.text().first_link();
                     match link {
@@ -964,9 +987,10 @@ fn commit_after_focus_change(field: Weak<ChipState>) {
         glib::ControlFlow::Break
     });
 }
 
-/// Chips for a list on a note that can't be edited: links still open.
+/// Chips for a list on a note that can't be edited: links still open, and
+/// a tag chip's name opens the tag filter (NAV-06).
 pub fn display_chips(items: &[String], tags: bool, host: &Host) -> adw::WrapBox {
     relm4::view! {
         wrap = adw::WrapBox {
             set_child_spacing: 6,
@@ -978,12 +1002,19 @@ pub fn display_chips(items: &[String], tags: bool, host: &Host) -> adw::WrapBox
     let resolves = |t: &str| host.resolves(t);
     for item in items {
         let text = LinkText::new();
         text.label().set_ellipsize(pango::EllipsizeMode::End);
-        text.set_value(chip_text(item, tags), &resolves);
+        let shown = chip_text(item, tags);
         text.add_css_class("property-chip");
         let h = host.clone();
-        text.connect_follow(move |link, new_window| h.follow(link, new_window));
+        if tags {
+            text.set_plain(shown);
+            let tag = shown.to_string();
+            text.connect_text_click(move || h.tag(&tag));
+        } else {
+            text.set_value(shown, &resolves);
+            text.connect_follow(move |link, new_window| h.follow(link, new_window));
+        }
         wrap.append(&text);
     }
     wrap
 }
```

- [x] **Step 9: `Pane::connect_tag` (`crates/burrow/src/app/window/pane.rs`)**

```diff
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index d428062..895e348 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -346,11 +346,15 @@ pub struct Pane {
     note_folder: NoteFolder,
     /// Where a link followed in a property value goes (ED-10): the window's
     /// handler, once `connect_follow` gives it.
     follow: FollowSlot,
+    /// Where a tag clicked in a property value goes (NAV-06): the window's
+    /// handler, once `connect_tag` gives it.
+    tag: TagSlot,
 }
 
 type FollowSlot = Rc<RefCell<Option<Rc<dyn Fn(Follow)>>>>;
+type TagSlot = Rc<RefCell<Option<Rc<dyn Fn(String)>>>>;
 
 impl Drop for Pane {
     fn drop(&mut self) {
         self.hooks.borrow_mut().disconnect();
@@ -468,14 +472,16 @@ fn install_property_lookup(
     block: &PropertiesBlock,
     vault: &Vault,
     from: &Rc<RefCell<PathBuf>>,
     follow: &FollowSlot,
+    tag: &TagSlot,
     folder: &NoteFolder,
 ) {
     let (w1, n1) = (vault.downgrade(), from.clone());
     let w2 = vault.downgrade();
     let (w3, w4, w5) = (vault.downgrade(), vault.downgrade(), vault.downgrade());
     let slot = follow.clone();
+    let tag_slot = tag.clone();
     block.set_lookup(Lookup {
         resolves: Box::new(move |target| {
             let Some(vault) = w1.upgrade() else {
                 return true;
@@ -497,8 +503,14 @@ fn install_property_lookup(
             if let Some(h) = handler {
                 h(f);
             }
         }),
+        tag: Box::new(move |name| {
+            let handler = tag_slot.borrow().clone();
+            if let Some(h) = handler {
+                h(name);
+            }
+        }),
         names: Box::new(move || {
             let vault = w3.upgrade();
             vault
                 .and_then(|v| v.with_index(|ix| ix.property_names()))
@@ -588,8 +600,9 @@ impl Pane {
         let raw = Rc::new(Cell::new(raw));
         let link_from = Rc::new(RefCell::new(rel.to_path_buf()));
         let note_folder = NoteFolder::default();
         let follow = FollowSlot::default();
+        let tag = TagSlot::default();
         let search = Rc::new(RefCell::new(SearchHits::default()));
 
         // The text area. A fresh editor, empty until the first paint.
         let (body, view): (Body, gtk::TextView) = match opened.read_only {
@@ -647,9 +660,9 @@ impl Pane {
                 block.show(parsed, &|key| stored_type(&w, key));
                 margin.sync_top_margin_for(parsed);
             });
             let on_toast: Rc<dyn Fn(String)> = Rc::new(on_toast);
-            install_property_lookup(&properties, vault, &link_from, &follow, &note_folder);
+            install_property_lookup(&properties, vault, &link_from, &follow, &tag, &note_folder);
             properties.set_title_widget(header.title());
             // Weak: the header holds this handler, and the block lives in it.
             let block = properties.downgrade();
             header.connect_active(move |on| {
@@ -735,8 +748,9 @@ impl Pane {
             retitle: None,
             hooks: Rc::new(RefCell::new(LoadHooks::default())),
             note_folder,
             follow,
+            tag,
         };
         pane.defer_load(opened, t0);
         Ok(pane)
     }
@@ -810,8 +824,19 @@ impl Pane {
             e.connect_follow(move |link| f(link));
         }
     }
 
+    /// NAV-06: `f` runs with a tag's name when the user clicks a tag in the
+    /// note's text or a tag chip, or presses Alt+Enter in a tag (ED-10,
+    /// §20).
+    pub fn connect_tag(&self, f: impl Fn(String) + 'static) {
+        let f: Rc<dyn Fn(String)> = Rc::new(f);
+        *self.tag.borrow_mut() = Some(f.clone());
+        if let Body::Live(e) = &self.body {
+            e.connect_tag(move |name| f(name));
+        }
+    }
+
     /// NOTE-02: `f` says where a note made from the autocomplete goes.
     pub fn set_note_folder(&self, f: impl Fn() -> PathBuf + 'static) {
         *self.note_folder.borrow_mut() = Some(Box::new(f));
     }
```

- [x] **Step 10: Register the module (`crates/burrow/src/app/mod.rs`)**

```diff
diff --git a/crates/burrow/src/app/mod.rs b/crates/burrow/src/app/mod.rs
index a0b5674..d811182 100644
--- a/crates/burrow/src/app/mod.rs
+++ b/crates/burrow/src/app/mod.rs
@@ -14,8 +14,9 @@ pub mod search_service;
 pub mod search_view;
 pub mod sidebar;
 pub mod suggest;
 pub mod switcher;
+pub mod tag_view;
 pub mod vault;
 pub mod vault_index;
 pub mod welcome;
 pub mod window;
```

- [x] **Step 11: `key_mods`, a shared `title_of` (`crates/burrow/src/app/search_view.rs`)**

```diff
diff --git a/crates/burrow/src/app/search_view.rs b/crates/burrow/src/app/search_view.rs
index 5810758..b399349 100644
--- a/crates/burrow/src/app/search_view.rs
+++ b/crates/burrow/src/app/search_view.rs
@@ -116,16 +116,29 @@ pub fn shown(snippet: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize
     let (text, ranges) = plain(snippet, ranges);
     shorten(&text, &ranges, SNIPPET_CHARS)
 }
 
+/// A key's modifiers that count: Caps Lock (and Num Lock) don't.
+pub(crate) fn key_mods(mods: gdk::ModifierType) -> gdk::ModifierType {
+    // GTK's default modifier mask (`accelerator_get_default_mod_mask`),
+    // spelled out so it needs no initialised GTK.
+    use gdk::ModifierType as M;
+    mods & (M::SHIFT_MASK
+        | M::CONTROL_MASK
+        | M::ALT_MASK
+        | M::SUPER_MASK
+        | M::HYPER_MASK
+        | M::META_MASK)
+}
+
 /// The folder a result names: its vault-relative folder, empty at the root.
 fn folder_of(path: &Path) -> String {
     path.parent()
         .map(|p| p.to_string_lossy().into_owned())
         .unwrap_or_default()
 }
 
-fn title_of(path: &Path) -> String {
+pub(crate) fn title_of(path: &Path) -> String {
     path.file_stem()
         .map(|s| s.to_string_lossy().into_owned())
         .unwrap_or_default()
 }
@@ -806,8 +819,9 @@ impl Component for SearchView {
             // capture phase sees it before the entry does.
             add_controller = gtk::EventControllerKey {
                 set_propagation_phase: gtk::PropagationPhase::Capture,
                 connect_key_pressed[sender] => move |_, key, _, mods| {
+                    let mods = key_mods(mods);
                     if key == gdk::Key::Escape && mods.is_empty() {
                         sender.output(SearchOut::Close).ok();
                         return glib::Propagation::Stop;
                     }
@@ -829,8 +843,9 @@ impl Component for SearchView {
                 },
                 add_controller = gtk::EventControllerKey {
                     set_propagation_phase: gtk::PropagationPhase::Capture,
                     connect_key_pressed[sender] => move |_, key, _, mods| {
+                        let mods = key_mods(mods);
                         let enter = matches!(
                             key,
                             gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                         );
@@ -894,8 +909,9 @@ impl Component for SearchView {
                             // back to the entry.
                             add_controller = gtk::EventControllerKey {
                                 set_propagation_phase: gtk::PropagationPhase::Capture,
                                 connect_key_pressed[sender, selection] => move |_, key, _, mods| {
+                                    let mods = key_mods(mods);
                                     let enter = matches!(
                                         key,
                                         gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
                                     );
@@ -1253,8 +1269,18 @@ mod tests {
         assert_eq!(caption(3, 1), "3 results in 1 note");
         assert_eq!(caption(198_157, 4970), "198157 results in 4970 notes");
     }
 
+    #[test]
+    fn caps_lock_is_not_a_modifier() {
+        let lock = gdk::ModifierType::LOCK_MASK;
+        assert!(key_mods(lock).is_empty());
+        assert_eq!(
+            key_mods(lock | gdk::ModifierType::SHIFT_MASK),
+            gdk::ModifierType::SHIFT_MASK
+        );
+    }
+
     #[test]
     fn rows_are_spoken_with_their_note() {
         let r = rows(&results());
         assert_eq!(spoken(&r[0]), "Restic");
```

- [x] **Step 12: The shared tag list (`Vault::tags`) (`crates/burrow/src/app/vault.rs`)**

```diff
diff --git a/crates/burrow/src/app/vault.rs b/crates/burrow/src/app/vault.rs
index 2996c18..9cb72a7 100644
--- a/crates/burrow/src/app/vault.rs
+++ b/crates/burrow/src/app/vault.rs
@@ -273,8 +273,12 @@ struct Inner {
     /// Re-read batches on a worker that haven't come back.
     reads_in_flight: usize,
     /// Bumped whenever what links resolve against changes (LINK-05).
     catalog_gen: u64,
+    /// NAV-01: the Tags section's list (`Vault::tags`), and each note's
+    /// tags when it was made, to tell whether a change touched any.
+    tags_list: Option<Rc<Vec<(String, usize)>>>,
+    tags_seen: HashMap<PathBuf, Vec<String>>,
     /// A restyle is already scheduled.
     restyle_pending: bool,
     /// An `IndexChanged` is already scheduled (LINK-03).
     index_pending: bool,
@@ -384,8 +388,10 @@ impl Vault {
             index_reads: BTreeSet::new(),
             clock: vix::Clock::default(),
             reads_in_flight: 0,
             catalog_gen: 0,
+            tags_list: None,
+            tags_seen: HashMap::new(),
             restyle_pending: false,
             index_pending: false,
             index_touched: BTreeSet::new(),
             moving: None,
@@ -1054,8 +1060,41 @@ impl Vault {
     pub fn with_index<R>(&self, f: impl FnOnce(&Index) -> R) -> Option<R> {
         self.0.borrow().index.index().map(f)
     }
 
+    /// NAV-01: the vault's tags with how many notes carry each
+    /// (`Index::tags`), or `None` while there is no index. The list is made
+    /// again only when a note's tags changed: `changed` names the notes an
+    /// index change touched (`None`: anything may have, after a build).
+    /// Every window shares it, so an autosave that touches no tag costs a
+    /// lookup per changed note, not a walk over the vault's tags.
+    pub fn tags(&self, changed: Option<&[PathBuf]>) -> Option<Rc<Vec<(String, usize)>>> {
+        let mut b = self.0.borrow_mut();
+        let b = &mut *b;
+        let Some(ix) = b.index.index() else {
+            b.tags_list = None;
+            b.tags_seen.clear();
+            return None;
+        };
+        let now = |p: &Path| ix.note(p).map_or(&[][..], |n| &n.tags[..]);
+        let stale = match (changed, &b.tags_list) {
+            (Some(paths), Some(_)) => paths
+                .iter()
+                .any(|p| b.tags_seen.get(p).map_or(&[][..], |v| &v[..]) != now(p)),
+            _ => true,
+        };
+        if stale {
+            b.tags_seen = ix
+                .catalog()
+                .notes()
+                .filter(|p| !now(p).is_empty())
+                .map(|p| (p.to_path_buf(), now(p).to_vec()))
+                .collect();
+            b.tags_list = Some(Rc::new(ix.tags()));
+        }
+        b.tags_list.clone()
+    }
+
     /// Bumped whenever what links resolve against changes: a file came, went
     /// or moved, a note's aliases or headings changed, or the index just
     /// became ready (LINK-05).
     pub fn catalog_generation(&self) -> u64 {
@@ -3720,8 +3759,32 @@ mod tests {
             ]
         );
     }
 
+    #[test]
+    fn the_tag_list_is_made_again_only_when_a_change_touched_tags() {
+        let dir = tempfile::tempdir().unwrap();
+        write(dir.path(), "a.md", "#proj");
+        write(dir.path(), "b.md", "plain");
+        let v = vault_in(dir.path());
+        // No index yet: no list.
+        assert!(v.tags(None).is_none());
+        finish_build(&v);
+        let first = v.tags(None).unwrap();
+        assert_eq!(*first, [("proj".to_string(), 1)]);
+        // A save that touched no tag: the same list, not made again.
+        v.note_saved(Path::new("b.md"), "still plain");
+        let same = v.tags(Some(&[PathBuf::from("b.md")])).unwrap();
+        assert!(Rc::ptr_eq(&first, &same));
+        // A save that added one: a new list.
+        v.note_saved(Path::new("b.md"), "now #proj and #new");
+        let next = v.tags(Some(&[PathBuf::from("b.md")])).unwrap();
+        assert_eq!(*next, [("new".to_string(), 1), ("proj".to_string(), 2)]);
+        // Another window asking about the same change shares it.
+        let shared = v.tags(Some(&[PathBuf::from("b.md")])).unwrap();
+        assert!(Rc::ptr_eq(&next, &shared));
+    }
+
     #[test]
     fn a_rescan_reads_the_text_again_and_a_closed_vault_answers_nothing() {
         let dir = tempfile::tempdir().unwrap();
         write(dir.path(), "a.md", "apple");
```

- [x] **Step 13: The Tags section in the tree's list (`crates/burrow/src/app/sidebar.rs`)**

```diff
diff --git a/crates/burrow/src/app/sidebar.rs b/crates/burrow/src/app/sidebar.rs
index fc9a0c0..c2d02f1 100644
--- a/crates/burrow/src/app/sidebar.rs
+++ b/crates/burrow/src/app/sidebar.rs
@@ -5,10 +5,17 @@
 //!   then natural order). One store is shared by every window of the vault,
 //!   so a file that appears is inserted once and every window shows it.
 //! - [`Sidebar`] is one window's view of it: a `gtk::ListView` over its own
 //!   `gtk::TreeListModel`, so expansion and selection are per window.
+//! - The Tags section (NAV-01, A1) is the same list's second section: a
+//!   `gtk::FlattenListModel` of the tree's rows, then a "Tags" heading item
+//!   and one item per tag (`tag_view::TagEntry`). The tree's rows keep
+//!   their positions (they come first), so every position the tree code
+//!   uses is the list's; and the tags scroll with the tree, in one list
+//!   that stays virtualized.
 
 use super::context_menu::{self, menu_anchor, popup_menu};
+use super::tag_view::{self, TagEntry};
 use crate::i18n::gettext;
 use burrow_core::vault::{self, Entry, EntryKind};
 use relm4::gtk::glib::subclass::prelude::*;
 use relm4::gtk::prelude::*;
@@ -395,8 +402,11 @@ pub enum SidebarEvent {
     ExpandedChanged,
     /// Delete with the tree focused (NAV-03): move the row's note or folder
     /// to the trash (NOTE-07).
     Trash(PathBuf),
+    /// NAV-06: a Tags section row was clicked, or Enter pressed on it: the
+    /// tag filter for this tag.
+    Tag(String),
 }
 
 type Handler = Rc<dyn Fn(SidebarEvent)>;
 
@@ -711,19 +721,55 @@ fn expander_at(list: &gtk::ListView, x: f64, y: f64) -> Option<gtk::TreeExpander
         w = parent;
     }
 }
 
-/// Whether `y` (in `list`'s coordinates) is in the empty space below the
-/// tree's last row: the vault root's drop area and menu (NOTE-06, NAV-02).
-/// The gaps between the rows and beside them are not, so a drag crossing
-/// them doesn't light the root up for a moment. A tree longer than the list
-/// has no empty space on show.
+/// Whether `y` is the vault root's: in `strip` (top, bottom: the band
+/// between the tree and the Tags heading) or at or below `end` (the bottom
+/// of the list's last row, when it is on show).
+fn in_root_area(y: f64, strip: Option<(f64, f64)>, end: Option<f64>) -> bool {
+    strip.is_some_and(|(top, bottom)| y >= top && y < bottom) || end.is_some_and(|e| e <= y)
+}
+
+/// Whether `y` (in `list`'s coordinates) is the sidebar's empty space: the
+/// vault root's drop area and menu (NOTE-06, NAV-02). That is the space
+/// below the list's last row and, with tags shown, the strip above the Tags
+/// heading (at least a row tall, `style.css`), so the root stays in reach
+/// however many tags there are (Ben). The gaps between the rows and beside
+/// them are not, so a drag crossing them doesn't light the root up for a
+/// moment. A list longer than the sidebar has no space below it on show.
 fn below_rows(
     list: &gtk::ListView,
     model: &gtk::TreeListModel,
     bound: &RefCell<HashMap<usize, Bound>>,
+    tags: &Tags,
     y: f64,
 ) -> bool {
+    // The Tags section is below the tree: the empty space is below its last
+    // row (a tag row is no folder's), and above its heading.
+    let shown = tags.store.n_items();
+    if shown > 0 {
+        let first = model.n_items();
+        let last = first + shown - 1;
+        // A bound item's child and its list row, if mapped (§6.1 G22: a
+        // mapped child's row is in the list).
+        let at = |pos: u32| {
+            tags.bound.borrow().values().find_map(|li| {
+                let li = li.upgrade().filter(|li| li.position() == pos)?;
+                let child = li.child().filter(|c| c.is_mapped())?;
+                let row = child.parent()?;
+                Some((child, row))
+            })
+        };
+        let strip = at(first).and_then(|(label, row)| {
+            let top = row.compute_bounds(list)?.y();
+            let text = label.compute_bounds(list)?.y();
+            Some((f64::from(top), f64::from(text)))
+        });
+        let end = at(last)
+            .and_then(|(_, row)| row.compute_bounds(list))
+            .map(|b| f64::from(b.y() + b.height()));
+        return in_root_area(y, strip, end);
+    }
     let n = model.n_items();
     if n == 0 {
         return true;
     }
@@ -737,8 +783,136 @@ fn below_rows(
     row.compute_bounds(list)
         .is_some_and(|b| f64::from(b.y() + b.height()) <= y)
 }
 
+/// The Tags section (NAV-01): its items, after the tree's in the list, and
+/// the list items showing them while they are bound.
+#[derive(Clone)]
+struct Tags {
+    /// `glib::BoxedAnyObject`s holding `Option<TagEntry>`s: the heading
+    /// (`None`) first, then the tags; empty when there are no tags.
+    store: gio::ListStore,
+    bound: Rc<RefCell<HashMap<usize, glib::WeakRef<gtk::ListItem>>>>,
+    /// The list items whose row widget has the heading's mark.
+    marked: Marked,
+}
+
+type Marked = Rc<RefCell<HashMap<usize, glib::WeakRef<gtk::ListItem>>>>;
+
+impl Tags {
+    fn new() -> Tags {
+        Tags {
+            store: gio::ListStore::new::<glib::BoxedAnyObject>(),
+            bound: Rc::default(),
+            marked: Rc::default(),
+        }
+    }
+}
+
+/// What a Tags section item is: `Some(None)` for its heading,
+/// `Some(Some(tag))` for a tag's row; `None` for a tree row.
+fn tag_item(item: &glib::Object) -> Option<Option<TagEntry>> {
+    let obj = item.downcast_ref::<glib::BoxedAnyObject>()?;
+    let entry = obj.try_borrow::<Option<TagEntry>>().ok()?.clone();
+    Some(entry)
+}
+
+/// The tag a list item holds, if it is a tag's row.
+fn tag_entry(item: &glib::Object) -> Option<TagEntry> {
+    tag_item(item).flatten()
+}
+
+/// The CSS class on the list's row widget that holds the Tags heading: it
+/// takes no hover or press tint (`style.css`).
+const HEADING_ROW: &str = "tags-heading-row";
+
+/// Mark (or unmark) the list row widget holding `li`'s child as the Tags
+/// heading's, if that changed (`marked` holds the list items whose row has
+/// the mark). The row is touched from an idle, never inside `bind` (§6.1
+/// G22); by then the item may hold something else, so what it holds then
+/// decides.
+fn mark_heading_row(li: &gtk::ListItem, marked: &Marked) {
+    let key = li.as_ptr() as usize;
+    let heading = li.item().as_ref().and_then(tag_item) == Some(None);
+    // A key whose item went is stale (its address may be reused).
+    let has = marked
+        .borrow()
+        .get(&key)
+        .and_then(|w| w.upgrade())
+        .is_some_and(|m| &m == li);
+    if has == heading {
+        return;
+    }
+    let (weak, marked) = (li.downgrade(), marked.clone());
+    glib::idle_add_local_once(move || {
+        let Some(li) = weak.upgrade() else {
+            marked.borrow_mut().remove(&key);
+            return;
+        };
+        let weak = li.downgrade();
+        let heading = li.item().as_ref().and_then(tag_item) == Some(None);
+        // A mapped child's row is in the list, so `parent()` can't sink it
+        // (G22), whatever ran first. An unmapped one is marked when it is
+        // bound again.
+        let Some(row) = li
+            .child()
+            .filter(|c| c.is_mapped())
+            .and_then(|c| c.parent())
+        else {
+            return;
+        };
+        if heading {
+            row.add_css_class(HEADING_ROW);
+            marked.borrow_mut().insert(key, weak);
+        } else {
+            row.remove_css_class(HEADING_ROW);
+            marked.borrow_mut().remove(&key);
+        }
+    });
+}
+
+/// Show `entry` in `li`: a tag row (A1), made in place of the tree's
+/// expander if the item had one. It opens on a click, through the list's
+/// "activate" (`Sidebar::new`), as a tree row does.
+fn bind_tag(li: &gtk::ListItem, entry: &TagEntry) {
+    let row = match li.child().and_downcast::<gtk::Box>() {
+        Some(row) => row,
+        None => {
+            let row = tag_view::tag_row();
+            let click = gtk::GestureClick::new();
+            click.set_button(gtk::gdk::BUTTON_PRIMARY);
+            let weak = li.downgrade();
+            click.connect_released(move |g, n_press, _, _| {
+                let (Some(li), Some(w)) = (weak.upgrade(), g.widget()) else {
+                    return;
+                };
+                if n_press == 1 {
+                    w.activate_action("list.activate-item", Some(&li.position().to_variant()))
+                        .ok();
+                }
+            });
+            row.add_controller(click);
+            li.set_child(Some(&row));
+            row
+        }
+    };
+    tag_view::bind_tag_row(&row, entry);
+    li.set_accessible_label(&tag_view::spoken(entry));
+    li.set_selectable(true);
+    li.set_focusable(true);
+}
+
+/// Show the Tags heading in `li` (A1): a dim caption, which isn't a row
+/// to select, focus or click.
+fn bind_heading(li: &gtk::ListItem) {
+    if li.child().and_downcast::<gtk::Label>().is_none() {
+        li.set_child(Some(&tag_view::tags_heading()));
+    }
+    li.set_property("accessible-label", None::<String>);
+    li.set_selectable(false);
+    li.set_focusable(false);
+}
+
 /// What a bound list item holds on to until it is unbound.
 struct Bound {
     widget: glib::WeakRef<gtk::TreeExpander>,
     name: glib::Binding,
@@ -766,8 +940,10 @@ pub struct Sidebar {
     anchored: Rc<RefCell<Option<Anchored>>>,
     /// Set by `clear_selection`: the tree keeps no selection (whatever the
     /// window shows) until the user picks a row.
     cleared: Rc<std::cell::Cell<bool>>,
+    /// The Tags section under the tree.
+    tags: Tags,
 }
 
 /// A popover over the row showing `item`.
 struct Anchored {
@@ -861,9 +1037,15 @@ impl Sidebar {
         let on_event: Handler = Rc::new(on_event);
         let expanded = Rc::new(RefCell::new(expanded.clone()));
         let token = next_token();
         let model = new_model(store, token);
-        let selection = gtk::SingleSelection::new(Some(model.clone()));
+        // The tree's rows, then the Tags section's (see the module comment).
+        let tags = Tags::new();
+        let sections = gio::ListStore::new::<gio::ListModel>();
+        sections.append(&model);
+        sections.append(&tags.store);
+        let flat = gtk::FlattenListModel::new(Some(sections));
+        let selection = gtk::SingleSelection::new(Some(flat.clone()));
         selection.set_autoselect(false);
         selection.set_can_unselect(true);
         // Built over a full model it starts on the first row.
         selection.set_selected(gtk::INVALID_LIST_POSITION);
@@ -907,10 +1089,12 @@ impl Sidebar {
         };
         let (for_store, for_marks) = (store.clone(), marks.clone());
         let factory = gtk::SignalListItemFactory::new();
         let on = on_event.clone();
-        factory.connect_setup(move |_, li| {
-            let li = li.downcast_ref::<gtk::ListItem>().expect("list item");
+        // A tree row's widget. Every list item starts as one; one that shows
+        // a tag gets a tag row instead (bind), and one rebound to the tree
+        // gets an expander again.
+        let make_expander = Rc::new(move |li: &gtk::ListItem| {
             // The row's layout; bind finds the icon and label by position.
             relm4::view! {
                 ex = gtk::TreeExpander {
                     #[wrap(Some)]
@@ -982,15 +1166,39 @@ impl Sidebar {
             ex.add_controller(click);
             add_drag_and_drop(&ex, for_drag, for_store.clone(), for_marks.clone());
             li.set_child(Some(&ex));
         });
-        let (bound_b, record_b) = (bound.clone(), record.clone());
+        let make = make_expander.clone();
+        factory.connect_setup(move |_, li| {
+            make(li.downcast_ref::<gtk::ListItem>().expect("list item"));
+        });
+        let (bound_b, record_b, tags_b) = (bound.clone(), record.clone(), tags.clone());
         factory.connect_bind(move |_, li| {
             let li = li.downcast_ref::<gtk::ListItem>().expect("list item");
+            let key = li.as_ptr() as usize;
+            if let Some(tag) = li.item().as_ref().and_then(tag_item) {
+                match tag {
+                    Some(entry) => bind_tag(li, &entry),
+                    None => bind_heading(li),
+                }
+                mark_heading_row(li, &tags_b.marked);
+                tags_b.bound.borrow_mut().insert(key, li.downgrade());
+                return;
+            }
+            tags_b.bound.borrow_mut().remove(&key);
             let Some(row) = li.item().and_downcast::<gtk::TreeListRow>() else {
                 return;
             };
             let Some(item) = row_item(&row) else { return };
+            if li.child().and_downcast::<gtk::TreeExpander>().is_none() {
+                make_expander(li);
+            }
+            // A tag row's label must not stay on a tree row (bind_tag); the
+            // tree's rows are named by their label.
+            li.set_property("accessible-label", None::<String>);
+            li.set_selectable(true);
+            li.set_focusable(true);
+            mark_heading_row(li, &tags_b.marked);
             let ex = li
                 .child()
                 .and_downcast::<gtk::TreeExpander>()
                 .expect("expander");
@@ -1025,11 +1233,12 @@ impl Sidebar {
                     handler,
                 },
             );
         });
-        let (bound_u, anchored_u) = (bound.clone(), anchored.clone());
+        let (bound_u, anchored_u, tags_u) = (bound.clone(), anchored.clone(), tags.clone());
         factory.connect_unbind(move |_, li| {
             let li = li.downcast_ref::<gtk::ListItem>().expect("list item");
+            tags_u.bound.borrow_mut().remove(&(li.as_ptr() as usize));
             // The row a popover points at leaves its widget (scrolled away,
             // removed, moved by another window): the popover can't follow it
             // and would be left over another row, or hidden but still
             // parented. It goes (NAV-02).
@@ -1067,11 +1276,16 @@ impl Sidebar {
             .vexpand(true)
             .child(&list)
             .build();
 
-        // Enter and a click: GTK's "activate". A folder toggles, a note opens.
-        let (m, on) = (model.clone(), on_event.clone());
+        // Enter and a click: GTK's "activate". A folder toggles, a note opens,
+        // a tag opens its filter (NAV-06).
+        let (m, on, f) = (model.clone(), on_event.clone(), flat.clone());
         list.connect_activate(move |_, pos| {
+            if let Some(entry) = f.item(pos).as_ref().and_then(tag_entry) {
+                on(SidebarEvent::Tag(entry.name));
+                return;
+            }
             let Some(row) = m.row(pos) else { return };
             let Some(item) = row_item(&row) else { return };
             if item.is_folder() {
                 row.set_expanded(!row.is_expanded());
@@ -1085,12 +1299,14 @@ impl Sidebar {
         // Enter is here because the list items aren't activatable (the click
         // gesture above). Delete is never a window shortcut: it would delete
         // notes while you type. The Menu key and Shift+F10 open the row's
         // context menu (NAV-02).
+        let open: Rc<RefCell<Option<PathBuf>>> = Rc::default();
         let keys = gtk::EventControllerKey::new();
         keys.set_propagation_phase(gtk::PropagationPhase::Capture);
         let (m, sel, on) = (model.clone(), selection.clone(), on_event.clone());
         let (list_weak, bound_k, anchored_k) = (list.downgrade(), bound.clone(), anchored.clone());
+        let (f, o) = (flat.clone(), open.clone());
         keys.connect_key_pressed(move |_, key, _, mods| {
             use gtk::gdk::{Key, ModifierType};
             let mods = mods & gtk::accelerator_get_default_mod_mask();
             let row = m.row(sel.selected());
@@ -1099,8 +1315,55 @@ impl Sidebar {
                 key == Key::Menu || (key == Key::F10 && mods == ModifierType::SHIFT_MASK);
             let Some(list) = list_weak.upgrade().filter(plain_tree_focus) else {
                 return glib::Propagation::Proceed;
             };
+            // The Tags heading isn't a row to pick, so it can't take focus,
+            // and the keys step over it (NAV-01): Down on the tree's last
+            // row and Tab in the tree go to the first tag; Up on the first
+            // tag goes to the tree's last row, and Shift+Tab on a tag to
+            // the open note's row (else the first).
+            let (tree_n, at) = (m.n_items(), sel.selected());
+            if f.n_items() > tree_n + 1 {
+                let first_tag = tree_n + 1;
+                let in_tree = at == gtk::INVALID_LIST_POSITION || at < tree_n;
+                let shift_tab = key == Key::ISO_Left_Tab
+                    || (matches!(key, Key::Tab | Key::KP_Tab) && mods == ModifierType::SHIFT_MASK);
+                let to = match key {
+                    Key::Down | Key::KP_Down if mods.is_empty() && at + 1 == tree_n => {
+                        Some(first_tag)
+                    }
+                    Key::Tab | Key::KP_Tab if mods.is_empty() && in_tree => Some(first_tag),
+                    Key::Up | Key::KP_Up if mods.is_empty() && at == first_tag => {
+                        tree_n.checked_sub(1)
+                    }
+                    _ if shift_tab && !in_tree && tree_n > 0 => Some(
+                        o.borrow()
+                            .as_deref()
+                            .and_then(|rel| find_row(&m, rel))
+                            .map_or(0, |r| r.position()),
+                    ),
+                    _ => None,
+                };
+                if let Some(to) = to {
+                    let flags = gtk::ListScrollFlags::FOCUS | gtk::ListScrollFlags::SELECT;
+                    list.scroll_to(to, flags, None);
+                    return glib::Propagation::Stop;
+                }
+            }
+            // A Tags section row: Enter opens its filter (NAV-06); it has no
+            // menu, and nothing else here is for it.
+            if let Some(entry) = f.item(sel.selected()).as_ref().and_then(tag_entry) {
+                let enter = matches!(key, Key::Return | Key::KP_Enter | Key::ISO_Enter);
+                if enter && (mods.is_empty() || mods == ModifierType::SHIFT_MASK) {
+                    on(SidebarEvent::Tag(entry.name));
+                    return glib::Propagation::Stop;
+                }
+                return if menu_key {
+                    glib::Propagation::Stop
+                } else {
+                    glib::Propagation::Proceed
+                };
+            }
             if menu_key {
                 let item = item.filter(|i| !i.is_placeholder());
                 match item.as_ref().and_then(|i| bound_widget(&bound_k, i)) {
                     Some(w) => {
@@ -1160,9 +1423,8 @@ impl Sidebar {
 
         // Arrowing through the tree moves the selection; once focus leaves
         // it, the highlight goes back to the open note (NAV-01). A selected
         // folder stays: it is where a new note goes (NOTE-02).
-        let open: Rc<RefCell<Option<PathBuf>>> = Rc::default();
         let focus = gtk::EventControllerFocus::new();
         let (m, sel, o) = (model.clone(), selection.clone(), open.clone());
         focus.connect_leave(move |_| {
             let item = m.row(sel.selected()).as_ref().and_then(row_item);
@@ -1185,17 +1447,17 @@ impl Sidebar {
         // The row is selected first, as Files does.
         let menu_click = gtk::GestureClick::new();
         menu_click.set_button(gtk::gdk::BUTTON_SECONDARY);
         let (list_weak, anchored_c) = (list.downgrade(), anchored.clone());
-        let (model_c, bound_c) = (model.clone(), bound.clone());
+        let (model_c, bound_c, tags_c) = (model.clone(), bound.clone(), tags.clone());
         menu_click.connect_pressed(move |g, _, x, y| {
             let Some(list) = list_weak.upgrade() else {
                 return;
             };
             g.set_state(gtk::EventSequenceState::Claimed);
             let Some(ex) = expander_at(&list, x, y) else {
                 // A gap between rows is no row's, and not the empty space.
-                if !below_rows(&list, &model_c, &bound_c, y) {
+                if !below_rows(&list, &model_c, &bound_c, &tags_c, y) {
                     return;
                 }
                 show_context_menu(
                     list.upcast_ref(),
@@ -1251,12 +1513,13 @@ impl Sidebar {
         // row, so the highlight holds still across them.
         let root_drop =
             gtk::DropTarget::new(SidebarItem::static_type(), gtk::gdk::DragAction::MOVE);
         let into_at = {
-            let (l, m, bound) = (list.downgrade(), model.clone(), bound.clone());
+            let (l, m, bound, tags) =
+                (list.downgrade(), model.clone(), bound.clone(), tags.clone());
             move |x: f64, y: f64| {
                 let l = l.upgrade()?;
-                if below_rows(&l, &m, &bound, y) {
+                if below_rows(&l, &m, &bound, &tags, y) {
                     return Some(PathBuf::new());
                 }
                 row_drop_into(&drop_row_at(&l, &bound, x, y)?)
             }
@@ -1343,13 +1606,45 @@ impl Sidebar {
             open,
             token,
             bound,
             anchored,
+            tags,
         };
         sidebar.reapply_expanded();
         sidebar
     }
 
+    /// NAV-01: the Tags section shows these tags (`Index::tags()`), in this
+    /// order, under its heading; none hides it, heading and all. An
+    /// unchanged list is left alone.
+    pub fn set_tags(&self, entries: Vec<TagEntry>) {
+        let store = &self.tags.store;
+        let mut want: Vec<Option<TagEntry>> = Vec::with_capacity(entries.len() + 1);
+        if !entries.is_empty() {
+            want.push(None);
+            want.extend(entries.into_iter().map(Some));
+        }
+        let same = store.n_items() as usize == want.len()
+            && want
+                .iter()
+                .enumerate()
+                .all(|(i, e)| store.item(i as u32).as_ref().and_then(tag_item).as_ref() == Some(e));
+        if same {
+            return;
+        }
+        let items: Vec<glib::BoxedAnyObject> =
+            want.into_iter().map(glib::BoxedAnyObject::new).collect();
+        let top = self.list.vadjustment().map(|a| a.value());
+        store.splice(0, store.n_items(), &items);
+        // A tree at its top stays there. The list keeps its anchor where
+        // the open note's row was put (`select`), and a list that grows past
+        // the window would otherwise scroll to it.
+        if top == Some(0.0) {
+            self.list
+                .scroll_to(0, gtk::ListScrollFlags::NONE, None::<gtk::ScrollInfo>);
+        }
+    }
+
     pub fn widget(&self) -> &gtk::Widget {
         self.overlay.upcast_ref()
     }
 
@@ -1817,8 +2112,23 @@ mod tests {
         assert!(t.add_placeholder(Path::new("Zed.md"), 1).is_none());
         assert!(t.add_placeholder(Path::new("Nowhere"), 1).is_none());
     }
 
+    #[test]
+    fn the_vault_root_is_the_strip_above_the_tags_and_the_space_below() {
+        let strip = Some((100.0, 140.0));
+        assert!(in_root_area(100.0, strip, Some(400.0)));
+        assert!(in_root_area(139.0, strip, Some(400.0)));
+        // The heading's text, the tag rows: not the root.
+        assert!(!in_root_area(140.0, strip, Some(400.0)));
+        assert!(!in_root_area(300.0, strip, Some(400.0)));
+        assert!(in_root_area(400.0, strip, Some(400.0)));
+        // Tags filling the sidebar: the strip is still there.
+        assert!(in_root_area(120.0, strip, None));
+        assert!(!in_root_area(500.0, strip, None));
+        assert!(!in_root_area(120.0, None, None));
+    }
+
     /// `TreeListModel` needs GTK initialised, so these run only where there
     /// is a display (the Xvfb container, `tools/xvfb/`); both in one test,
     /// since GTK can be initialised on one thread only.
     #[test]
@@ -1831,8 +2141,52 @@ mod tests {
         reapply_restores_expansion_lost_to_a_move();
         nested_folders_reopen_with_their_parent();
         a_placeholder_shows_in_its_own_window_only();
         expansion_survives_a_drop_into_a_folder_and_back_to_the_root();
+        the_tags_section_follows_the_tree();
+    }
+
+    /// NAV-01: the Tags section comes after the tree's rows, which keep
+    /// their positions; no tags is no section, heading and all; an
+    /// unchanged list isn't touched; activating a tag row asks for its
+    /// filter, and the heading is no row to pick.
+    fn the_tags_section_follows_the_tree() {
+        let t = sample();
+        let events: Rc<RefCell<Vec<SidebarEvent>>> = Rc::default();
+        let sink = events.clone();
+        let side = Sidebar::new(&t, &BTreeSet::new(), move |e| sink.borrow_mut().push(e));
+        let tree_n = side.model.n_items();
+        let first = side.model.row(0).as_ref().and_then(row_item).unwrap();
+        let entry = |n: &str, c| TagEntry {
+            name: n.into(),
+            count: c,
+        };
+        let changes = Rc::new(std::cell::Cell::new(0));
+        let c = changes.clone();
+        side.tags
+            .store
+            .connect_items_changed(move |_, _, _, _| c.set(c.get() + 1));
+        side.set_tags(vec![entry("homelab", 3), entry("todo", 1)]);
+        let flat = side.selection.model().unwrap();
+        // The heading, then the tags, after the tree.
+        assert_eq!(flat.n_items(), tree_n + 3);
+        assert_eq!(flat.item(tree_n).as_ref().and_then(tag_item), Some(None));
+        assert_eq!(
+            flat.item(tree_n + 2).as_ref().and_then(tag_entry),
+            Some(entry("todo", 1))
+        );
+        // The tree's rows are where they were.
+        assert_eq!(side.model.row(0).as_ref().and_then(row_item), Some(first));
+        // The same list again: nothing changes.
+        side.set_tags(vec![entry("homelab", 3), entry("todo", 1)]);
+        assert_eq!(changes.get(), 1);
+        // Activating a tag row asks for its filter; the heading asks nothing.
+        side.list.emit_by_name::<()>("activate", &[&(tree_n + 1)]);
+        side.list.emit_by_name::<()>("activate", &[&tree_n]);
+        assert_eq!(*events.borrow(), [SidebarEvent::Tag("homelab".into())]);
+        // No tags: no section.
+        side.set_tags(Vec::new());
+        assert_eq!(flat.n_items(), tree_n);
     }
 
     /// After Delete the next note shows but the tree selects nothing, so a
     /// second Delete (or key repeat) can't trash it too (NAV-03). Only the
```

- [x] **Step 14: The window: `Side`, tag messages, the filter (`crates/burrow/src/app/window/mod.rs`)**

```diff
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index c8b757f..1a6816f 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -19,8 +19,9 @@ use super::search_service::Found;
 use super::search_view::{self, SearchMsg, SearchOut, SearchView};
 use super::sidebar::{Sidebar, SidebarEvent, can_drop};
 use super::suggest;
 use super::switcher::{Switcher, SwitcherInit};
+use super::tag_view::{self, TagMsg, TagOut, TagView};
 use super::vault::{
     FolderError, MoveError, MoveOutcome, RenameFailure, TrashError, UndoError, Vault, WinId,
     failure_text, file_ident, missed_text, restored_size, skipped_text, undo_failure_text,
     updated_text,
@@ -32,8 +33,9 @@ use crate::note_header::TitleEvent;
 use burrow_core::history::{History, Step};
 use burrow_core::index::Index;
 use burrow_core::markdown::Pos;
 use burrow_core::search::Query;
+use burrow_core::tags::tag_key;
 use burrow_core::title;
 use burrow_core::trash::count_files;
 use burrow_core::vault::state::{NewNotesIn, WindowState};
 use burrow_core::vault::watch::remap;
@@ -238,8 +240,35 @@ pub enum WinMsg {
     ForgetReveal {
         from: WinId,
         before: u64,
     },
+    /// NAV-06, ED-10: a tag (no `#`) was clicked in the shown note's text
+    /// or its properties, or Alt+Entered: the tag filter for it.
+    ShowTag(String),
+    /// What the tag filter page asks for.
+    TagEvent(TagOut),
+}
+
+/// What the sidebar shows under its header (NAV-01, NAV-05, NAV-06). The
+/// tree stays in the stack, so its state survives each swap.
+#[derive(Clone, Copy, Debug, PartialEq, Eq)]
+enum Side {
+    /// The tree and its Tags section.
+    Tree,
+    /// The search page, in place of both.
+    Search,
+    /// The tag filter, in place of both.
+    Tag,
+}
+
+impl Side {
+    fn name(self) -> &'static str {
+        match self {
+            Side::Tree => "tree",
+            Side::Search => "search",
+            Side::Tag => "tag",
+        }
+    }
 }
 
 /// NAV-05: whether matches another window put here (`by`: that window and
 /// its search generation then) go when window `from` says its searches
@@ -299,10 +328,18 @@ pub struct NoteWindow {
     /// weakly), to refresh when the index changes.
     quick: Option<Rc<QuickSwitcher>>,
     /// NAV-05: the sidebar's search page.
     search: Controller<SearchView>,
-    /// The search page shows in place of the tree.
-    searching: bool,
+    /// NAV-06: the sidebar's tag filter page.
+    tags: Controller<TagView>,
+    /// Which page of the sidebar shows.
+    side: Side,
+    /// The newest tag lookup's generation, and its tag as shown (empty: no
+    /// filter). Answers for any other generation are dropped.
+    tag_gen: u64,
+    tag_name: String,
+    /// NAV-01: the tag list the Tags section shows (`Vault::tags`).
+    tags_shown: Option<Rc<Vec<(String, usize)>>>,
     /// The last question generation this window used, for searches and tag
     /// lookups alike (`next_generation`), so `Found::Indexing` names one
     /// question.
     generation: u64,
@@ -536,23 +573,25 @@ impl Component for NoteWindow {
                                     update_property: &[gtk::accessible::Property::Label(&gettext("Search"))],
                                     set_focus_on_click: false,
                                     #[watch]
                                     #[block_signal(search_toggled)]
-                                    set_active: model.searching,
+                                    set_active: model.side == Side::Search,
                                     connect_toggled[sender] => move |b| {
                                         sender.input_sender().send(WinMsg::SearchToggled(b.is_active())).ok();
                                     } @search_toggled,
                                 },
                                 set_title_widget: Some(model.switcher.widget()),
                             },
-                            // The tree, or the search page in its place
-                            // (NAV-05); the tree keeps its state meanwhile.
+                            // The tree and its Tags section, or the search
+                            // page (NAV-05) or the tag filter (NAV-06) in
+                            // their place; the tree keeps its state meanwhile.
                             #[wrap(Some)]
                             set_content = &gtk::Stack {
-                                add_named[Some("tree")] = &model.sidebar.widget().clone() {},
-                                add_named[Some("search")] = &model.search.widget().clone() {},
+                                add_named[Some(Side::Tree.name())] = &model.sidebar.widget().clone() {},
+                                add_named[Some(Side::Search.name())] = &model.search.widget().clone() {},
+                                add_named[Some(Side::Tag.name())] = &model.tags.widget().clone() {},
                                 #[watch]
-                                set_visible_child_name: if model.searching { "search" } else { "tree" },
+                                set_visible_child_name: model.side.name(),
                             },
                         },
                     },
 
@@ -837,8 +876,11 @@ impl Component for NoteWindow {
             .forward(sender.input_sender(), WinMsg::OpenBacklink);
         let search = SearchView::builder()
             .launch(())
             .forward(sender.input_sender(), WinMsg::SearchEvent);
+        let tags = TagView::builder()
+            .launch(())
+            .forward(sender.input_sender(), WinMsg::TagEvent);
         let toasts = adw::ToastOverlay::new();
         let mut model = NoteWindow {
             id: init.id,
             empty_text: empty_description(&init.vault.root()),
@@ -866,16 +908,22 @@ impl Component for NoteWindow {
             progress_toast: None,
             backlinks,
             quick: None,
             search,
-            searching: false,
+            tags,
+            side: Side::Tree,
+            tag_gen: 0,
+            tag_name: String::new(),
+            tags_shown: None,
             generation: 0,
             search_gen: 0,
             search_query: String::new(),
             revealed: Default::default(),
             revealed_by: None,
         };
         let mut widgets = view_output!();
+        // NAV-01: the Tags section, if the index is there already.
+        model.refresh_tags(None);
         match init.note {
             Some(rel) if model.show(rel.clone(), &sender) => {}
             _ => model.show_empty(),
         }
@@ -912,8 +960,13 @@ impl Component for NoteWindow {
         match msg {
             WinMsg::Open(rel) | WinMsg::Sidebar(SidebarEvent::Open(rel)) => {
                 self.open(rel, &sender);
             }
+            WinMsg::Sidebar(SidebarEvent::Tag(tag)) | WinMsg::ShowTag(tag) => {
+                self.show_tag(tag, root);
+            }
+            WinMsg::TagEvent(TagOut::Open(o)) => self.open_result(o, &sender),
+            WinMsg::TagEvent(TagOut::Close) => self.close_tag(),
             // F2 on a note in the tree: open it (unless it is open), then
             // the title.
             WinMsg::Sidebar(SidebarEvent::Rename(rel)) => self.rename_note_row(rel, &sender),
             WinMsg::RenameItem(rel) => {
@@ -983,8 +1036,10 @@ impl Component for NoteWindow {
                 // NAV-05: the search runs again on the finished index (a
                 // rescan's refill names no paths, Task 3's review).
                 if ready {
                     self.rerun_search();
+                    self.rerun_tag();
+                    self.refresh_tags(None);
                 }
                 if let Some(p) = self.shown.borrow().as_ref() {
                     p.links_changed();
                 }
@@ -1004,12 +1059,14 @@ impl Component for NoteWindow {
             }
             WinMsg::IndexChanged(paths) => {
                 self.backlinks
                     .sender()
-                    .send(backlinks::Msg::Changed(paths))
+                    .send(backlinks::Msg::Changed(paths.clone()))
                     .ok();
-                // NAV-05: what the notes say changed: ask again.
+                // NAV-05, NAV-06: what the notes say changed: ask again.
                 self.rerun_search();
+                self.rerun_tag();
+                self.refresh_tags(Some(&paths));
             }
             WinMsg::Found(found) => self.found(found),
             WinMsg::Search => self.open_search(root),
             WinMsg::SearchToggled(true) => self.open_search(root),
@@ -1036,9 +1093,9 @@ impl Component for NoteWindow {
                 if reveal_forgotten(self.revealed_by, from, before) {
                     self.revealed_by = None;
                     // This window's own search, if it has one, shows again.
                     let own = Query::parse(&self.search_query);
-                    let own = (self.searching && !own.is_empty()).then_some(&own);
+                    let own = (self.side == Side::Search && !own.is_empty()).then_some(&own);
                     if let Some(p) = self.shown.borrow().as_ref() {
                         p.set_search(own);
                     }
                 }
@@ -1232,19 +1289,24 @@ impl NoteWindow {
     fn open_search(&mut self, root: &adw::ApplicationWindow) {
         if !self.sidebar_shown {
             self.set_sidebar_shown(true, root);
         }
-        self.searching = true;
+        // The search takes the tag filter's place: the filter closes.
+        if self.side == Side::Tag {
+            self.close_tag();
+            self.focus = PendingFocus::None;
+        }
+        self.side = Side::Search;
         self.search.sender().send(SearchMsg::Focus).ok();
     }
 
     /// NAV-05 Closing: the toggle again, or Esc: the search clears, the
     /// tree is back, the matches go from the note, and the note takes focus.
     fn close_search(&mut self) {
-        if !self.searching {
+        if self.side != Side::Search {
             return;
         }
-        self.searching = false;
+        self.side = Side::Tree;
         self.search.sender().send(SearchMsg::Clear).ok();
         // A late answer is for a search that is gone.
         self.search_gen = self.next_generation();
         self.search_query.clear();
@@ -1292,9 +1354,9 @@ impl NoteWindow {
     /// NAV-05 live updates: the open search asks again (the page keeps its
     /// selection). The note's matches stay as they are: an edit cleared
     /// them, and only a new query or an opened result brings them back.
     fn rerun_search(&mut self) {
-        if self.searching && !self.search_query.is_empty() {
+        if self.side == Side::Search && !self.search_query.is_empty() {
             self.search_gen = self.next_generation();
             self.vault
                 .search(self.id, self.search_gen, &self.search_query);
         }
@@ -1307,24 +1369,126 @@ impl NoteWindow {
             Found::Search {
                 generation,
                 query,
                 results,
-            } if self.searching && generation == self.search_gen => {
+            } if self.side == Side::Search && generation == self.search_gen => {
                 self.search
                     .sender()
                     .send(SearchMsg::Found { query, results })
                     .ok();
             }
-            Found::Indexing { generation } if self.searching && generation == self.search_gen => {
+            Found::Indexing { generation }
+                if self.side == Side::Search && generation == self.search_gen =>
+            {
                 self.search
                     .sender()
                     .send(SearchMsg::Indexing(self.search_query.clone()))
                     .ok();
             }
+            Found::Tagged {
+                generation,
+                tag,
+                notes,
+            } if self.side == Side::Tag && generation == self.tag_gen => {
+                self.tags.sender().send(TagMsg::Found { tag, notes }).ok();
+            }
+            Found::Indexing { generation }
+                if self.side == Side::Tag && generation == self.tag_gen =>
+            {
+                self.tags.sender().send(TagMsg::Indexing).ok();
+            }
             Found::Search { .. } | Found::Indexing { .. } | Found::Tagged { .. } => {}
         }
     }
 
+    /// NAV-01: the Tags section lists the index's tags; while the index
+    /// builds (or if it failed) there is none, and the section hides.
+    /// `changed`: the notes an index change touched (`None`: any). The vault
+    /// makes the list again only if their tags changed (`Vault::tags`), and
+    /// an unchanged list leaves the section alone.
+    fn refresh_tags(&mut self, changed: Option<&[PathBuf]>) {
+        let tags = self.vault.tags(changed);
+        let same = match (&tags, &self.tags_shown) {
+            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
+            (None, None) => true,
+            _ => false,
+        };
+        if same {
+            return;
+        }
+        let entries = tags.as_deref().cloned().unwrap_or_default();
+        self.sidebar.set_tags(tag_view::entries(entries));
+        self.tags_shown = tags;
+    }
+
+    /// NAV-06: the tag filter for `tag` (no `#`) in place of the tree, or of
+    /// the search, which closes (Back and Esc return to the tree, as NAV-06
+    /// says). The sidebar shows if it was hidden, and the filter takes
+    /// keyboard focus, so Enter opens its first note and Esc closes it.
+    fn show_tag(&mut self, tag: String, root: &adw::ApplicationWindow) {
+        let tag = tag
+            .trim_start_matches('#')
+            .trim_end_matches('/')
+            .to_string();
+        if tag.is_empty() {
+            return;
+        }
+        if !self.sidebar_shown {
+            self.set_sidebar_shown(true, root);
+        }
+        if self.side == Side::Search {
+            self.close_search();
+        }
+        // The pill shows the tag as the vault first wrote it (LINK-04),
+        // matched as the index matches tags (`tag_key`).
+        let wanted = tag_key(&tag);
+        let shown = self
+            .vault
+            .tags(Some(&[]))
+            .and_then(|all| {
+                all.iter()
+                    .find(|(name, _)| tag_key(name) == wanted)
+                    .map(|(name, _)| name.clone())
+            })
+            .unwrap_or(tag);
+        self.side = Side::Tag;
+        self.focus = PendingFocus::None;
+        self.tag_name = shown.clone();
+        self.tag_gen = self.next_generation();
+        self.tags
+            .sender()
+            .send(TagMsg::Show {
+                tag: shown,
+                focus: true,
+            })
+            .ok();
+        self.vault.tagged(self.id, self.tag_gen, &self.tag_name);
+    }
+
+    /// NAV-06 Closing: Back or Esc: the tree is back, and the note takes
+    /// focus.
+    fn close_tag(&mut self) {
+        if self.side != Side::Tag {
+            return;
+        }
+        self.side = Side::Tree;
+        // A late answer is for a filter that is gone.
+        self.tag_gen = self.next_generation();
+        self.tag_name.clear();
+        if self.page == Page::Note {
+            self.focus = PendingFocus::Body;
+        }
+    }
+
+    /// NAV-06 live updates: the open filter asks again (the page keeps its
+    /// selection, and its rows until the answer).
+    fn rerun_tag(&mut self) {
+        if self.side == Side::Tag && !self.tag_name.is_empty() {
+            self.tag_gen = self.next_generation();
+            self.vault.tagged(self.id, self.tag_gen, &self.tag_name);
+        }
+    }
+
     /// NAV-05: a result was chosen. The note opens here (saving the one
     /// shown first), or the window that has it comes forward (WIN-01), or a
     /// new window opens it; it scrolls to the match, and every match of the
     /// query in it is highlighted. Keyboard focus stays on the search page,
@@ -2761,16 +2925,21 @@ impl NoteWindow {
                 );
                 return false;
             }
         };
+        let s5 = s4.clone();
         pane.connect_follow(move |f| {
             s4.send(WinMsg::Follow(serial, f)).ok();
         });
+        // NAV-06: a tag clicked in the note's text or properties.
+        pane.connect_tag(move |tag| {
+            s5.send(WinMsg::ShowTag(tag)).ok();
+        });
         // NAV-05: matches another window put in the old note went with it.
         self.revealed_by = None;
         // NAV-05: while the search is open, the note shown shows its
         // matches, whichever way it was opened.
-        if self.searching && !self.search_query.is_empty() {
+        if self.side == Side::Search && !self.search_query.is_empty() {
             pane.set_search(Some(&Query::parse(&self.search_query)));
         }
         // NOTE-02: a note made from the link autocomplete goes where a new
         // note does. The vault is held weakly: it owns this window.
```

- [x] **Step 15: Styles (`crates/burrow/src/style.css`)**

```diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index f922aa8..4989966 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -428,4 +428,50 @@ dialog.quick-switcher box.complete-hints label.dim-label {
 }
 /* Dark: a class from the style manager, not `@media (prefers-color-scheme)`,
    which the app's provider doesn't follow (spec §6.1 G21). */
 .property-value.search-match.search-match-dark { background-color: alpha(@yellow_3, 0.45); }
+
+/* The Tags section (NAV-01, board A1): under the tree, in the same list.
+   Its "Tags" heading is an item of the list that can't be selected; its row
+   takes no tint. The tag rows take the tree's tints. */
+.navigation-sidebar.vault-tree > row.tags-heading-row,
+.navigation-sidebar.vault-tree > row.tags-heading-row:hover,
+.navigation-sidebar.vault-tree > row.tags-heading-row:active {
+  background-color: transparent;
+  box-shadow: none;
+}
+/* The strip above the heading is the vault root's empty space (D5's menu,
+   a drop to the root), at least a row tall, so it stays in reach however
+   many tags there are (Ben, `sidebar.rs` `below_rows`). */
+.navigation-sidebar.vault-tree label.tags-heading { margin: 38px 0 2px 0; }
+.tag-row { padding-left: 2px; }
+.tag-row label.tag-count { font-size: 13px; }
+
+/* The tag filter (NAV-06, board C3): back, the tag's pill and the count,
+   then one row per note: its title, the line, the pill. The pill is the
+   editor's tag pill: the accent on its tint (14%, 30% in dark: a class
+   from the style manager, spec §6.1 G21). */
+.tag-filter-header { margin: 2px 16px 4px 10px; min-height: 34px; }
+label.tag-pill {
+  color: @accent_color;
+  background-color: alpha(@accent_bg_color, 0.14);
+  border-radius: 9999px;
+  padding: 1px 8px;
+}
+.tag-filter.tag-filter-dark label.tag-pill { background-color: alpha(@accent_bg_color, 0.30); }
+.tag-filter label.tag-filter-count { font-size: 13px; }
+.tag-filter .search-indexing { margin: 12px 19px; }
+.navigation-sidebar.tag-notes > row { min-height: 0; padding: 0 10px; }
+.tag-note { padding: 7px 0 8px 0; }
+.tag-note > label.tag-snippet { font-size: 14px; margin-top: 1px; }
+.tag-note > label.tag-pill { font-size: 13px; margin-top: 5px; }
+.navigation-sidebar.tag-notes > row:hover {
+  background-color: color-mix(in srgb, currentColor 7%, transparent);
+}
+.navigation-sidebar.tag-notes > row:active {
+  background-color: color-mix(in srgb, currentColor 16%, transparent);
+}
+.navigation-sidebar.tag-notes > row:selected:hover {
+  background-color: color-mix(in srgb, currentColor 13%, transparent);
+}
+.tag-filter statuspage.compact > scrolledwindow > viewport > box { margin-top: 84px; }
+.tag-filter statuspage.compact .icon { -gtk-icon-size: 48px; margin-bottom: 0; }
```

- [x] **Step 16: Fidelity checks (`crates/burrow/src/dev/fidelity.rs`)**

```diff
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index 66d247e..e7d3bb4 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -103,8 +103,10 @@ pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -
     wide_image(ed, &mut r);
     ed.load(original);
     links(ed, original, &mut r);
     ed.load(original);
+    tag_clicks(ed, original, &mut r);
+    ed.load(original);
     completion(ed, original, &mut r);
     ed.load(original);
     tables(ed, original, &mut r);
     ed.load(original);
@@ -458,8 +460,9 @@ fn chip_links(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
     block.set_lookup(crate::properties::Lookup {
         resolves: Box::new(|_| true),
         values: Box::new(|_| Some(vec![("[[Weekly review]]".to_string(), 1)])),
         follow: Box::new(|_| {}),
+        tag: Box::new(|_| {}),
         names: Box::new(Vec::new),
         stored_type: Box::new(|_| None),
         set_type: Box::new(|_, _| Ok(())),
         links: Source {
@@ -495,8 +498,46 @@ fn chip_links(ed: &LiveEditor, header: &NoteHeader, r: &mut Report) {
             }
         }
         n
     };
+    // NAV-06 (§20): a tag chip's name is its click target; beside it is
+    // the chip's (which selects it). Its name shows without links.
+    ed.load(start);
+    block.show(&burrow_core::frontmatter::parse(start), &|_| None);
+    settle();
+    let texts: Vec<crate::properties::links::LinkText> = (block.rows_for_checks().into_iter())
+        .filter(|(k, _)| k == "tags")
+        .flat_map(|(_, row)| {
+            let mut out = Vec::new();
+            let mut stack = vec![row.clone()];
+            while let Some(w) = stack.pop() {
+                if let Ok(t) = w.clone().downcast::<crate::properties::links::LinkText>() {
+                    out.push(t);
+                }
+                let mut child = w.first_child();
+                while let Some(c) = child {
+                    child = c.next_sibling();
+                    stack.push(c);
+                }
+            }
+            out
+        })
+        .collect();
+    let on_text = texts.first().map(|t| {
+        let (w, h) = (f64::from(t.width()), f64::from(t.height()));
+        (
+            t.label().label(),
+            t.text_at(w / 2.0, h / 2.0),
+            t.text_at(-4.0, h / 2.0),
+        )
+    });
+    r.check(
+        "a tag chip's name takes the tag click, beside it doesn't",
+        on_text
+            .as_ref()
+            .is_some_and(|(l, mid, beside)| l == "a" && *mid && !*beside),
+        || format!("{on_text:?}"),
+    );
     for (key, opens) in [("see", true), ("tags", false)] {
         ed.load(start);
         block.show(&burrow_core::frontmatter::parse(start), &|_| None);
         let entry = (block.rows_for_checks().into_iter())
@@ -3125,8 +3166,191 @@ fn links(ed: &LiveEditor, original: &str, r: &mut Report) {
     ed.connect_follow(|_| {});
     ed.set_link_resolver(Box::new(|_| LinkState::Resolved));
 }
 
+/// ED-10, NAV-06: tags in the text are hit-tested on their pills (G1/G2:
+/// `pill_segments`, the pill's padding included), and a click routes as a
+/// link's does: an inactive tag opens the filter, an active one (or any in
+/// Show Markdown Syntax mode) just takes the cursor, and Ctrl+click and a
+/// middle click open the filter too (a tag has no new window). Alt+Enter
+/// and Ctrl+Alt+Enter open it from the cursor. A tag in a table cell has
+/// no pill and takes no click, as a link there.
+fn tag_clicks(ed: &LiveEditor, original: &str, r: &mut Report) {
+    use burrow_core::markdown::TagRef;
+    use gtk::gdk::ModifierType as Mods;
+    use std::cell::RefCell;
+
+    let tags: Vec<TagRef> = ed.with_model(|m| m.tags.clone());
+    let Some(t) = tags.first().cloned() else {
+        r.skip("tag clicks", "no tags in this note");
+        return;
+    };
+    let shown: Rc<RefCell<Vec<String>>> = Rc::default();
+    let sink = shown.clone();
+    ed.connect_tag(move |name| sink.borrow_mut().push(name));
+    // A link's handler too: a tag must never follow as a link.
+    let followed = Rc::new(Cell::new(0));
+    let f = followed.clone();
+    ed.connect_follow(move |_| f.set(f.get() + 1));
+    ed.view().scroll_to_pos(t.range.start, 0.3);
+    settle();
+    let away = Pos::new(
+        if t.range.start.line > 4 {
+            0
+        } else {
+            t.range.start.line + 12
+        },
+        0,
+    );
+    ed.place_cursor(away);
+    settle();
+    let pieces = ed.tag_pieces();
+    let all_hit = pieces
+        .iter()
+        .all(|(tag, (a, b, y))| ed.tag_at((a + b) / 2.0, *y).map(|h| h.range) == Some(tag.range));
+    r.check(
+        "every visible tag is hit at its own centre",
+        !pieces.is_empty() && all_hit,
+        || format!("{} tags on screen", pieces.len()),
+    );
+    let Some((left, right, y)) = pieces
+        .iter()
+        .find(|(tag, _)| tag.range == t.range)
+        .map(|(_, p)| *p)
+    else {
+        r.check("the first tag is on screen", false, || {
+            "tag_pieces lacks it".into()
+        });
+        return;
+    };
+    let hit = |x: f64, y: f64| ed.tag_at(x, y).map(|h| h.range) == Some(t.range);
+    r.check(
+        "a tag's pill padding counts as the tag, and beyond it doesn't",
+        hit(left - 4.0, y) && hit(right + 4.0, y) && !hit(right + 14.0, y),
+        || {
+            format!(
+                "at -4 {}, +4 {}, +14 {}",
+                hit(left - 4.0, y),
+                hit(right + 4.0, y),
+                hit(right + 14.0, y)
+            )
+        },
+    );
+    let (x, none) = ((left + right) / 2.0, Mods::empty());
+    let click = |button: u32, mods: Mods, x: f64, y: f64| {
+        shown.borrow_mut().clear();
+        let claimed = ed.press_at(button, mods, x, y);
+        ed.release(button);
+        let got = shown.borrow().clone();
+        (claimed, got)
+    };
+    let name = vec![t.name.clone()];
+    let (claimed, got) = click(1, none, x, y);
+    r.check(
+        "a click on a tag that isn't active opens its filter",
+        !claimed && got == name,
+        || format!("claimed {claimed}, shown {got:?}"),
+    );
+    let (claimed, got) = click(1, none, left - 4.0, y);
+    r.check(
+        "a click on a tag's pill padding opens its filter",
+        !claimed && got == name,
+        || format!("claimed {claimed}, shown {got:?}"),
+    );
+    let (c1, ctrl) = click(1, Mods::CONTROL_MASK, x, y);
+    let (c2, middle) = click(2, none, x, y);
+    r.check(
+        "Ctrl+click and a middle click on a tag open its filter (claimed)",
+        c1 && c2 && ctrl == name && middle == name,
+        || format!("ctrl {c1} {ctrl:?}, middle {c2} {middle:?}"),
+    );
+    let (_, got) = click(3, none, x, y);
+    r.check(
+        "a right click on a tag opens nothing",
+        got.is_empty(),
+        || format!("{got:?}"),
+    );
+    // ED-10: a click on an active tag just places the cursor.
+    ed.place_cursor(Pos::new(t.range.start.line, t.range.start.col + 2));
+    settle();
+    let at = ed
+        .tag_pieces()
+        .into_iter()
+        .find(|(tag, _)| tag.range == t.range)
+        .map_or((x, y), |(_, (a, b, y))| ((a + b) / 2.0, y));
+    let (_, plain) = click(1, none, at.0, at.1);
+    let (_, ctrl) = click(1, Mods::CONTROL_MASK, at.0, at.1);
+    r.check(
+        "a click on an active tag places the cursor; Ctrl+click still opens the filter",
+        plain.is_empty() && ctrl == name,
+        || format!("plain {plain:?}, ctrl {ctrl:?}"),
+    );
+    // ED-06: in Show Markdown Syntax mode a plain click places the cursor.
+    ed.place_cursor(away);
+    ed.set_raw(true);
+    settle();
+    let at = ed
+        .tag_pieces()
+        .into_iter()
+        .find(|(tag, _)| tag.range == t.range)
+        .map_or((x, y), |(_, (a, b, y))| ((a + b) / 2.0, y));
+    let (_, plain) = click(1, none, at.0, at.1);
+    ed.set_raw(false);
+    settle();
+    r.check(
+        "in Show Markdown Syntax mode a plain click on a tag places the cursor",
+        plain.is_empty(),
+        || format!("{plain:?}"),
+    );
+    // ED-10: Alt+Enter and Ctrl+Alt+Enter, at either end of the tag too.
+    shown.borrow_mut().clear();
+    let mut keyed = Vec::new();
+    for (col, new_window) in [
+        (t.range.start.col + 1, false),
+        (t.range.end.col, true),
+        (t.range.start.col, false),
+    ] {
+        ed.place_cursor(Pos::new(t.range.start.line, col));
+        keyed.push(ed.follow_at_cursor(new_window));
+    }
+    ed.place_cursor(away);
+    let outside = ed.follow_at_cursor(false);
+    let got = shown.borrow().clone();
+    r.check(
+        "Alt+Enter and Ctrl+Alt+Enter in a tag open its filter",
+        keyed == [true, true, true]
+            && !outside
+            && got == [t.name.clone(), t.name.clone(), t.name.clone()],
+        || format!("{keyed:?}, outside {outside}: {got:?}"),
+    );
+    r.check("no tag click followed a link", followed.get() == 0, || {
+        format!("{} follows", followed.get())
+    });
+    // LINK-04: a tag in a table cell has no pill, so no click and no
+    // Alt+Enter; the same tag outside the table has both.
+    ed.load("| a | b |\n|---|---|\n| #cell | x |\n\nAfter #free here\n");
+    settle();
+    shown.borrow_mut().clear();
+    let names: Vec<String> = ed.tag_pieces().into_iter().map(|(t, _)| t.name).collect();
+    ed.place_cursor(Pos::new(2, 4));
+    let in_cell = ed.follow_at_cursor(false);
+    ed.place_cursor(Pos::new(4, 8));
+    let free = ed.follow_at_cursor(false);
+    r.check(
+        "a tag in a table cell takes no click or Alt+Enter",
+        names == ["free"] && !in_cell && free && *shown.borrow() == ["free"],
+        || {
+            format!(
+                "pills {names:?}, cell {in_cell}, free {free}: {:?}",
+                shown.borrow()
+            )
+        },
+    );
+    ed.load(original);
+    ed.connect_tag(|_| {});
+    ed.connect_follow(|_| {});
+}
+
 /// FILE-01, VLT-08: what autosave writes is `text()`, hidden syntax and
 /// all, and reading the file back gives the same bytes, after typing too.
 fn save_round_trip(ed: &LiveEditor, original: &str, r: &mut Report) {
     ed.load(original);
```

- [x] **Step 17: Spec §6.1 G22 (`docs/superpowers/specs/2026-11-08-burrow-v1-design.md`)**

```diff
diff --git a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
index 7da78ad..22efd6b 100644
--- a/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
+++ b/docs/superpowers/specs/2026-11-08-burrow-v1-design.md
@@ -707,8 +707,9 @@ comment at each workaround that points at this section.
 | G18 | A `GtkPopoverMenu` closes before the clicked item's action has run, and one unparented in its `closed` signal no longer finds the window's `win.*` actions: the click does nothing. Disposing the row it is parented to while it is still parented crashes ("Finalizing GtkTreeExpander, but it still has children") | Unparent the menu from an idle after `closed`; the row that owns it keeps it in `Anchored` until then, so a row that goes in between (Move to Trash) dismisses it (NAV-02) |
 | G19 | A `GtkPopoverMenu` opened with nothing else changing in the window keeps the height of its first layout, which is short of its natural height (the D5 menu got 166 px of 179 px, so its last item was cut off). A menu opened on a row escapes this only because selecting the row causes another layout | After `popup()`, from an idle, `queue_resize()` and `present()` the popover while it is still open |
 | G20 | A top-margin change makes GtkTextView re-measure every line and keep in place the line it last recorded as first on screen. With zero-height hidden lines above (front matter), that is a body line even at the top, so the view moves by their height when they show; on a short note the adjustment can't follow and the text draws out of step with GTK's idea of where it is | After a margin change with the header in view, put the scroll value back after GTK's validation idles, and emit `value-changed` if it is unchanged |
 | G21 | In the app's own CSS provider (`relm4::set_global_css`), `@media (prefers-color-scheme: dark)` doesn't follow `AdwStyleManager`'s scheme: with a forced dark scheme (`ADW_DEBUG_COLOR_SCHEME=prefer-dark`) the light rule applies. libadwaita's own stylesheets switch; the app's media query doesn't | Choose the dark variant in code from `AdwStyleManager::is_dark()` (a CSS class, set again on `notify::dark`) or draw with the palette (THEME-01) |
+| G22 | In a list factory's `bind`, the list item's row widget (its child's parent) may not be in the list yet, so it still holds its floating reference. gtk-rs's `parent()` sinks that reference, and dropping the result disposes the row, which takes the list item's child with it | Never ask a bound child for its parent inside `bind`; touch the row widget from an idle, once the list has placed it |
 
 ### 6.2 Performance (MUST)
 
 All targets are measured **in-process, in a release build, on Ben's
```

- [x] **Step 18: POTFILES (`po/POTFILES`)**

```diff
diff --git a/po/POTFILES b/po/POTFILES
index 3a4c10b..c11ef10 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -15,8 +15,9 @@ crates/burrow/src/app/vault/moving.rs
 crates/burrow/src/app/folder_popover.rs
 crates/burrow/src/app/move_dialog.rs
 crates/burrow/src/app/quick_switcher.rs
 crates/burrow/src/app/search_view.rs
+crates/burrow/src/app/tag_view.rs
 crates/burrow/src/app/context_menu.rs
 crates/burrow/src/app/vault/trashing.rs
 crates/burrow/src/properties/mod.rs
 crates/burrow/src/properties/row.rs
```

- [x] **Step 19: Sample vault tags (`tools/sample-vault.sh`)**

```diff
diff --git a/tools/sample-vault.sh b/tools/sample-vault.sh
index a1448e4..2c6faa1 100755
--- a/tools/sample-vault.sh
+++ b/tools/sample-vault.sh
@@ -1,9 +1,10 @@
 #!/usr/bin/env bash
 # Writes a small, realistic Obsidian-style vault for hand testing (Ben's
 # milestone checklists): folders, aliases, headings, block refs, every link
 # form, web and PDF links, local, missing, remote and wide images, front
-# matter, and links inside code that must stay plain. The vault is a git repo
+# matter, tags (in the text, nested, and in front matter only), and links
+# inside code that must stay plain. The vault is a git repo
 # with one commit, so `git diff` shows exactly what a rename rewrote.
 #
 # Usage: tools/sample-vault.sh DIR   (DIR must not exist yet; needs ImageMagick)
 set -euo pipefail
@@ -67,9 +68,9 @@ related: "[[Weekly review]]"
 
 Beds go along the north fence. See [[Images]] for the photo.
 
 ## Spring
-Sow peas and broad beans. Ask about compost in [[Journal/2026-11-16]].
+Sow peas and broad beans. Ask about compost in [[Journal/2026-11-16]]. #todo/garden
 
 ## Summer
 Tomatoes, basil, zucchini. Water every morning.
 
@@ -81,21 +82,23 @@ cat > "Projects/Home server.md" <<'EOF'
 
 Runs on the old ThinkPad. Manual: [PDF](../attachments/router-manual.pdf).
 
 ## Services
-- Jellyfin, Syncthing, a Burrow vault backup.
+- Jellyfin, Syncthing, a Burrow vault backup. #homelab
 
 ## Backups
 Nightly snapshots, weekly offsite. Reviewed in [[Weekly review]].
 
+- [ ] Configure restic backups #todo
+
 ## Network
 See [[Home]] and the [[Garden plan#Summer|summer plan]] for the sprinkler timer.
 EOF
 
 cat > "Weekly review.md" <<'EOF'
 # Weekly review
 
-- Check [[Garden plan]]
+- Check [[Garden plan]] #todo
 - Check [[Home server#Backups]]
 - Plan meals from [[Sourdough]] and [[Pancakes]]
 EOF
 
@@ -111,17 +114,19 @@ Feed it twice a day at room temperature.
 Mix, stretch and fold, shape, cold proof overnight, bake at 250 °C.
 
 ![[sourdough.jpg]]
 
-Part of the [[Weekly review]].
+Part of the [[Weekly review]]. #recipes #baking
 EOF
 
 cat > Recipes/Pancakes.md <<'EOF'
 # Pancakes
 
 Flour, milk, eggs, a pinch of salt. Leftover starter from [[Sourdough]] works too.
 
 On the menu in [[Weekly review]].
+
+#recipes
 EOF
 
 cat > "Recipes/Pizza dough.md" <<'EOF'
 # Pizza dough
@@ -133,16 +138,17 @@ cat > "Travel/Packing list.md" <<'EOF'
 # Packing list
 
 - Passport, chargers, [[Japan 2027|itinerary]]
 - Snacks from [[Recipes/Pancakes]]
+- [ ] Buy a rail pass #todo #travel
 EOF
 
 cat > "Travel/Japan 2027.md" <<'EOF'
 # Japan 2027
 
 Tokyo, Kyoto, maybe [[Travel/Ideas/Hokkaido]]. Pack with the [[Packing list]].
 
-Flagged in the [[Weekly review]].
+Flagged in the [[Weekly review]]. #travel
 EOF
 
 cat > Journal/2026-11-16.md <<'EOF'
 # 2026-11-16
```

- [x] **Step 20: Check and regenerate**

```sh
cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
tools/i18n/update-pot.sh
export BURROW_XVFB_CONTAINER=burrow-m6-draft
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md
```

Expect:
- The tests pass, including 4 new ones in `app::tag_view`, `the_tag_list_is_made_again_only_when_a_change_touched_tags` (vault), `a_tag_key_…` (core), `caps_lock_is_not_a_modifier` and `the_vault_root_is_the_strip_above_the_tags_and_the_space_below`. In the container, `expansion_survives_moves_and_collapses` also runs `the_tags_section_follows_the_tree` (GTK-backed): `podman exec burrow-m6-draft sh -c "cd /src && DISPLAY=:99 GDK_BACKEND=x11 cargo test -q -p burrow expansion_survives"`. Clippy and fmt are clean.
- The pot has 194 entries. The new msgids are "Tag {name}, {n} note(s)", "{n} note(s)", "Tags", "{title}, {line}", "Back", "Notes tagged {tag}", "No Notes", "No notes are tagged “{tag}”." and "Tag. Press Enter to show its notes, or Delete to remove it.".
- Fidelity gives 179 PASS and 0 FAIL. The 12 new checks cover tag hits at their centres, the pill padding, plain, Ctrl and middle clicks, right clicks, active tags, raw mode, Alt+Enter, table-cell tags, no link followed, and the tag chip's text.

- [x] **Step 21: Container runs**

Make the vault with `tools/sample-vault.sh target/t6-vault`. Run each with `tools/xvfb/app.sh NAME "ACTIONS" target/t6-vault` and `size 1000,1000`, and look at each shot next to A1 or C3.

- **`t6-a1`:** the Tags section sits under the tree, as in A1: a dim "Tags" caption, then `#`, the name and a dim count. Hovering the heading tints nothing. The tree stays at its top when the tags arrive.
- **`t6-b2-c3`:** a click on the `todo` row shows C3's layout: back, the `#todo` pill, "4 notes", then rows with a bold title, a dim line and the pill. The `todo/garden` note is listed.
- **`t6-b3-opened`:** Down, then Enter, opens Home server at the tag. Focus stays in the list.
- **`t6-b4-esc`:** Esc brings the tree back, with its state.
- **`t6-c1-body-click`:** a plain click on the body's `#homelab` opens its filter. Properties shows no snippet: its tag is in front matter only.
- **`t6-c2-back`:** Back returns to the tree.
- **`t6-c3-active`:** with the caret at the line's end, a click on the now active tag only places the caret.
- **`t6-c4-altenter`:** Alt+Enter opens the filter.
- **`t6-d*`, `t6-e*` (keyboard):**
  - Down from the tree's last row, and Tab, go to the first tag; the heading is skipped.
  - Up goes back to the tree.
  - Shift+Tab goes to the open note's row.
  - Enter on a tag opens its filter.
- **`t6-f1-beside`:** a click beside a chip's text selects the chip and opens nothing. **`t6-f2-enter`:** Enter on it then opens `#linux`. **`t6-f3-chip-click`:** a click on a chip's text opens its filter.
- **`t6-g2-ro-chip`, `t6-g3-no-notes`:** a read-only (non-UTF-8) note's tag chips open the filter. A tag on no indexed note shows "No Notes".
- **`t6-h1` to `t6-h4`:**
  - With the sidebar hidden (F9), a Ctrl+click on a body tag shows the sidebar with the filter, and opens no new window.
  - With the search open, a click on a body tag replaces it: the toggle goes off and the highlights go.
  - Esc returns to the tree.
- **`t6-k1-a1-dark`, `t6-k2-c3-dark`:** dark. The pill's tint is 30%.
- **`t6-m1-indexing`, `t6-m2-ready`** (`BURROW_APP_ENV="BURROW_TRACE_INDEX_DELAY_MS=12000"`): the Tags section is hidden while the index builds. The filter shows the spinner, then the notes.
- **`t6-n1-live`, `t6-n2-tags-live`:** typing "x #todo #fresh" into a note re-runs the open filter. It shows 5 notes and keeps the selection, and the Tags section gains `fresh`.
- **`t6-r1-strip`, `t6-r2-strip-menu`:** a row-tall strip above the Tags heading; a right click there shows D5. `t6-r3-heading-text`: a right click on the heading's text shows nothing. `t6-u1-drop-strip`: dragging `Journal/2026-11-17` onto the strip moves it to the root (`sh ls`).
- **`t6-s1-filter`, `t6-s2-capslock-esc`:** with Caps Lock on, Esc closes the filter.
- **`t6-p`:** Shift+Enter in the filter opens a new window (`list` shows 2 windows).

- [x] **Step 22: Commit**

```sh
git add -A crates docs po tools
git commit -m "feat(app): the Tags section, the tag filter and tag clicks (NAV-01, NAV-06, ED-10)"
```

(As built, the review's fixes are a second commit, `fix(app): tags review round 1 (NAV-01, NAV-06, ED-10)`; the diffs above include them.)


### Task 7: Find in note

**Requirements:** ED-21 (Ctrl+F; a search bar above the editor in the GNOME Text Editor pattern, matching as vault search does (Ben, 2026-11-26, replacing the original "using `GtkSourceSearchContext`"); the G2 audit; matches highlighted; Enter and Shift+Enter move between them; Esc closes; a match inside hidden syntax reveals its element), §6.1 G2, §14 (Ctrl+F), §15, and §20 "Decided while planning milestone 6", "Find in note matches as vault search does" and "Search and find match across formatting marks" (front-matter matches step onto the property row while the block shows; Ctrl+F with a one-line selection starts with it; find is unavailable in a note opened read-only as plain text).

**Files:**
- Create: `crates/burrow/src/editor/find.rs` (`Finder`: matching with `burrow_core::search::match_groups` and `Query::phrase`, the matches, stepping, moving matches with edits and matching again after a pause), `crates/burrow/src/app/window/find_bar.rs` (`FindBar`: the bar, declared with `view!`; the count; the property rows)
- Modify: nothing in `burrow-core` (Task 1's final `search.rs` has `Query::phrase` and `match_groups`); `crates/burrow/src/editor/mod.rs` (`pub mod find`, `find_active`, `set_find_active`, `hidden_front_matter`); `editor/view.rs` (`set_current_match`, `current_match`, `scroll_into_view`, drawing the current match); `editor/palette.rs` (`hit_current_bg`); `properties/mod.rs` (`set_current_match`, `current_row`, `row_widget`); `properties/row.rs` (`set_matched(on, current, dark)`); `app/window/pane.rs` (the bar in the pane; `can_find`, `find`, `find_for`, `find_step`; `SearchHits::give_way`); `app/window/mod.rs` (`win.find`, `win.find-next`, `win.find-previous`, `WinMsg::{Find, FindFor, FindStep}`, sensitivity); `app/app.rs` (accelerators); `app/probe.rs` (`BURROW_LEAK_PROBE_FIND`); `dev/fidelity.rs` (the G2 audit and 12 find checks); `dev/bench.rs` (find timings); `style.css`; `docs/editor-notes.md` (the audit); `po/POTFILES`; `po/burrow.pot` (regenerated)

**Interfaces:**
- `burrow_core::search::front_value_keys(text: &str, offsets: &[usize]) -> Vec<Option<String>>`.
- `burrow_core::search::Query::phrase(&str) -> Query` (the whole text as one phrase, quotes included); `editor::find` uses the core's `match_groups(&str, &Query) -> Vec<MatchGroup { line, ranges, property }>`; `Spot { range: Range, pieces: Vec<Range>, row: Option<String> }` (`range` spans the pieces and is what is selected); `pub(crate) spots(Vec<MatchGroup>, front: Option<Range>) -> Vec<Spot>`; `Count { current: Option<usize>, total: usize }`; `Finder::{new(&LiveEditor), connect_changed(Fn(bool)), is_active, start(anchor: Pos), stop, set_text(&str) (one phrase, as typed), text, spots, current, count, step(forward: bool), refresh}`; edits shift the matches and re-match `REFIND_DELAY` (150 ms) after they pause; `pub(crate) Edit::{insert, shift}` and `pub(crate) next_index` (pure, unit-tested).
- `LiveEditor::set_find_active(bool)`, `LiveEditor::hidden_front_matter() -> Option<Range>`; `LiveView::set_current_match(Vec<Range>)` (the current match's pieces), `current_match() -> Vec<Range>`, `scroll_into_view(Pos)`; `editor::view::rgba_drop_targets(&impl IsA<gtk::Widget>) -> Vec<gtk::DropTarget>` (`LiveView::new` removes GtkSourceView's colour drop target, §6.1 G2); `Palette::hit_current_bg`.
- `PropertiesBlock::set_current_match(Option<&str>)`, `row_widget(&str) -> Option<gtk::Widget>`, `pub(crate) current_row()`; `PropertyRow::set_matched(on, current, dark)` (was `(on, dark)`).
- `app::window::find_bar::FindBar::{new(&LiveEditor, &PropertiesBlock), widget, is_open, finder, entry, count_text, open, close, step(bool), refresh}`.
- `Pane::{can_find, find, find_for(&str), find_step(bool)}`; `SearchHits::give_way(&LiveEditor, &PropertiesBlock)`.
- `WinMsg::{Find, FindFor(String), FindStep(bool)}`; window field `find: [gio::SimpleAction; 3]`; actions `win.find` (`<Control>f`, an app accelerator), `win.find-next` and `win.find-previous` (`<Control>g` and `<Control><Shift>g`, a bubble-phase `ShortcutController` on the window, so a focused search entry handles them first, §6.1 G16); off with no note shown and for a plain (> 10 MB) note; the three messages do nothing while a dialog (or the quick switcher) is open.

**Verification:** container-verified (screenshots `task-7-shots/t7-*.png`, runs in Step 20); G2 audit safe (source read and `find_g2_audit` under Xvfb); fidelity r1 203 PASS, 0 FAIL; release bench all PASS, find on the 5,000-line note "the" (1,764 matches) found in 3.8 ms and matched again in 3.5 ms; PERF-01 keystroke with find open median 7.9 ms, p95 9.4 ms (rerun after `24e467e`); leak probe with find open PASS; `cargo test --workspace` 1026 passed.

The steps reproduce commits `53b9adb`, `6442aa4` (review round 1), `4c604d1` (Ben's matcher ruling), `2132833` (the core's match groups; the text as one phrase) and `24e467e` (review of the rulings: `find.rs`'s module doc) together: every step on top of `4bdc2ab`, except Step 2b, which needs the core branch merged at `1f30235`: the two new files whole, then each modified file's diff, verbatim from the commit (apply each with `git apply`; 4 lines of context). `po/burrow.pot` is regenerated, not applied.

- [x] **Step 1: The G2 audit (before any code)**

Download GtkSourceView 5.22.0's source into a scratch folder and read `gtksourceview/gtksourcesearchcontext.c`:

```sh
mkdir -p /tmp/gsv && cd /tmp/gsv
curl -sSfLO https://download.gnome.org/sources/gtksourceview/5.22/gtksourceview-5.22.0.tar.xz
tar -xJf gtksourceview-5.22.0.tar.xz
cd gtksourceview-5.22.0/gtksourceview
grep -n "iter_at_location\|iter_at_position\|get_iter_location\|gtk_text_view\|layout" gtksourcesearchcontext.c   # no output
grep -rln "gtk_text_view_get_iter_at_location" .                                                         # map, annotations, hover, gutter, gutter renderer marks, space drawer, vim/, and gtksourceview.c
grep -n "gtk_text_view_get_iter_at_location\|rgba_drop\|GDK_TYPE_RGBA" gtksourceview.c                     # 2746 (background grid, in snapshot_layer), 4733 (gtk_source_view_rgba_drop), 1578 (its drop target)
grep -n "visible-only" -A5 gtksourcesearchsettings.c                                                     # default TRUE
grep -n "No match style" gtksourcesearchcontext.c                                                        # the warning with highlight on and no scheme
```

Expect: the context uses only buffer iterators. Of the other `get_iter_at_location` callers, the map, annotations, hover, gutters, space drawing and Vim emulation are never enabled; the background grid is drawn from `snapshot_layer`, which `LiveView` doesn't chain up to; but `gtk_source_view_rgba_drop` is live through the `GdkRGBA` drop target the view adds in its init, so `LiveView::new` removes it. In the context (`gtk_text_iter_forward_search`, tag toggles); the view's hooks (`search_start_cb`, `gtk_source_view_ensure_redrawn_rect_is_highlighted`) use `gtk_text_view_get_line_at_y`. `visible-only` defaults to true, so set it false; `highlight` is a construct property defaulting to true, so build the context with it false. The Xvfb half of the audit is the fidelity check `find_g2_audit` (Step 15). Record both in `docs/editor-notes.md` (Step 17).

- [x] **Step 2: The core's part (nothing to apply here)**

`find.rs` needs `Query::phrase`, `match_groups` and `MatchGroup` from `burrow_core::search`. All three are in Task 1's final `search.rs` (reproduced in full in Task 1's section, with their tests, including `a_phrase_query_is_the_text_as_typed`). `Query::phrase` takes find's text as one phrase, exactly as typed, quotes and spaces at its ends included; only empty text is an empty query (Ben, 2026-11-26, §20). The first, search-context version of find used a helper, `front_value_keys`; the final `Finder` takes a match's property row from `MatchGroup::property`, and the helper was removed in `24e467e`.

- [x] **Step 3: Create `crates/burrow/src/editor/find.rs`**

```rust
//! ED-21: find in note. It matches as the vault search does (NAV-05; §20,
//! "Find in note matches as vault search does"): Burrow's own matcher,
//! `burrow_core::search::match_groups`, case- and accent-folded and across
//! formatting marks (§20). Its whole text is one phrase, exactly as typed,
//! quotes and spaces at its ends included (`Query::phrase`), as in GNOME
//! Text Editor (Ben, 2026-11-26). The matches are drawn by Burrow's match
//! layer (`LiveView::set_matches`), as the sidebar search's are.
//!
//! The current match is selected in the buffer, which reveals the syntax of
//! the element it is in (ED-03), and scrolled into view (§6.1 G10). With the
//! properties block showing, a match in the hidden front matter is its
//! property row's instead (§20): stepping onto it selects nothing, and the
//! pane highlights and scrolls to the row. Front-matter keys aren't
//! searched (NAV-05).
//!
//! An edit moves the drawn matches along at once; matching runs again
//! after a pause in the edits (`REFIND_DELAY`), off the keystroke path
//! (PERF-01).

use super::{LiveEditor, WeakEditor, to_pos};
use burrow_core::markdown::{Pos, Range};
use burrow_core::search::{MatchGroup, Query, match_groups};
use relm4::gtk::{glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// How long after the last edit the note is matched again.
const REFIND_DELAY: Duration = Duration::from_millis(150);

/// One match: where it is in the text (`range`, from its first piece's
/// start to its last piece's end: what is selected), the pieces drawn, and
/// the property row it belongs to when it is in a value of hidden front
/// matter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub range: Range,
    pub pieces: Vec<Range>,
    pub row: Option<String>,
}

/// Hears that the matches or the current one changed. `moved` is true when
/// the current match was stepped to (or jumped to as the text was typed),
/// so a row match's row should scroll into view.
type ChangeHandler = Rc<dyn Fn(bool)>;

/// What an edit did to the text, for moving the matches along until they
/// are found again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    /// Text inserted at `at`: `lines` line breaks, and `tail` bytes after
    /// the last one (all of it, without a break).
    Insert { at: Pos, lines: i32, tail: i32 },
    /// The text from `from` to `to` deleted.
    Delete { from: Pos, to: Pos },
}

impl Edit {
    pub(crate) fn insert(at: Pos, text: &str) -> Edit {
        // GTK's line breaks: \n, \r\n, \r and U+2029 (ED-01 keeps them all).
        let mut lines = 0;
        let mut tail = 0;
        let mut chars = text.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            let brk = match c {
                '\r' => {
                    if chars.peek().is_some_and(|(_, n)| *n == '\n') {
                        chars.next();
                        i + 2
                    } else {
                        i + 1
                    }
                }
                '\n' => i + 1,
                '\u{2029}' => i + c.len_utf8(),
                _ => continue,
            };
            lines += 1;
            tail = brk;
        }
        Edit::Insert {
            at,
            lines,
            tail: (text.len() - tail) as i32,
        }
    }

    /// Where `p` is after the edit, or `None` if the edit took it.
    fn map(self, p: Pos) -> Option<Pos> {
        match self {
            Edit::Insert { at, lines, tail } => Some(if p < at {
                p
            } else if p.line == at.line {
                if lines == 0 {
                    Pos::new(p.line, p.col + tail)
                } else {
                    Pos::new(p.line + lines, p.col - at.col + tail)
                }
            } else {
                Pos::new(p.line + lines, p.col)
            }),
            Edit::Delete { from, to } => {
                if p <= from {
                    Some(p)
                } else if p < to {
                    None
                } else if p.line == to.line {
                    Some(Pos::new(from.line, from.col + p.col - to.col))
                } else {
                    Some(Pos::new(p.line - (to.line - from.line), p.col))
                }
            }
        }
    }

    /// `r` after the edit, or `None` if the edit was inside it (matching
    /// again finds what is there now).
    pub(crate) fn shift(self, r: Range) -> Option<Range> {
        let (a, b) = match self {
            Edit::Insert { at, .. } => (at, at),
            Edit::Delete { from, to } => (from, to),
        };
        if r.end <= a {
            Some(r)
        } else if r.start >= b {
            Some(Range::new(self.map(r.start)?, self.map(r.end)?))
        } else {
            None
        }
    }
}

/// Which match Next (`forward`) or Previous goes to, among `spots` in text
/// order. From `current` when it is still where the user left it
/// (`on_current`: its text is still selected, or it is a row); otherwise
/// from the selection (`sel`, start and end): the first match after it, or
/// the last before it. Wraps around.
pub(crate) fn next_index(
    spots: &[Range],
    current: Option<usize>,
    on_current: bool,
    sel: (Pos, Pos),
    forward: bool,
) -> Option<usize> {
    let n = spots.len();
    if n == 0 {
        return None;
    }
    if let Some(i) = current.filter(|i| on_current && *i < n) {
        return Some(if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        });
    }
    let (a, b) = sel;
    Some(if forward {
        spots.iter().position(|r| r.start >= b).unwrap_or(0)
    } else {
        spots.iter().rposition(|r| r.start < a).unwrap_or(n - 1)
    })
}

/// "N of M" (or "M matches", "No matches"): the find bar's count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    /// The current match, counted from 1.
    pub current: Option<usize>,
    pub total: usize,
}

struct Shared {
    editor: WeakEditor,
    /// Finding (the bar is open).
    active: Cell<bool>,
    /// The text being found, as typed.
    text: RefCell<String>,
    /// The matches, in text order.
    spots: RefCell<Vec<Spot>>,
    current: Cell<Option<usize>>,
    /// Where typing searches from: the first match at or after it becomes
    /// current.
    anchor: Cell<Pos>,
    on_change: RefCell<Option<ChangeHandler>>,
    /// The buffer's insert and delete handlers that move the matches.
    handlers: RefCell<Vec<glib::SignalHandlerId>>,
    /// The pending match-again after an edit.
    refind: RefCell<Option<glib::SourceId>>,
}

/// One note's find in note (ED-21). Cheap to clone.
#[derive(Clone)]
pub struct Finder(Rc<Shared>);

impl Finder {
    pub fn new(editor: &LiveEditor) -> Finder {
        Finder(Rc::new(Shared {
            editor: editor.downgrade(),
            active: Cell::new(false),
            text: RefCell::default(),
            spots: RefCell::default(),
            current: Cell::new(None),
            anchor: Cell::new(Pos::default()),
            on_change: RefCell::default(),
            handlers: RefCell::default(),
            refind: RefCell::default(),
        }))
    }

    /// `f` hears every change to the matches or the current one.
    pub fn connect_changed(&self, f: impl Fn(bool) + 'static) {
        *self.0.on_change.borrow_mut() = Some(Rc::new(f));
    }

    pub fn is_active(&self) -> bool {
        self.0.active.get()
    }

    /// Start finding (the bar opened). Typing goes to the first match at
    /// or after `anchor`.
    pub fn start(&self, anchor: Pos) {
        self.0.anchor.set(anchor);
        if self.is_active() {
            return;
        }
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        self.0.active.set(true);
        ed.set_find_active(true);
        // The matches move with an edit until they are found again after a
        // pause: no flicker, and no matching on the keystroke path. Both
        // run before the buffer's own handler, while the iterators still
        // describe the text before the edit.
        let buffer = ed.buffer().clone();
        let weak = Rc::downgrade(&self.0);
        let ins = buffer.connect_insert_text(move |_, at, text| {
            shift_all(&weak, Edit::insert(to_pos(at), text));
        });
        let weak = Rc::downgrade(&self.0);
        let del = buffer.connect_delete_range(move |_, a, b| {
            let (a, b) = (to_pos(a).min(to_pos(b)), to_pos(a).max(to_pos(b)));
            shift_all(&weak, Edit::Delete { from: a, to: b });
        });
        self.0.handlers.borrow_mut().extend([ins, del]);
    }

    /// Stop finding (the bar closed): no matches drawn, and an edit clears
    /// matches as before. The selection stays.
    pub fn stop(&self) {
        if !self.0.active.replace(false) {
            return;
        }
        self.cancel_refind();
        self.0.spots.borrow_mut().clear();
        self.0.current.set(None);
        if let Some(ed) = self.0.editor.upgrade() {
            for h in self.0.handlers.take() {
                ed.buffer().disconnect(h);
            }
            ed.set_find_active(false);
            ed.view().set_matches(Vec::new());
            ed.view().set_current_match(Vec::new());
        }
        self.emit(false);
    }

    /// Find `text` (one phrase, as typed), and go to the first match at or
    /// after the anchor.
    pub fn set_text(&self, text: &str) {
        if !self.is_active() {
            return;
        }
        *self.0.text.borrow_mut() = text.to_string();
        self.0.current.set(None);
        self.find(true);
    }

    /// The text being found ("" for none).
    pub fn text(&self) -> String {
        self.0.text.borrow().clone()
    }

    /// The matches, in text order.
    pub fn spots(&self) -> Vec<Spot> {
        self.0.spots.borrow().clone()
    }

    /// The current match.
    pub fn current(&self) -> Option<Spot> {
        let i = self.0.current.get()?;
        self.0.spots.borrow().get(i).cloned()
    }

    pub fn count(&self) -> Count {
        Count {
            current: self.0.current.get().map(|i| i + 1),
            total: self.0.spots.borrow().len(),
        }
    }

    /// Next (Enter, Ctrl+G) or previous (Shift+Enter, Ctrl+Shift+G) match,
    /// wrapping around.
    pub fn step(&self, forward: bool) {
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        let (a, b) = selection(&ed);
        let on_current = self
            .current()
            .is_some_and(|s| s.row.is_some() || (s.range.start == a && s.range.end == b));
        let ranges: Vec<Range> = self.0.spots.borrow().iter().map(|s| s.range).collect();
        let i = next_index(&ranges, self.0.current.get(), on_current, (a, b), forward);
        self.go(&ed, i);
    }

    /// Find the matches again, keeping the current one: an edit paused, or
    /// Show Markdown Syntax was switched.
    pub fn refresh(&self) {
        if self.is_active() {
            self.cancel_refind();
            self.find(false);
        }
    }

    /// Match the note's text. `jump`: the text was typed, so the first
    /// match at or after the anchor becomes current (and is selected);
    /// otherwise the current match stays current if it is still there.
    fn find(&self, jump: bool) {
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        let was = self.current().map(|s| s.range);
        let query = Query::phrase(&self.0.text.borrow());
        let groups = if query.is_empty() {
            Vec::new()
        } else {
            match_groups(&ed.text(), &query)
        };
        let spots = spots(groups, ed.hidden_front_matter());
        let current = was.and_then(|r| spots.iter().position(|s| s.range == r));
        *self.0.spots.borrow_mut() = spots;
        self.0.current.set(current);
        if jump && !query.is_empty() {
            let anchor = self.0.anchor.get();
            let ranges: Vec<Range> = self.0.spots.borrow().iter().map(|s| s.range).collect();
            let i = next_index(&ranges, None, false, (anchor, anchor), true);
            self.go(&ed, i);
        } else {
            self.draw();
            self.emit(false);
        }
    }

    /// Match again once the edits pause.
    fn schedule_refind(&self) {
        self.cancel_refind();
        let weak = Rc::downgrade(&self.0);
        let id = glib::timeout_add_local_once(REFIND_DELAY, move || {
            if let Some(s) = weak.upgrade() {
                // It has run: its id must not be removed again.
                s.refind.take();
                Finder(s).refresh();
            }
        });
        *self.0.refind.borrow_mut() = Some(id);
    }

    fn cancel_refind(&self) {
        if let Some(id) = self.0.refind.take() {
            id.remove();
        }
    }

    /// Make match `i` the current one: select it and scroll to it, or, for
    /// a row's match, leave the text alone (the pane shows the row).
    fn go(&self, ed: &LiveEditor, i: Option<usize>) {
        self.0.current.set(i);
        if let Some(spot) = self.current() {
            let b = ed.buffer();
            if spot.row.is_none() {
                let v = ed.view();
                b.select_range(&v.iter_at(spot.range.end), &v.iter_at(spot.range.start));
                v.scroll_into_view(spot.range.start);
            } else {
                // The row shows the match: an earlier match's text doesn't
                // stay selected.
                let (a, z) = selection(ed);
                if a != z {
                    b.place_cursor(&ed.view().iter_at(a));
                }
            }
        }
        self.draw();
        self.emit(true);
    }

    /// Hand the text matches' pieces to the match layer.
    fn draw(&self) {
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        let spots = self.0.spots.borrow();
        let text: Vec<Range> = (spots.iter())
            .filter(|s| s.row.is_none())
            .flat_map(|s| s.pieces.iter().copied())
            .collect();
        let current = (self.0.current.get())
            .and_then(|i| spots.get(i))
            .filter(|s| s.row.is_none())
            .map(|s| s.pieces.clone())
            .unwrap_or_default();
        ed.view().set_matches(text);
        ed.view().set_current_match(current);
    }

    fn emit(&self, moved: bool) {
        let f = self.0.on_change.borrow().clone();
        if let Some(f) = f {
            f(moved);
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        if let Some(id) = self.refind.take() {
            id.remove();
        }
        if let Some(ed) = self.editor.upgrade() {
            for h in self.handlers.take() {
                ed.buffer().disconnect(h);
            }
        }
    }
}

/// An edit is on its way into the buffer: move the matches with it, and
/// match again once the edits pause.
fn shift_all(weak: &Weak<Shared>, edit: Edit) {
    let Some(s) = weak.upgrade() else { return };
    let current = s.current.get();
    let mut kept = None;
    let spots: Vec<Spot> = {
        let old = s.spots.borrow();
        (old.iter().enumerate())
            .filter_map(|(i, spot)| {
                let range = edit.shift(spot.range)?;
                let pieces = (spot.pieces.iter())
                    .map(|p| edit.shift(*p))
                    .collect::<Option<Vec<Range>>>()?;
                Some((
                    i,
                    Spot {
                        range,
                        pieces,
                        row: spot.row.clone(),
                    },
                ))
            })
            .enumerate()
            .map(|(j, (i, spot))| {
                if Some(i) == current {
                    kept = Some(j);
                }
                spot
            })
            .collect()
    };
    *s.spots.borrow_mut() = spots;
    s.current.set(kept);
    let f = Finder(s);
    f.draw();
    f.schedule_refind();
}

/// The selection's start and end (both the cursor when there is none).
fn selection(ed: &LiveEditor) -> (Pos, Pos) {
    let b = ed.buffer();
    let c = to_pos(&b.iter_at_mark(&b.get_insert()));
    let s = to_pos(&b.iter_at_mark(&b.selection_bound()));
    (c.min(s), c.max(s))
}

/// The core's matches as spots. §20: with the front matter hidden (`front`:
/// the properties block shows it), a match in a value is that row's; one
/// in the rest of it isn't counted (the core masks keys anyway).
/// Elsewhere, and with the front matter showing as text, a match is text.
pub(crate) fn spots(groups: Vec<MatchGroup>, front: Option<Range>) -> Vec<Spot> {
    (groups.into_iter())
        .filter_map(|g| {
            let pieces: Vec<Range> = (g.ranges.iter())
                .map(|r| {
                    Range::new(
                        Pos::new(g.line, r.start as i32),
                        Pos::new(g.line, r.end as i32),
                    )
                })
                .collect();
            let range = Range::new(pieces.first()?.start, pieces.last()?.end);
            let row = if front.is_some_and(|f| range.start < f.end) {
                Some(g.property?)
            } else {
                None
            };
            Some(Spot { range, pieces, row })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l1: i32, c1: i32, l2: i32, c2: i32) -> Range {
        Range::new(Pos::new(l1, c1), Pos::new(l2, c2))
    }

    #[test]
    fn an_insert_counts_its_line_breaks_and_tail() {
        let at = Pos::new(2, 3);
        assert_eq!(
            Edit::insert(at, "ab"),
            Edit::Insert {
                at,
                lines: 0,
                tail: 2
            }
        );
        assert_eq!(
            Edit::insert(at, "a\nbc\r\nd\re\u{2029}fgh"),
            Edit::Insert {
                at,
                lines: 4,
                tail: 3
            }
        );
        assert_eq!(
            Edit::insert(at, "é\n"),
            Edit::Insert {
                at,
                lines: 1,
                tail: 0
            }
        );
    }

    #[test]
    fn matches_move_with_an_insert() {
        let e = Edit::insert(Pos::new(1, 4), "xy");
        // Before it, on its line and after, or on a later line.
        assert_eq!(e.shift(r(1, 0, 1, 4)), Some(r(1, 0, 1, 4)));
        assert_eq!(e.shift(r(1, 4, 1, 7)), Some(r(1, 6, 1, 9)));
        assert_eq!(e.shift(r(2, 1, 2, 3)), Some(r(2, 1, 2, 3)));
        assert_eq!(e.shift(r(0, 1, 0, 3)), Some(r(0, 1, 0, 3)));
        // Inside it: found again by the context.
        assert_eq!(e.shift(r(1, 2, 1, 6)), None);
        let e = Edit::insert(Pos::new(1, 4), "a\nbc");
        assert_eq!(e.shift(r(1, 5, 1, 8)), Some(r(2, 3, 2, 6)));
        assert_eq!(e.shift(r(3, 0, 3, 2)), Some(r(4, 0, 4, 2)));
    }

    #[test]
    fn matches_move_with_a_delete() {
        let e = Edit::Delete {
            from: Pos::new(1, 2),
            to: Pos::new(3, 5),
        };
        assert_eq!(e.shift(r(1, 0, 1, 2)), Some(r(1, 0, 1, 2)));
        assert_eq!(e.shift(r(3, 5, 3, 9)), Some(r(1, 2, 1, 6)));
        assert_eq!(e.shift(r(4, 1, 4, 3)), Some(r(2, 1, 2, 3)));
        assert_eq!(e.shift(r(2, 0, 2, 4)), None);
        assert_eq!(e.shift(r(1, 1, 1, 4)), None);
        let e = Edit::Delete {
            from: Pos::new(0, 1),
            to: Pos::new(0, 3),
        };
        assert_eq!(e.shift(r(0, 4, 0, 6)), Some(r(0, 2, 0, 4)));
        assert_eq!(e.shift(r(1, 4, 1, 6)), Some(r(1, 4, 1, 6)));
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)] // one piece per match is the usual case
    fn groups_become_spots_and_front_matter_rows() {
        let g = |line, ranges: Vec<std::ops::Range<usize>>, property: Option<&str>| MatchGroup {
            line,
            ranges,
            property: property.map(str::to_string),
        };
        let front = Some(r(0, 0, 3, 0));
        let spots = spots(
            vec![
                g(1, vec![8..12], Some("status")),
                g(2, vec![0..4], None),
                g(5, vec![5..9, 11..15], None),
            ],
            front,
        );
        // The value's match is its row's; the rest of hidden front matter
        // doesn't count; a match over formatting marks is one spot with
        // its pieces, selected from the first to the last.
        assert_eq!(
            spots,
            vec![
                Spot {
                    range: r(1, 8, 1, 12),
                    pieces: vec![r(1, 8, 1, 12)],
                    row: Some("status".into()),
                },
                Spot {
                    range: r(5, 5, 5, 15),
                    pieces: vec![r(5, 5, 5, 9), r(5, 11, 5, 15)],
                    row: None,
                },
            ]
        );
        // Front matter shown as text: every match is text.
        let shown = super::spots(vec![g(1, vec![8..12], Some("status"))], None);
        assert_eq!(shown[0].row, None);
    }

    #[test]
    fn next_and_previous_wrap_and_follow_the_cursor() {
        let spots = [r(0, 0, 0, 2), r(2, 0, 2, 2), r(5, 3, 5, 5)];
        let at = |l, c| (Pos::new(l, c), Pos::new(l, c));
        // From the current match.
        assert_eq!(next_index(&spots, Some(0), true, at(9, 9), true), Some(1));
        assert_eq!(next_index(&spots, Some(2), true, at(0, 0), true), Some(0));
        assert_eq!(next_index(&spots, Some(0), true, at(9, 9), false), Some(2));
        // The user moved: from the cursor, or the selection's ends.
        assert_eq!(next_index(&spots, Some(0), false, at(3, 0), true), Some(2));
        assert_eq!(next_index(&spots, Some(0), false, at(3, 0), false), Some(1));
        assert_eq!(next_index(&spots, None, false, at(6, 0), true), Some(0));
        assert_eq!(next_index(&spots, None, false, at(0, 0), false), Some(2));
        assert_eq!(next_index(&spots, None, false, at(0, 0), true), Some(0));
        let sel = (Pos::new(2, 0), Pos::new(2, 2));
        assert_eq!(next_index(&spots, None, false, sel, true), Some(2));
        assert_eq!(next_index(&spots, None, false, sel, false), Some(0));
        assert_eq!(next_index(&[], None, false, at(0, 0), true), None);
    }
}
```

- [x] **Step 4: Create `crates/burrow/src/app/window/find_bar.rs`**

```rust
//! ED-21: the find bar above a note (Ctrl+F), in GNOME Text Editor's form:
//! a search entry, the count ("2 of 7"), and Previous and Next buttons.
//! Typing searches as you type (case-insensitive, literal text); Enter and
//! Shift+Enter, and Ctrl+G and Ctrl+Shift+G, go to the next and previous
//! match, wrapping around; Esc closes the bar and puts focus back in the
//! note with the current match selected. The finding is
//! `editor::find::Finder`'s; this is the bar, and the property rows a match
//! in hidden front matter belongs to (§20).

use crate::app::search_view::key_mods;
use crate::editor::find::{Count, Finder};
use crate::editor::{LiveEditor, WeakEditor};
use crate::i18n::{gettext, gettext_f, ngettext_f};
use crate::properties::{PropertiesBlock, WeakBlock};
use relm4::gtk::{self, gdk, glib, prelude::*};
use relm4::view;
use std::rc::Rc;

/// Space kept between a stepped-to property row and the view's edge, in px.
const ROW_MARGIN: f64 = 24.0;

struct Inner {
    bar: gtk::SearchBar,
    entry: gtk::SearchEntry,
    count: gtk::Label,
    finder: Finder,
    editor: WeakEditor,
    block: WeakBlock,
}

/// One note's find bar. Cheap to clone.
#[derive(Clone)]
pub struct FindBar(Rc<Inner>);

impl FindBar {
    /// The bar for `editor`'s note, whose front matter `block` shows.
    pub fn new(editor: &LiveEditor, block: &PropertiesBlock) -> FindBar {
        let placeholder = gettext("Find in note");
        let previous_tip = gettext_f(
            "Previous Match ({shortcut})",
            &[("shortcut", &shortcut_label("<Control><Shift>g"))],
        );
        let next_tip = gettext_f(
            "Next Match ({shortcut})",
            &[("shortcut", &shortcut_label("<Control>g"))],
        );
        view! {
            bar = gtk::SearchBar {
                set_show_close_button: true,
                add_css_class: "find-bar",

                #[wrap(Some)]
                set_child = &gtk::Box {
                    set_spacing: 6,

                    #[name = "entry"]
                    gtk::SearchEntry {
                        set_placeholder_text: Some(&placeholder),
                        set_width_chars: 28,
                        update_property: &[gtk::accessible::Property::Label(&placeholder)],
                    },
                    #[name = "count"]
                    gtk::Label {
                        add_css_class: "dim-label",
                        add_css_class: "numeric",
                        set_width_chars: 9,
                        set_xalign: 0.0,
                    },
                    gtk::Box {
                        add_css_class: "linked",

                        #[name = "previous_button"]
                        gtk::Button {
                            set_icon_name: "go-up-symbolic",
                            set_tooltip_text: Some(&previous_tip),
                        },
                        #[name = "next_button"]
                        gtk::Button {
                            set_icon_name: "go-down-symbolic",
                            set_tooltip_text: Some(&next_tip),
                        },
                    },
                },
            }
        }
        let finder = Finder::new(editor);
        let me = FindBar(Rc::new(Inner {
            bar,
            entry,
            count,
            finder,
            editor: editor.downgrade(),
            block: block.downgrade(),
        }));
        let weak = Rc::downgrade(&me.0);
        let with = move |f: fn(&FindBar)| {
            let weak = weak.clone();
            move || {
                if let Some(i) = weak.upgrade() {
                    f(&FindBar(i));
                }
            }
        };
        let changed = with(|b| {
            let text = b.0.entry.text();
            // The same text again (Ctrl+F filled it in already) doesn't
            // jump back to the first match.
            if text.as_str() != b.0.finder.text() {
                b.0.finder.set_text(&text);
            }
        });
        me.0.entry.connect_search_changed(move |_| changed());
        let next = with(|b| b.step(true));
        me.0.entry.connect_activate(move |_| next());
        let next = with(|b| b.step(true));
        me.0.entry.connect_next_match(move |_| next());
        let previous = with(|b| b.step(false));
        me.0.entry.connect_previous_match(move |_| previous());
        let close = with(|b| b.close());
        me.0.entry.connect_stop_search(move |_| close());
        let next = with(|b| b.step(true));
        next_button.connect_clicked(move |_| next());
        let previous = with(|b| b.step(false));
        previous_button.connect_clicked(move |_| previous());
        // The close button.
        let close = with(|b| {
            if !b.0.bar.is_search_mode() && b.0.finder.is_active() {
                b.close();
            }
        });
        me.0.bar
            .connect_search_mode_enabled_notify(move |_| close());
        // Shift+Enter: the entry's own activate takes no modifiers.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let previous = with(|b| b.step(false));
        keys.connect_key_pressed(move |_, key, _, mods| {
            let enter = matches!(
                key,
                gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
            );
            if enter && key_mods(mods) == gdk::ModifierType::SHIFT_MASK {
                previous();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        me.0.entry.add_controller(keys);
        let weak = Rc::downgrade(&me.0);
        me.0.finder.connect_changed(move |moved| {
            if let Some(i) = weak.upgrade() {
                FindBar(i).show_matches(moved);
            }
        });
        me
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.0.bar.upcast_ref()
    }

    pub fn is_open(&self) -> bool {
        self.0.finder.is_active()
    }

    pub fn finder(&self) -> &Finder {
        &self.0.finder
    }

    pub fn entry(&self) -> &gtk::SearchEntry {
        &self.0.entry
    }

    /// The count as shown ("2 of 7"; the checks).
    pub fn count_text(&self) -> String {
        self.0.count.label().to_string()
    }

    /// Ctrl+F: open the bar, or with it open, focus its entry again. A
    /// selection on one line in the note is the text to find (§20, as
    /// GNOME Text Editor does); either way the entry's text is selected.
    pub fn open(&self) {
        let Some(ed) = self.0.editor.upgrade() else {
            return;
        };
        let b = ed.buffer();
        let (start, end) = b.selection_bounds().unwrap_or_else(|| {
            let it = b.iter_at_mark(&b.get_insert());
            (it, it)
        });
        let picked = (start != end && start.line() == end.line())
            .then(|| b.text(&start, &end, true).to_string());
        let anchor = burrow_core::markdown::Pos::new(start.line(), start.line_index());
        let opening = !self.is_open();
        if opening {
            self.0.finder.start(anchor);
            self.0.bar.set_search_mode(true);
        }
        let entry_text = self.0.entry.text().to_lowercase();
        if let Some(text) = picked.filter(|t| t.to_lowercase() != entry_text) {
            if !opening {
                self.0.finder.start(anchor);
            }
            self.0.entry.set_text(&text);
            self.0.finder.set_text(&text);
        } else if opening {
            // The last text, found again from here.
            self.0.finder.set_text(&self.0.entry.text());
        }
        self.0.entry.grab_focus();
        self.0.entry.select_region(0, -1);
    }

    /// Esc, or the close button: the matches go, and focus goes back to the
    /// note, with the current match selected.
    pub fn close(&self) {
        self.0.finder.stop();
        self.0.bar.set_search_mode(false);
        if let Some(ed) = self.0.editor.upgrade() {
            ed.view().grab_focus();
        }
    }

    /// Next or previous match (Enter, Shift+Enter, Ctrl+G, Ctrl+Shift+G, the
    /// buttons).
    pub fn step(&self, forward: bool) {
        if self.is_open() {
            self.0.finder.step(forward);
        }
    }

    /// Show Markdown Syntax was switched: front-matter matches move between
    /// the rows and the text.
    pub fn refresh(&self) {
        if self.is_open() {
            self.0.finder.refresh();
        }
    }

    /// The count, and the rows' highlights; a row stepped onto scrolls
    /// into view.
    fn show_matches(&self, moved: bool) {
        let typed = !self.0.entry.text().is_empty();
        let count = count_label(self.0.finder.count(), typed);
        // ED-23: the count is the entry's description, so a screen reader
        // reads "2 of 7" or "No matches" with it.
        self.0
            .entry
            .update_property(&[gtk::accessible::Property::Description(&count)]);
        self.0.count.set_label(&count);
        let Some(block) = self.0.block.upgrade() else {
            return;
        };
        let spots = self.0.finder.spots();
        let mut keys: Vec<String> = spots.iter().filter_map(|s| s.row.clone()).collect();
        keys.dedup();
        block.set_matches(&keys);
        let current = self.0.finder.current().and_then(|s| s.row);
        block.set_current_match(current.as_deref());
        if moved
            && let Some(key) = current
            && let Some(ed) = self.0.editor.upgrade()
            && let Some(row) = block.row_widget(&key)
        {
            scroll_to_row(&ed, &row);
        }
    }
}

/// "2 of 7", "7 matches" (none is current yet: the note was edited), or
/// "No matches"; nothing before anything is typed.
fn count_label(count: Count, typed: bool) -> String {
    let total = count.total.to_string();
    match (count.current, count.total) {
        _ if !typed => String::new(),
        (_, 0) => gettext("No matches"),
        (Some(n), _) => gettext_f(
            // Translators: find in note's count: the current match and how
            // many there are in the note, e.g. "2 of 7".
            "{current} of {total}",
            &[("current", &n.to_string()), ("total", &total)],
        ),
        (None, n) => ngettext_f(
            // Translators: find in note's count when no match is current
            // (the note was edited), e.g. "7 matches".
            "{total} match",
            "{total} matches",
            n as u32,
            &[("total", &total)],
        ),
    }
}

/// A shortcut as GTK writes it for this locale ("Shift+Ctrl+G").
fn shortcut_label(accel: &str) -> String {
    gtk::accelerator_parse(accel)
        .map(|(key, mods)| gtk::accelerator_get_label(key, mods).to_string())
        .unwrap_or_default()
}

/// §20: a match in a front-matter value: scroll the properties row into
/// view, as little as it takes. The header scrolls with the text (ED-24),
/// so the row's place in the view's coordinates is where it shows.
fn scroll_to_row(ed: &LiveEditor, row: &gtk::Widget) {
    let view = ed.view();
    let (Some(adj), Some(bounds)) = (view.vadjustment(), row.compute_bounds(view)) else {
        return;
    };
    let (y, h) = (bounds.y() as f64, bounds.height() as f64);
    let page = view.height() as f64;
    let delta = if y < 0.0 {
        y - ROW_MARGIN
    } else if y + h > page {
        y + h - page + ROW_MARGIN
    } else {
        return;
    };
    adj.set_value((adj.value() + delta).max(0.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_reads_n_of_m() {
        let c = |current, total| Count { current, total };
        assert_eq!(count_label(c(Some(2), 7), true), "2 of 7");
        assert_eq!(count_label(c(None, 7), true), "7 matches");
        assert_eq!(count_label(c(None, 1), true), "1 match");
        assert_eq!(count_label(c(None, 0), true), "No matches");
        assert_eq!(count_label(c(None, 0), false), "");
    }
}
```

- [x] **Step 5: Modify `crates/burrow/src/editor/mod.rs`**

`pub mod find`; the `find_active` flag, so an edit no longer clears the matches while find owns them; `set_find_active` and `hidden_front_matter`.

```diff
diff --git a/crates/burrow/src/editor/mod.rs b/crates/burrow/src/editor/mod.rs
index 57d38a4..86aea74 100644
--- a/crates/burrow/src/editor/mod.rs
+++ b/crates/burrow/src/editor/mod.rs
@@ -3,8 +3,9 @@
 //! The buffer always holds exactly the file's text (ED-01). Styling is tags;
 //! syntax hides with an invisible tag unless its element is active (ED-03).
 
 pub mod complete;
+pub mod find;
 pub mod images;
 pub mod links;
 mod overlays;
 pub mod palette;
@@ -166,8 +167,11 @@ struct Inner {
     /// that isn't valid (Ben, 2026-11-23).
     front_warning: gtk::Image,
     /// Where the warning was last moved to.
     front_warning_at: Cell<Option<(i32, i32)>>,
+    /// ED-21: find in note owns the matches drawn: it moves them with the
+    /// edits and finds them again, so an edit doesn't clear them.
+    find_active: Cell<bool>,
 }
 
 impl Inner {
     fn disconnect_adjustment(&self) {
@@ -255,8 +259,9 @@ impl LiveEditor {
             complete,
             on_front_matter: RefCell::new(None),
             front_warning,
             front_warning_at: Cell::new(None),
+            find_active: Cell::new(false),
         });
         *inner.me.borrow_mut() = Rc::downgrade(&inner);
         inner.install_completion();
         inner.apply_palette();
@@ -390,10 +395,13 @@ impl LiveEditor {
         let w = Rc::downgrade(&inner);
         inner.buffer.connect_changed(move |_| {
             if let Some(i) = w.upgrade() {
                 // NAV-05: search matches were found in the text as it was;
-                // any change (an edit, a load, a reload) clears them.
-                i.view.set_matches(Vec::new());
+                // any change (an edit, a load, a reload) clears them. Find
+                // in note's follow the edit instead (ED-21, `find`).
+                if !i.find_active.get() {
+                    i.view.set_matches(Vec::new());
+                }
                 Inner::schedule(&i);
             }
         });
         let w = Rc::downgrade(&inner);
@@ -608,8 +616,21 @@ impl LiveEditor {
     pub fn set_matches(&self, ranges: Vec<Range>) {
         self.inner.view.set_matches(ranges);
     }
 
+    /// ED-21: find in note owns the drawn matches while it is open: an
+    /// edit no longer clears them (`find::Finder` moves them along).
+    pub fn set_find_active(&self, on: bool) {
+        self.inner.find_active.set(on);
+    }
+
+    /// ED-05: the front matter's range while it is hidden (the properties
+    /// block shows it instead), or `None`: Show Markdown Syntax is on, the
+    /// block is open for typing or isn't valid, or there is none.
+    pub fn hidden_front_matter(&self) -> Option<Range> {
+        self.inner.hidden_front_matter()
+    }
+
     /// The search matches drawn now (the fidelity checks).
     pub fn matches(&self) -> Vec<Range> {
         self.inner.view.matches()
     }
```

- [x] **Step 6: Modify `crates/burrow/src/editor/view.rs`**

The current match (drawn in `hit_current_bg`), and `scroll_into_view` (§6.1 G10, through the shared mark).

```diff
diff --git a/crates/burrow/src/editor/view.rs b/crates/burrow/src/editor/view.rs
index 2ca3313..7c3c710 100644
--- a/crates/burrow/src/editor/view.rs
+++ b/crates/burrow/src/editor/view.rs
@@ -87,8 +87,11 @@ mod imp {
         /// (ED-07).
         pub unresolved: RefCell<Vec<Range>>,
         /// Search matches (NAV-05), each on one line, drawn under the text.
         pub matches: RefCell<Vec<Range>>,
+        /// Find in note's current match (ED-21), drawn stronger than the
+        /// rest.
+        pub current: RefCell<Vec<Range>>,
         pub palette: RefCell<Option<Palette>>,
         pub line_width: Cell<LineWidth>,
         pub margin: Cell<i32>,
         pub on_margin: RefCell<Option<MarginCallback>>,
@@ -166,8 +169,15 @@ impl LiveView {
         view.set_bottom_margin(120);
         // R1 lines are one height, wrapped or not: the body line height alone sets it.
         view.set_pixels_inside_wrap(0);
         view.add_css_class("burrow-editor");
+        // §6.1 G2: GtkSourceView adds a drop target for colours
+        // (`gtk_source_view_rgba_drop`) that maps the drop point with
+        // `gtk_text_view_get_iter_at_location`, which aborts over hidden
+        // text. Burrow has no use for a dropped colour: remove it.
+        for c in rgba_drop_targets(&view) {
+            view.remove_controller(&c);
+        }
         view
     }
 
     pub fn set_decos(&self, decos: Vec<Deco>, skips: std::collections::HashMap<i32, i32>) {
@@ -207,8 +217,23 @@ impl LiveView {
     pub fn matches(&self) -> Vec<Range> {
         self.imp().matches.borrow().clone()
     }
 
+    /// ED-21: find in note's current match (its pieces, several when it
+    /// spans formatting marks), drawn in a stronger tint than the other
+    /// matches (THEME-01); empty draws none.
+    pub fn set_current_match(&self, pieces: Vec<Range>) {
+        if *self.imp().current.borrow() != pieces {
+            *self.imp().current.borrow_mut() = pieces;
+            self.queue_draw();
+        }
+    }
+
+    /// The current match's pieces drawn now.
+    pub fn current_match(&self) -> Vec<Range> {
+        self.imp().current.borrow().clone()
+    }
+
     /// The drawn width of each match, in px, summed over its display-line
     /// pieces (the fidelity checks: a match beside hidden syntax still has
     /// its box).
     pub fn match_widths(&self) -> Vec<i32> {
@@ -399,8 +424,23 @@ impl LiveView {
         };
         self.scroll_to_mark(&mark, 0.0, true, 0.0, yalign);
     }
 
+    /// Scroll as little as brings `p` into view, a margin from the edges
+    /// (ED-21's stepping). §6.1 G10, as `scroll_to_pos`.
+    pub fn scroll_into_view(&self, p: Pos) {
+        let b = self.buffer();
+        let it = self.iter_at(p);
+        let mark = match b.mark("burrow-scroll") {
+            Some(m) => {
+                b.move_mark(&m, &it);
+                m
+            }
+            None => b.create_mark(Some("burrow-scroll"), &it, true),
+        };
+        self.scroll_to_mark(&mark, 0.15, false, 0.0, 0.0);
+    }
+
     fn line_top(&self, line: i32) -> (i32, i32) {
         self.line_yrange(&self.iter_at(Pos::new(line, 0)))
     }
 
@@ -536,8 +576,9 @@ impl LiveView {
                 }
             }
         }
         // After the pills, so a match inside one shows on top of its tint.
+        let current = self.imp().current.borrow();
         for range in self.imp().matches.borrow().iter() {
             if range.start.line != range.end.line
                 || range.start.line < first
                 || range.start.line > last
@@ -551,9 +592,14 @@ impl LiveView {
                 if x2 - x1 <= 2.0 * MATCH_PAD && starts && ends {
                     continue;
                 }
                 let rect = graphene::Rect::new(x1, a.y() as f32, x2 - x1, a.height() as f32);
-                rounded(snapshot, rect, MATCH_RADIUS, &pal.hit_bg);
+                let color = if current.contains(range) {
+                    &pal.hit_current_bg
+                } else {
+                    &pal.hit_bg
+                };
+                rounded(snapshot, rect, MATCH_RADIUS, color);
             }
         }
         for (at, kind) in self.imp().icons.borrow().iter() {
             if at.line < first || at.line > last {
@@ -571,8 +617,21 @@ impl LiveView {
         }
     }
 }
 
+/// GtkSourceView's colour drop targets on `w` (§6.1 G2): none on a
+/// `LiveView` once `new` has run (the fidelity checks).
+pub fn rgba_drop_targets(w: &impl IsA<gtk::Widget>) -> Vec<gtk::DropTarget> {
+    let controllers = w.observe_controllers();
+    (0..controllers.n_items())
+        .filter_map(|i| controllers.item(i).and_downcast::<gtk::DropTarget>())
+        .filter(|d| {
+            d.formats()
+                .is_some_and(|f| f.contains_type(gdk::RGBA::static_type()))
+        })
+        .collect()
+}
+
 /// Dashed underline of an unresolved wikilink (R1: 1 px dashes).
 const DASH: f32 = 3.0;
 const DASH_GAP: f32 = 2.0;
 /// How far above a line's bottom the dashes sit, in px.
```

- [x] **Step 7: Modify `crates/burrow/src/editor/palette.rs`**

`hit_current_bg`: GNOME orange 2 at 85% (light), orange 3 at 55% (dark).

```diff
diff --git a/crates/burrow/src/editor/palette.rs b/crates/burrow/src/editor/palette.rs
index eb88f15..faa322d 100644
--- a/crates/burrow/src/editor/palette.rs
+++ b/crates/burrow/src/editor/palette.rs
@@ -64,8 +64,11 @@ pub struct Palette {
     pub unresolved: RGBA,
     /// A search match (NAV-05, board C2's `.hit`, the generator's `--hit`):
     /// GNOME's yellow under the text, in the results and in the note.
     pub hit_bg: RGBA,
+    /// Find in note's current match (ED-21): GNOME's orange, stronger than
+    /// the other matches' yellow.
+    pub hit_current_bg: RGBA,
     callouts: [CalloutColors; 4],
 }
 
 impl Palette {
@@ -100,8 +103,10 @@ impl Palette {
                 mark_bg,
                 unresolved,
                 // GNOME's yellow 3 (`@yellow_3`) at 45%.
                 hit_bg: rgba(0xf6d32d, 0.45),
+                // GNOME's orange 3 (`@orange_3`) at 55%.
+                hit_current_bg: rgba(0xff7800, 0.55),
                 callouts: [
                     CalloutColors {
                         bg: rgba(0x3584e4, 0.17),
                         fg: rgb(0xa8cdf5),
@@ -137,8 +142,10 @@ impl Palette {
                 mark_bg,
                 unresolved,
                 // GNOME's yellow 2 (`@yellow_2`) at 75%.
                 hit_bg: rgba(0xf8e45c, 0.75),
+                // GNOME's orange 2 (`@orange_2`) at 85%.
+                hit_current_bg: rgba(0xffa348, 0.85),
                 callouts: [
                     CalloutColors {
                         bg: rgb(0xe6effb),
                         fg: rgb(0x0457ad),
@@ -207,8 +214,9 @@ mod tests {
         // Sampled from the highlighted word on board R1.
         assert_eq!(p.highlight_bg, rgb(0xfbef9d));
         // C2's search match (`--hit`).
         assert_eq!(p.hit_bg, rgba(0xf8e45c, 0.75));
+        assert_eq!(p.hit_current_bg, rgba(0xffa348, 0.85));
     }
 
     #[test]
     fn dark_values_match_the_mockup_generator() {
@@ -218,8 +226,9 @@ mod tests {
         assert_eq!(p.callout(CalloutKind::Tip).fg, rgb(0x8ff0a4));
         // Sampled from the highlighted word on board R2.
         assert_eq!(p.highlight_bg, rgb(0x625723));
         assert_eq!(p.hit_bg, rgba(0xf6d32d, 0.45));
+        assert_eq!(p.hit_current_bg, rgba(0xff7800, 0.55));
     }
 
     #[test]
     fn accent_colours_follow_the_accent() {
```

- [x] **Step 8: Modify `crates/burrow/src/properties/mod.rs`**

The current-match row, and `row_widget` for scrolling to it.

```diff
diff --git a/crates/burrow/src/properties/mod.rs b/crates/burrow/src/properties/mod.rs
index 5f9cadf..36248cf 100644
--- a/crates/burrow/src/properties/mod.rs
+++ b/crates/burrow/src/properties/mod.rs
@@ -213,8 +213,10 @@ struct Inner {
     /// Show Markdown Syntax is on (ED-06).
     raw: Cell<bool>,
     /// NAV-05: the keys whose values hold a search match (§20).
     matches: RefCell<Vec<String>>,
+    /// ED-21: the key whose value holds find in note's current match.
+    current_match: RefCell<Option<String>>,
     /// False on a note Burrow won't change: values have no editors.
     editable: Cell<bool>,
     on_edit: RefCell<Option<EditHandler>>,
     on_notice: RefCell<Option<NoticeHandler>>,
@@ -495,8 +497,9 @@ impl PropertiesBlock {
             add_open: Cell::new(false),
             parsed: RefCell::new(Parsed::None),
             raw: Cell::new(false),
             matches: RefCell::default(),
+            current_match: RefCell::default(),
             editable: Cell::new(true),
             on_edit: RefCell::default(),
             on_notice: RefCell::default(),
             lookup: RefCell::default(),
@@ -869,8 +872,31 @@ impl PropertiesBlock {
         *self.0.matches.borrow_mut() = keys.to_vec();
         self.show_matches();
     }
 
+    /// ED-21: the row whose value holds find in note's current match (§20)
+    /// is highlighted more strongly than the other matched rows; `None`
+    /// for none.
+    pub fn set_current_match(&self, key: Option<&str>) {
+        *self.0.current_match.borrow_mut() = key.map(str::to_string);
+        self.show_matches();
+    }
+
+    /// The row holding the current match now (the fidelity checks).
+    pub(crate) fn current_row(&self) -> Option<String> {
+        let current = self.0.current_match.borrow();
+        (self.0.rows.borrow().iter())
+            .map(|r| r.model().key.clone())
+            .find(|k| current.as_ref() == Some(k))
+    }
+
+    /// The widget of the row for `key` (find in note scrolls it into view).
+    pub fn row_widget(&self, key: &str) -> Option<gtk::Widget> {
+        (self.0.rows.borrow().iter())
+            .find(|r| r.model().key == key)
+            .map(|r| r.widget().clone().upcast())
+    }
+
     /// The keys highlighted now (the fidelity checks).
     pub(crate) fn matched_rows(&self) -> Vec<String> {
         let keys = self.0.matches.borrow();
         (self.0.rows.borrow().iter())
@@ -880,11 +906,13 @@ impl PropertiesBlock {
     }
 
     fn show_matches(&self) {
         let keys = self.0.matches.borrow();
+        let current = self.0.current_match.borrow();
         let dark = adw::StyleManager::default().is_dark();
         for row in self.0.rows.borrow().iter() {
-            row.set_matched(keys.contains(&row.model().key), dark);
+            let key = &row.model().key;
+            row.set_matched(keys.contains(key), current.as_ref() == Some(key), dark);
         }
     }
 
     /// ED-06: Show Markdown Syntax hides the block.
```

- [x] **Step 9: Modify `crates/burrow/src/properties/row.rs`**

`set_matched` takes `current`.

```diff
diff --git a/crates/burrow/src/properties/row.rs b/crates/burrow/src/properties/row.rs
index bd396a2..41be6a7 100644
--- a/crates/burrow/src/properties/row.rs
+++ b/crates/burrow/src/properties/row.rs
@@ -463,11 +463,17 @@ impl PropertyRow {
 
     /// NAV-05: a search match is in this row's value (§20, milestone 6):
     /// the value gets C2's yellow (`.search-match` in `style.css`), the
     /// dark style's when `dark`: the style manager's, which the app's CSS
-    /// media query doesn't follow (§6.1 G21).
-    pub fn set_matched(&self, on: bool, dark: bool) {
-        for (class, want) in [("search-match", on), ("search-match-dark", on && dark)] {
+    /// media query doesn't follow (§6.1 G21). ED-21: find in note's
+    /// `current` match gets the stronger orange (`.search-match-current`).
+    pub fn set_matched(&self, on: bool, current: bool, dark: bool) {
+        let on = on || current;
+        for (class, want) in [
+            ("search-match", on),
+            ("search-match-current", current),
+            ("search-match-dark", on && dark),
+        ] {
             if want {
                 self.slot.add_css_class(class);
             } else {
                 self.slot.remove_css_class(class);
```

- [x] **Step 10: Modify `crates/burrow/src/style.css`**

The current row's orange, light and dark (§6.1 G21: the dark class, not a media query).

```diff
diff --git a/crates/burrow/src/style.css b/crates/burrow/src/style.css
index 4989966..f93f246 100644
--- a/crates/burrow/src/style.css
+++ b/crates/burrow/src/style.css
@@ -428,8 +428,12 @@ dialog.quick-switcher box.complete-hints label.dim-label {
 }
 /* Dark: a class from the style manager, not `@media (prefers-color-scheme)`,
    which the app's provider doesn't follow (spec §6.1 G21). */
 .property-value.search-match.search-match-dark { background-color: alpha(@yellow_3, 0.45); }
+/* ED-21: find in note's current match, when it is in this value: GNOME's
+   orange, as the editor draws the current match in the text (THEME-01). */
+.property-value.search-match.search-match-current { background-color: alpha(@orange_2, 0.85); }
+.property-value.search-match.search-match-current.search-match-dark { background-color: alpha(@orange_3, 0.55); }
 
 /* The Tags section (NAV-01, board A1): under the tree, in the same list.
    Its "Tags" heading is an item of the list that can't be selected; its row
    takes no tint. The tag rows take the tree's tints. */
```

- [x] **Step 11: Modify `crates/burrow/src/app/window/pane.rs`**

The bar above the header; `can_find`, `find`, `find_for`, `find_step`; `set_search` and `set_raw` defer to an open bar; `SearchHits::give_way`; the probe tracks the bar.

```diff
diff --git a/crates/burrow/src/app/window/pane.rs b/crates/burrow/src/app/window/pane.rs
index 895e348..a510693 100644
--- a/crates/burrow/src/app/window/pane.rs
+++ b/crates/burrow/src/app/window/pane.rs
@@ -8,8 +8,9 @@
 //! about 200 ms to lay out for 1 MB, and an empty one that is then filled
 //! takes a few. Until the load, the pane is "not loaded": it holds no text
 //! of the note's, so it never saves.
 
+use super::find_bar::FindBar;
 use super::notice::{DiskNotice, NoticeAction, NoticeKind};
 use crate::app::probe;
 use crate::app::vault::{Vault, WeakVault};
 use crate::app::{follow, suggest};
@@ -229,8 +230,17 @@ impl SearchHits {
             }
         });
     }
 
+    /// ED-21: the find bar opened, and its matches replace the search's in
+    /// this note. They don't come back when it closes.
+    pub(crate) fn give_way(&mut self, e: &LiveEditor, block: &PropertiesBlock) {
+        self.query = None;
+        self.hits.clear();
+        e.set_matches(Vec::new());
+        block.set_matches(&[]);
+    }
+
     /// The text changed: the matches no longer fit it. The editor clears
     /// its own.
     pub(crate) fn forget(&mut self, block: &PropertiesBlock) {
         if !self.hits.is_empty() {
@@ -311,8 +321,10 @@ pub struct Pane {
     /// Where to scroll to once the note has loaded (LINK-01, LINK-03).
     heading: Rc<RefCell<Option<Goto>>>,
     /// NAV-05: the search matches shown in the note.
     search: Rc<RefCell<SearchHits>>,
+    /// ED-21: the find bar; none for a plain, too-large note (§20).
+    find: Option<FindBar>,
     full: PathBuf,
     doc: Rc<RefCell<NoteDoc>>,
     body: Body,
     header: NoteHeader,
@@ -602,8 +614,9 @@ impl Pane {
         let note_folder = NoteFolder::default();
         let follow = FollowSlot::default();
         let tag = TagSlot::default();
         let search = Rc::new(RefCell::new(SearchHits::default()));
+        let mut find = None;
 
         // The text area. A fresh editor, empty until the first paint.
         let (body, view): (Body, gtk::TextView) = match opened.read_only {
             Some(ReadOnly::TooLarge) => {
@@ -670,8 +683,11 @@ impl Pane {
                     b.set_header_active(on);
                 }
             });
             properties.set_editable(opened.read_only.is_none());
+            // ED-21: find works in a read-only note that shows live, not in
+            // a plain one (§20).
+            find = Some(FindBar::new(editor, &properties));
             SearchHits::clear_on_change(&search, editor.buffer(), &properties, &loaded);
             let toast = on_toast.clone();
             properties.connect_notice(move |text| toast(text));
             // Weak: the editor's handler above holds the block.
@@ -712,8 +728,12 @@ impl Pane {
             if let Body::Live(e) = &body {
                 let w = e.downgrade();
                 items.push(("editor", Box::new(move || w.upgrade().is_some())));
             }
+            if let Some(f) = &find {
+                let w = f.widget().downgrade();
+                items.push(("find bar", Box::new(move || w.upgrade().is_some())));
+            }
             probe::track(items);
         }
 
         let banner = adw::Banner::builder().revealed(false).build();
@@ -723,15 +743,20 @@ impl Pane {
             .orientation(gtk::Orientation::Vertical)
             .build();
         root.append(&banner);
         root.append(notice.widget());
+        // ED-21: above the title and the text, as in GNOME Text Editor.
+        if let Some(f) = &find {
+            root.append(f.widget());
+        }
         root.append(header.widget());
 
         let pane = Pane {
             rel: rel.to_path_buf(),
             link_from,
             heading: Rc::default(),
             search,
+            find,
             full,
             doc,
             body,
             header,
@@ -870,14 +895,60 @@ impl Pane {
     /// or once the note has loaded. A plain, too-large note shows none.
     pub fn set_search(&self, query: Option<&Query>) {
         let mut hits = self.search.borrow_mut();
         hits.query = query.cloned();
+        if self.find_open() {
+            // ED-21: the find bar's matches show while it is open.
+            hits.hits.clear();
+            return;
+        }
         match &self.body {
             Body::Live(e) if self.loaded.get() => hits.apply(e, &self.properties),
             _ => hits.hits.clear(),
         }
     }
 
+    /// ED-21: whether find in note works here: not in a note opened
+    /// read-only as plain text (§20).
+    pub fn can_find(&self) -> bool {
+        self.find.is_some()
+    }
+
+    fn find_open(&self) -> bool {
+        self.find.as_ref().is_some_and(FindBar::is_open)
+    }
+
+    /// ED-21: Ctrl+F: open the find bar (its matches replace the search's
+    /// in this note), or focus it again. Once the note has loaded.
+    pub fn find(&self) {
+        let (Some(f), Body::Live(e)) = (&self.find, &self.body) else {
+            return;
+        };
+        if !self.loaded.get() {
+            return;
+        }
+        if !f.is_open() {
+            self.search.borrow_mut().give_way(e, &self.properties);
+        }
+        f.open();
+    }
+
+    /// Open the find bar with `text` in it (the leak probe).
+    pub fn find_for(&self, text: &str) {
+        self.find();
+        if let Some(f) = self.find.as_ref().filter(|f| f.is_open()) {
+            f.entry().set_text(text);
+        }
+    }
+
+    /// ED-21: Ctrl+G and Ctrl+Shift+G: the next or previous match, while
+    /// the find bar is open.
+    pub fn find_step(&self, forward: bool) {
+        if let Some(f) = &self.find {
+            f.step(forward);
+        }
+    }
+
     /// PROP-03: the vault's stored property types changed.
     pub fn property_types_changed(&self) {
         // A value still being typed in a row whose type changed goes in
         // first: that row is built again, and would drop it.
@@ -967,11 +1038,14 @@ impl Pane {
         if self.loaded.get()
             && let Body::Live(e) = &self.body
         {
             e.set_raw(raw);
-            // NAV-05: front-matter matches move between the text and the
-            // block's rows.
-            self.search.borrow().show(e, &self.properties);
+            // NAV-05, ED-21: front-matter matches move between the text
+            // and the block's rows.
+            match &self.find {
+                Some(f) if f.is_open() => f.refresh(),
+                _ => self.search.borrow().show(e, &self.properties),
+            }
         }
         self.header.sync_top_margin_after_raw_switch();
     }
 
```

- [x] **Step 12: Modify `crates/burrow/src/app/window/mod.rs`**

`pub mod find_bar`; the three actions and their messages; on in `show_pane` when `can_find`, off in `show_empty`.

```diff
diff --git a/crates/burrow/src/app/window/mod.rs b/crates/burrow/src/app/window/mod.rs
index 1a6816f..7afce29 100644
--- a/crates/burrow/src/app/window/mod.rs
+++ b/crates/burrow/src/app/window/mod.rs
@@ -6,8 +6,9 @@
 //! (FILE-02) and is saved before the window or the note goes (FILE-04).
 
 pub mod backlinks;
 pub mod breadcrumb;
+pub mod find_bar;
 pub mod notice;
 pub mod pane;
 
 use super::dialogs;
@@ -245,8 +246,15 @@ pub enum WinMsg {
     /// or its properties, or Alt+Entered: the tag filter for it.
     ShowTag(String),
     /// What the tag filter page asks for.
     TagEvent(TagOut),
+    /// ED-21: Ctrl+F (`win.find`): the find bar, its entry focused.
+    Find,
+    /// Open the find bar with this text (the leak probe).
+    FindFor(String),
+    /// ED-21: Ctrl+G (`win.find-next`, true) and Ctrl+Shift+G
+    /// (`win.find-previous`): the next or previous match.
+    FindStep(bool),
 }
 
 /// What the sidebar shows under its header (NAV-01, NAV-05, NAV-06). The
 /// tree stays in the stack, so its state survives each swap.
@@ -308,8 +316,11 @@ pub struct NoteWindow {
     /// when it runs, so a stale id is never removed.
     autosave: Rc<Cell<Option<glib::SourceId>>>,
     sidebar: Sidebar,
     rename: gio::SimpleAction,
+    /// ED-21: `win.find`, `win.find-next` and `win.find-previous`: on while
+    /// a note that can be searched shows (§20).
+    find: [gio::SimpleAction; 3],
     sidebar_shown: bool,
     raw: gio::SimpleAction,
     history: History,
     closed: bool,
@@ -778,8 +789,23 @@ impl Component for NoteWindow {
         action("retry-save", || WinMsg::RetrySave);
         // On while a note shows.
         let rename = action("rename-note", || WinMsg::RenameNote);
         rename.set_enabled(false);
+        // Ctrl+F (ED-21, §14): an application accelerator; no widget in the
+        // window binds it (docs/editor-notes.md, binding audit). Ctrl+G and
+        // Ctrl+Shift+G are also every GtkSearchEntry's own next and previous
+        // match (Move To…'s folder list steps with them), so they are a
+        // bubble-phase window shortcut, as F2 is: a focused search entry
+        // handles them first, where an application accelerator would run
+        // before it (§6.1 G16).
+        let find = [
+            action("find", || WinMsg::Find),
+            action("find-next", || WinMsg::FindStep(true)),
+            action("find-previous", || WinMsg::FindStep(false)),
+        ];
+        for a in &find {
+            a.set_enabled(false);
+        }
         // F2 is window-wide, and also the tree's own key (NAV-03), so it is
         // a bubble-phase shortcut: the focused tree sees it first and
         // handles it, where an application accelerator would run before it
         // (§6.1 G16).
@@ -789,8 +815,20 @@ impl Component for NoteWindow {
             gtk::ShortcutTrigger::parse_string("F2"),
             Some(gtk::NamedAction::new("win.rename-note")),
         ));
         root.add_controller(f2);
+        let steps = gtk::ShortcutController::new();
+        steps.set_propagation_phase(gtk::PropagationPhase::Bubble);
+        for (keys, action) in [
+            ("<Control>g", "win.find-next"),
+            ("<Control><Shift>g", "win.find-previous"),
+        ] {
+            steps.add_shortcut(gtk::Shortcut::new(
+                gtk::ShortcutTrigger::parse_string(keys),
+                Some(gtk::NamedAction::new(action)),
+            ));
+        }
+        root.add_controller(steps);
         // The row actions the sidebar's context menus call (NAV-02: D1, D2,
         // D5; `context_menu`). Their names and parameter are fixed: a string,
         // the item's vault-relative path (empty for the vault root or, for
         // `copy-link`, the open note).
@@ -897,8 +935,9 @@ impl Component for NoteWindow {
             save_toast: Rc::default(),
             autosave: Rc::default(),
             sidebar,
             rename,
+            find,
             sidebar_shown: init.state.sidebar_shown,
             raw,
             history: History::default(),
             closed: false,
@@ -1001,8 +1040,27 @@ impl Component for NoteWindow {
             WinMsg::Toast(text) => self.toast(text),
             WinMsg::NewNoteIn(folder) => self.new_note(&sender, Some(folder)),
             WinMsg::ShowInFiles(rel) => self.show_in_files(rel, root, &sender),
             WinMsg::RenameNote => self.focus_title(),
+            // ED-21: not behind a dialog (the quick switcher, Move To…,
+            // Unsaved Changes), as `quick_switcher`.
+            WinMsg::Find | WinMsg::FindFor(_) | WinMsg::FindStep(_)
+                if self.quick.is_some() || root.visible_dialog().is_some() => {}
+            WinMsg::Find => {
+                if let Some(p) = self.shown.borrow().as_ref() {
+                    p.find();
+                }
+            }
+            WinMsg::FindFor(text) => {
+                if let Some(p) = self.shown.borrow().as_ref() {
+                    p.find_for(&text);
+                }
+            }
+            WinMsg::FindStep(forward) => {
+                if let Some(p) = self.shown.borrow().as_ref() {
+                    p.find_step(forward);
+                }
+            }
             WinMsg::Sidebar(SidebarEvent::RenameFolder(rel)) => {
                 sender.input_sender().send(WinMsg::RenameFolder(rel)).ok();
             }
             WinMsg::RenameFolder(rel) => self.rename_folder(rel, &sender),
@@ -2958,8 +3016,12 @@ impl NoteWindow {
         self.vault.note_viewed(&rel);
         self.show_names(Some(&rel));
         self.sidebar.select(Some(&rel));
         self.rename.set_enabled(true);
+        let can_find = pane.can_find();
+        for a in &self.find {
+            a.set_enabled(can_find);
+        }
         // Focus waits for the stack to show the pane (`after_update`).
         self.focus = PendingFocus::Body;
         // The previous note's pane drops here, with its editor.
         *self.shown.borrow_mut() = Some(pane);
@@ -2989,8 +3051,11 @@ impl NoteWindow {
         };
         self.show_names(None);
         self.sidebar.select(None);
         self.rename.set_enabled(false);
+        for a in &self.find {
+            a.set_enabled(false);
+        }
     }
 
     /// The breadcrumb (WIN-02), the page title and the window title: the
     /// window's `view!` shows them.
```

- [x] **Step 13: Modify `crates/burrow/src/app/app.rs`**

Accelerators `<Control>f`, `<Control>g`, `<Control><Shift>g`.

```diff
diff --git a/crates/burrow/src/app/app.rs b/crates/burrow/src/app/app.rs
index 07aef7f..efbf812 100644
--- a/crates/burrow/src/app/app.rs
+++ b/crates/burrow/src/app/app.rs
@@ -274,8 +274,10 @@ pub fn run() -> gtk::glib::ExitCode {
             ("win.new-window", &["<Control><Shift>n"]),
             ("win.new-note", &["<Control>n"]),
             ("win.quick-switcher", &["<Control>o"]),
             ("win.search", &["<Control><Shift>f"]),
+            // Ctrl+G and Ctrl+Shift+G are a window shortcut (ED-21).
+            ("win.find", &["<Control>f"]),
             ("win.show-syntax", &["<Control>m"]),
             ("win.backlinks", &["<Control><Shift>b"]),
             ("win.toggle-sidebar", &["F9"]),
             ("window.close", &["<Control>w"]),
```

- [x] **Step 14: Modify `crates/burrow/src/app/probe.rs`**

`BURROW_LEAK_PROBE_FIND=word`: find opens in each pane before it is left.

```diff
diff --git a/crates/burrow/src/app/probe.rs b/crates/burrow/src/app/probe.rs
index 8652ef4..86bdaaf 100644
--- a/crates/burrow/src/app/probe.rs
+++ b/crates/burrow/src/app/probe.rs
@@ -4,8 +4,10 @@
 //! prints whether every pane but the one on show was freed (spike findings
 //! §6: a leaked pane is a whole editor per note switch).
 //! `BURROW_LEAK_PROBE_QUERY=word` opens the search with that query first,
 //! so every pane switched to holds search highlights (NAV-05).
+//! `BURROW_LEAK_PROBE_FIND=word` opens find in note with that text in each
+//! pane before it is left (ED-21).
 
 use super::vault::{Vault, WinId};
 use super::window::WinMsg;
 use relm4::gtk::glib;
@@ -60,11 +62,15 @@ pub fn run(vault: &Vault, switches: u32) {
     let vault = vault.clone();
     if let Ok(q) = std::env::var("BURROW_LEAK_PROBE_QUERY") {
         vault.send(WinId(1), WinMsg::SearchFor(q));
     }
+    let find = std::env::var("BURROW_LEAK_PROBE_FIND").ok();
     let mut i = 0u32;
     glib::timeout_add_local(Duration::from_millis(60), move || {
         if i < switches {
+            if let Some(text) = &find {
+                vault.send(WinId(1), WinMsg::FindFor(text.clone()));
+            }
             // The first note is already open; each step opens the next.
             let note = notes[(i as usize + 1) % notes.len()].clone();
             vault.send(WinId(1), WinMsg::Open(note));
             i += 1;
```

- [x] **Step 15: Modify `crates/burrow/src/dev/fidelity.rs`**

`find_g2_audit` (the audit's Xvfb run) and `find_in_note` (12 checks), wired at the end of `run`.

```diff
diff --git a/crates/burrow/src/dev/fidelity.rs b/crates/burrow/src/dev/fidelity.rs
index e7d3bb4..90429d3 100644
--- a/crates/burrow/src/dev/fidelity.rs
+++ b/crates/burrow/src/dev/fidelity.rs
@@ -1,16 +1,20 @@
 //! `burrow --fidelity FILE`: the headless fidelity checks (spec TEST-02).
 //! Each check prints `PASS name` or `FAIL name: why`; the process exits 1
 //! if any failed. Run it under Xvfb: `tools/xvfb/run.sh --fidelity FILE`.
 
+use crate::app::window::find_bar::FindBar;
 use crate::app::window::pane::{SearchHits, apply_property_edit};
 use crate::editor::LiveEditor;
+use crate::editor::view::rgba_drop_targets;
 use crate::note_header::NoteHeader;
 use crate::properties::PropertiesBlock;
 use burrow_core::frontmatter::{self, Parsed, PropType};
-use burrow_core::markdown::{ElementKind, Pos, Style};
+use burrow_core::markdown::{ElementKind, Pos, Range, Style};
 use burrow_core::search::Query;
-use relm4::gtk::{self, prelude::*};
+use relm4::adw;
+use relm4::gtk;
+use sourceview5::prelude::*;
 use std::cell::Cell;
 use std::rc::Rc;
 
 pub struct Report {
@@ -137,11 +141,452 @@ pub fn run(ed: &LiveEditor, header: &NoteHeader, original: &str, strict: bool) -
     properties_block(ed, header, &mut r);
     ed.load(original);
     search_matches(ed, header, original, &mut r);
     ed.load(original);
+    find_g2_audit(ed, &mut r);
+    ed.load(original);
+    find_in_note(ed, header, original, &mut r);
+    ed.load(original);
     r
 }
 
+/// §6.1 G2, ED-21: the audit of `GtkSourceSearchContext` on hidden text.
+/// Its code walks buffer iterators only (docs/editor-notes.md); this
+/// exercises it with GtkSourceView's own highlighting on and off, every
+/// match selected and scrolled to forwards and backwards, and the pointer
+/// swept with its tag applied. The process surviving, with no criticals in
+/// its log, is the result.
+fn find_g2_audit(ed: &LiveEditor, r: &mut Report) {
+    // §6.1 G2: GtkSourceView's colour drop maps the drop point with
+    // `get_iter_at_location`; `LiveView::new` removes it.
+    let rgba = rgba_drop_targets(ed.view()).len();
+    let stock = rgba_drop_targets(&sourceview5::View::new()).len();
+    r.check(
+        "the view has no colour drop target (G2), which a stock view has",
+        rgba == 0 && stock > 0,
+        || format!("{rgba} colour drop targets, {stock} on a stock view"),
+    );
+    let style = sourceview5::StyleSchemeManager::default()
+        .scheme("Adwaita")
+        .and_then(|s| s.style("search-match"));
+    let settings = sourceview5::SearchSettings::new();
+    settings.set_case_sensitive(false);
+    settings.set_wrap_around(true);
+    let mut ctx = sourceview5::SearchContext::builder()
+        .buffer(ed.buffer())
+        .settings(&settings)
+        .highlight(false)
+        .build();
+    if let Some(style) = &style {
+        ctx.set_match_style(Some(style));
+    }
+    let mut stepped = 0;
+    for (i, query) in ["**", "[[", "network notes", "status", "e", "---"]
+        .iter()
+        .enumerate()
+    {
+        // Highlighting on for every other query (with the Adwaita scheme's
+        // match style: the editor has no scheme), off for the rest; hidden
+        // text searched for every other pair.
+        ctx.set_highlight(i % 2 == 0 && style.is_some());
+        settings.set_visible_only(i % 4 < 2);
+        settings.set_search_text(Some(query));
+        pump(300);
+        let count = ctx.occurrences_count();
+        for forward in [true, false] {
+            let b = ed.buffer();
+            let mut it = b.start_iter();
+            for _ in 0..count.max(0) {
+                let found = if forward {
+                    ctx.forward(&it)
+                } else {
+                    ctx.backward(&it)
+                };
+                let Some((start, end, _)) = found else { break };
+                b.select_range(&start, &end);
+                ed.view()
+                    .scroll_to_iter(&mut start.clone(), 0.0, false, 0.0, 0.0);
+                while gtk::glib::MainContext::default().iteration(false) {}
+                it = if forward { end } else { start };
+                stepped += 1;
+            }
+        }
+    }
+    ctx.set_highlight(style.is_some());
+    settings.set_search_text(Some("e"));
+    pump(300);
+    pointer_sweep(ed, r);
+    g11_guard(ed, "with the search context's tag applied", r);
+    drop(ctx);
+    ctx = sourceview5::SearchContext::builder()
+        .buffer(ed.buffer())
+        .highlight(false)
+        .build();
+    drop(ctx);
+    r.check(
+        "G2 audit: the search context finds and steps over hidden text",
+        stepped > 0 && style.is_some(),
+        || format!("{stepped} steps, match style {}", style.is_some()),
+    );
+}
+
+/// Whether keyboard focus is in `w` (in its window, which may not be the
+/// active one under Xvfb).
+fn focused(w: &impl IsA<gtk::Widget>) -> bool {
+    let w = w.as_ref();
+    w.root()
+        .and_then(|r| r.focus())
+        .is_some_and(|f| &f == w || f.is_ancestor(w))
+}
+
+/// Whether the text at `p` is hidden (an invisible tag on it).
+fn hidden_at(ed: &LiveEditor, p: Pos) -> bool {
+    ed.view().iter_at(p).tags().iter().any(|t| t.is_invisible())
+}
+
+/// ED-21, §20: find in note, as the pane wires it: a `FindBar` over the
+/// editor and a properties block.
+fn find_in_note(ed: &LiveEditor, header: &NoteHeader, original: &str, r: &mut Report) {
+    let name = "find in note";
+    let Some(bold) = original.lines().position(|l| l.contains("**bold**")) else {
+        r.skip(name, "no **bold** line");
+        return;
+    };
+    let Some(alias) = original
+        .lines()
+        .position(|l| l.contains("[[Network notes|the network notes]]"))
+    else {
+        r.skip(name, "no aliased wikilink");
+        return;
+    };
+    if !original.contains("status: In progress") {
+        r.skip(name, "no status: In progress property");
+        return;
+    }
+    let (bold, alias) = (bold as i32, alias as i32);
+    let Some(toolbar) = header
+        .widget()
+        .parent()
+        .and_then(|w| w.downcast::<adw::ToolbarView>().ok())
+    else {
+        r.skip(name, "no toolbar to put the bar in");
+        return;
+    };
+    let block = PropertiesBlock::new();
+    header.append_row(block.widget());
+    ed.load(original);
+    ed.set_raw(false);
+    block.show(&frontmatter::parse(original), &|_| None);
+    let bar = FindBar::new(ed, &block);
+    toolbar.add_top_bar(bar.widget());
+    ed.place_cursor(ed.first_body_pos());
+    let typed = |text: &str| {
+        bar.entry().set_text(text);
+        // The entry's search delay, then the context's scan.
+        pump(400);
+    };
+
+    // Open and type: the first match after the cursor is selected, which
+    // reveals its element.
+    bar.open();
+    settle();
+    r.check(
+        "Ctrl+F opens the bar with its entry focused",
+        bar.is_open() && focused(bar.entry()),
+        || format!("open {}, focus {}", bar.is_open(), focused(bar.entry())),
+    );
+    typed("BOLD");
+    let cur = bar.finder().current();
+    let sel = ed.buffer().selection_bounds().map(|(a, b)| {
+        (
+            Pos::new(a.line(), a.line_index()),
+            Pos::new(b.line(), b.line_index()),
+        )
+    });
+    let marker = Pos::new(
+        bold,
+        original
+            .lines()
+            .nth(bold as usize)
+            .unwrap()
+            .find("**bold")
+            .unwrap() as i32,
+    );
+    r.check(
+        "typing finds case-insensitively and selects the match in **bold**",
+        bar.count_text() == "1 of 1"
+            && cur.as_ref().is_some_and(|c| {
+                c.range.start.line == bold && Some((c.range.start, c.range.end)) == sel
+            })
+            && !hidden_at(ed, marker),
+        || {
+            format!(
+                "count {:?}, current {cur:?}, selection {sel:?}, ** hidden {}",
+                bar.count_text(),
+                hidden_at(ed, marker)
+            )
+        },
+    );
+    g11_guard(ed, "with find's matches", r);
+
+    // Step forward and back, wrapping; the hidden wikilink target reveals.
+    // The whole text is one phrase (§20, as GNOME Text Editor).
+    typed("network notes");
+    let spots = bar.finder().spots();
+    // The second is the aliased link's target, hidden while the first is
+    // current.
+    let hidden_before = spots.get(1).is_some_and(|s| hidden_at(ed, s.range.start));
+    let mut seen = Vec::new();
+    for _ in 0..spots.len() {
+        seen.push(bar.finder().count().current);
+        bar.step(true);
+    }
+    let wrapped = bar.finder().count().current;
+    bar.step(false);
+    let back = bar.finder().count().current;
+    bar.entry().emit_by_name::<()>("previous-match", &[]);
+    let back2 = bar.finder().count().current;
+    r.check(
+        "Enter and Shift+Enter step through the matches, wrapping",
+        spots.len() == 3
+            && seen == [Some(1), Some(2), Some(3)]
+            && wrapped == Some(1)
+            && back == Some(3)
+            && back2 == Some(2),
+        || {
+            format!(
+                "{} spots, seen {seen:?}, wrapped {wrapped:?}, back {back:?} {back2:?}",
+                spots.len()
+            )
+        },
+    );
+    // The second match is the aliased link's hidden target: selected, it
+    // shows.
+    let second = spots.get(1).map(|s| s.range.start);
+    r.check(
+        "a match in a hidden wikilink target reveals it",
+        hidden_before
+            && second.is_some_and(|p| p.line == alias && !hidden_at(ed, p))
+            && bar.count_text() == "2 of 3",
+        || {
+            format!(
+                "hidden before {hidden_before}, second {second:?}, count {:?}",
+                bar.count_text()
+            )
+        },
+    );
+
+    // A front-matter value's match is its row's: stepping onto it selects
+    // no hidden text and highlights the row.
+    typed("progress");
+    let row_spot = bar.finder().current();
+    let (a, b) = ed
+        .buffer()
+        .selection_bounds()
+        .map_or((0, 0), |(a, b)| (a.line(), b.line()));
+    r.check(
+        "a front-matter match steps onto its property row",
+        row_spot.as_ref().is_some_and(|s| s.row.as_deref() == Some("status"))
+            && block.current_row().as_deref() == Some("status")
+            && block.matched_rows() == ["status".to_string()]
+            && ed.matches().is_empty()
+            && a == b
+            && bar.count_text() == "1 of 1",
+        || format!("current {row_spot:?}, rows {:?} / {:?}, {} drawn, selection lines {a}-{b}, count {:?}",
+            block.current_row(), block.matched_rows(), ed.matches().len(), bar.count_text()),
+    );
+    typed("status");
+    r.check(
+        "a front-matter key isn't a match while the block shows",
+        bar.count_text() == "No matches" && bar.finder().spots().is_empty(),
+        || format!("count {:?}", bar.count_text()),
+    );
+    typed("progress");
+    ed.set_raw(true);
+    bar.refresh();
+    let raw = bar.finder().current();
+    let raw_drawn = ed.matches();
+    ed.set_raw(false);
+    bar.refresh();
+    r.check(
+        "with Show Markdown Syntax a front-matter match is text",
+        raw.as_ref()
+            .is_some_and(|s| s.row.is_none() && s.range.start.line == 1)
+            && raw_drawn.len() == 1
+            && raw_drawn[0].start.line == 1,
+        || format!("current {raw:?}, drawn {raw_drawn:?}"),
+    );
+
+    // Editing while the bar is open keeps the matches on their text.
+    typed("network notes");
+    let before = ed.matches();
+    let b = ed.buffer().clone();
+    b.begin_user_action();
+    b.insert(&mut ed.view().iter_at(Pos::new(alias, 0)), "xx");
+    b.end_user_action();
+    let moved = ed.matches();
+    let shifted = before
+        .iter()
+        .zip(&moved)
+        .all(|(a, m)| (a.start.col + 2 == m.start.col) || a.start.line != alias || *a == *m);
+    b.begin_user_action();
+    b.insert(&mut ed.view().iter_at(Pos::new(bold, 0)), "network notes ");
+    b.end_user_action();
+    pump(300);
+    r.check(
+        "an edit moves the matches at once, and is searched again",
+        before.len() == 3
+            && moved.len() == 3
+            && shifted
+            && ed.matches().len() == 4
+            && bar.count_text().ends_with("of 4") | (bar.count_text() == "4 matches"),
+        || {
+            format!(
+                "before {before:?}, moved {moved:?}, after {:?}, count {:?}",
+                ed.matches(),
+                bar.count_text()
+            )
+        },
+    );
+
+    // Esc: the bar closes, the matches go, the note has focus and the
+    // current match stays selected.
+    bar.step(true);
+    let cur = bar.finder().current().map(|s| s.range);
+    bar.entry().emit_by_name::<()>("stop-search", &[]);
+    settle();
+    let sel = ed.buffer().selection_bounds().map(|(a, b)| {
+        Range::new(
+            Pos::new(a.line(), a.line_index()),
+            Pos::new(b.line(), b.line_index()),
+        )
+    });
+    r.check(
+        "Esc closes the bar, clears the matches and selects the match in the note",
+        !bar.is_open()
+            && ed.matches().is_empty()
+            && ed.view().current_match().is_empty()
+            && focused(ed.view())
+            && cur.is_some()
+            && sel == cur,
+        || {
+            format!(
+                "open {}, {} drawn, focus {}, current {cur:?}, selection {sel:?}",
+                bar.is_open(),
+                ed.matches().len(),
+                focused(ed.view())
+            )
+        },
+    );
+    // Closed, an edit clears matches as before.
+    r.check(
+        "closed, find no longer owns the matches",
+        {
+            ed.set_matches(vec![Range::new(Pos::new(bold, 0), Pos::new(bold, 2))]);
+            b.insert(&mut ed.view().iter_at(Pos::new(bold, 0)), "y");
+            ed.matches().is_empty()
+        },
+        || "an edit kept the matches".into(),
+    );
+
+    // Ctrl+F with a selection on one line starts with it.
+    ed.load(original);
+    let line = original.lines().nth(bold as usize).unwrap();
+    let at = line.find("italic").unwrap() as i32;
+    let buf = ed.buffer();
+    buf.select_range(
+        &ed.view().iter_at(Pos::new(bold, at)),
+        &ed.view().iter_at(Pos::new(bold, at + 6)),
+    );
+    bar.open();
+    pump(400);
+    let (s1, s2) = bar.entry().selection_bounds().unwrap_or((0, 0));
+    r.check(
+        "Ctrl+F starts with a one-line selection, selected",
+        bar.entry().text() == "italic" && bar.count_text() == "1 of 1" && (s1, s2) == (0, 6),
+        || {
+            format!(
+                "entry {:?}, count {:?}, entry selection {s1}-{s2}",
+                bar.entry().text(),
+                bar.count_text()
+            )
+        },
+    );
+
+    // §20: find matches as the vault search does: accent-folded.
+    let b = ed.buffer().clone();
+    b.insert(&mut ed.view().iter_at(Pos::new(bold, 0)), "Café au lait. ");
+    pump(300);
+    typed("cafe");
+    let cafe = bar.finder().current();
+    r.check(
+        "\"cafe\" finds \"café\", as the vault search does",
+        bar.count_text() == "1 of 1"
+            && cafe
+                .as_ref()
+                .is_some_and(|s| s.range == Range::new(Pos::new(bold, 0), Pos::new(bold, 5))),
+        || format!("count {:?}, current {cafe:?}", bar.count_text()),
+    );
+    // §20 "Search and find match across formatting marks": one match, in
+    // visible pieces; selecting it reveals the markers between them. The
+    // line now starts with "Café au lait. " (15 bytes).
+    let line_text = |l: i32| {
+        let b = ed.buffer();
+        let start = ed.view().iter_at(Pos::new(l, 0));
+        let mut end = start;
+        end.forward_to_line_end();
+        b.text(&start, &end, true).to_string()
+    };
+    let col = |l: i32, needle: &str| line_text(l).find(needle).map_or(-1, |c| c as i32);
+    typed("some BOLD");
+    let across = bar.finder().spots();
+    let stars = Pos::new(bold, col(bold, "**bold"));
+    r.check(
+        "\"some BOLD\" finds `Some **bold**` across its markers, and reveals them",
+        across.len() == 1
+            && across[0].pieces.len() == 2
+            && across[0].range.start == Pos::new(bold, col(bold, "Some"))
+            && across[0].range.end == Pos::new(bold, col(bold, "bold**") + 4)
+            && bar.count_text() == "1 of 1"
+            && !hidden_at(ed, stars),
+        || {
+            format!(
+                "spots {across:?}, count {:?}, ** hidden {}",
+                bar.count_text(),
+                hidden_at(ed, stars)
+            )
+        },
+    );
+    typed("highlighted and inline");
+    let across = bar.finder().spots();
+    let marks = Pos::new(bold, col(bold, "==highlighted"));
+    r.check(
+        "a match across ==highlight== and inline code is one match in pieces",
+        across.len() == 1
+            && across[0].pieces.len() >= 2
+            && across[0].range.start == Pos::new(bold, col(bold, "highlighted"))
+            && across[0].range.end == Pos::new(bold, col(bold, "inline code") + 6)
+            && bar.count_text() == "1 of 1"
+            && !hidden_at(ed, marks),
+        || {
+            format!(
+                "spots {across:?}, count {:?}, == hidden {}",
+                bar.count_text(),
+                hidden_at(ed, marks)
+            )
+        },
+    );
+    typed("**bold**");
+    r.check(
+        "typing the markers themselves doesn't match",
+        bar.count_text() == "No matches",
+        || format!("count {:?}", bar.count_text()),
+    );
+    bar.close();
+    toolbar.remove(bar.widget());
+    block.widget().set_visible(false);
+}
+
 /// NAV-05, §20: the search's match layer, as a pane uses it
 /// (`SearchHits`): set from `matches_in`, drawn with a box on a line with
 /// hidden syntax and no G11 break, a front-matter match as its property
 /// row's highlight (drawn in the text only with Show Markdown Syntax), and
```

- [x] **Step 16: Modify `crates/burrow/src/dev/bench.rs`**

`find_in_note`: info lines, no target.

```diff
diff --git a/crates/burrow/src/dev/bench.rs b/crates/burrow/src/dev/bench.rs
index e682203..e0fe07a 100644
--- a/crates/burrow/src/dev/bench.rs
+++ b/crates/burrow/src/dev/bench.rs
@@ -5,8 +5,9 @@
 //! Each target passes when the median meets it and p95 stays within 1.5×.
 
 use super::fidelity::pump;
 use crate::editor::LiveEditor;
+use crate::editor::find::Finder;
 use burrow_core::markdown::{Caret, Cursor, Pos, Widget, active_elements, parse};
 use relm4::gtk::glib;
 use relm4::gtk::prelude::*;
 use std::cell::Cell;
@@ -397,6 +398,63 @@ pub fn run(ed: &LiveEditor, original: &str) -> bool {
     println!(
         "text unchanged after the cursor sweep: {}",
         ed.text() == original
     );
+    ok &= find_in_note(ed, original);
+    ok
+}
+
+/// ED-21: find in note on this note stays responsive. "Found" is typing a
+/// query: matching the whole note, then selecting and scrolling to the
+/// first match; "again" is matching again with nothing typed, what a pause
+/// after edits costs (off the keystroke path). Reported, not asserted: §6.2
+/// has no find target. Then PERF-01's keystroke with the bar open, which
+/// must stay within 16 ms: an edit only moves the drawn matches.
+fn find_in_note(ed: &LiveEditor, original: &str) -> bool {
+    let finder = Finder::new(ed);
+    finder.start(Pos::new(0, 0));
+    for query in ["the", "jellyfin", "restic snapshots", "café"] {
+        let samples: Vec<u128> = (0..5)
+            .map(|_| {
+                finder.set_text("");
+                let t = Instant::now();
+                finder.set_text(query);
+                t.elapsed().as_micros()
+            })
+            .collect();
+        let (found, _) = stats(warm(samples));
+        let samples: Vec<u128> = (0..5)
+            .map(|_| {
+                let t = Instant::now();
+                finder.refresh();
+                t.elapsed().as_micros()
+            })
+            .collect();
+        let (again, _) = stats(warm(samples));
+        println!(
+            "info ED-21 find {query}: {} matches, found in {found:.2} ms; matching again {again:.2} ms",
+            finder.count().total
+        );
+    }
+    finder.set_text("the");
+    settle(ed);
+    let lines = plain_lines(ed, original);
+    let step = (lines.len() / 40).max(1);
+    let picks: Vec<i32> = lines.iter().step_by(step).take(40).copied().collect();
+    let samples: Vec<u128> = picks
+        .iter()
+        .map(|l| {
+            // The previous keystroke's matching again has run.
+            pump(250);
+            keystroke(ed, *l).0
+        })
+        .collect();
+    let ok = verdict("PERF-01 keystroke with find open", warm(samples), 16.0);
+    pump(250);
+    println!(
+        "info ED-21 matches after the keystrokes: {} (found again after the pause)",
+        finder.count().total
+    );
+    finder.stop();
+    settle(ed);
     ok
 }
```

- [x] **Step 17: Modify `docs/editor-notes.md`**

The audit, the table row, and Ctrl+G / Ctrl+Shift+G in the binding audit's no-clash row.

```diff
diff --git a/docs/editor-notes.md b/docs/editor-notes.md
index c1489dd..9a4cb4e 100644
--- a/docs/editor-notes.md
+++ b/docs/editor-notes.md
@@ -19,8 +19,10 @@ GtkSourceView 5.22.0, is at the end of this file. Against Burrow's shortcuts:
 | Alt+Left / Alt+Right (back / forward, NAV-07) | GtkSourceView `move-words` (−1 / +1) | The view handles the key before a window shortcut sees it. Claim Alt+Left/Right in a capture-phase controller on the window | 3 |
 | Ctrl+Enter (toggle task) | none | Handled by the editor in the capture phase (Task 14) | 2 |
 | Tab / Shift+Tab (tables, list indent) | Tab inserts a tab; Ctrl+Tab and Ctrl+Shift+Tab move focus | Capture-phase handling in tables and list items (ED-14, ED-17) | 7 |
 | Ctrl+B, Ctrl+I, Ctrl+E, Ctrl+K, Ctrl+M, Ctrl+F, Ctrl+N, Ctrl+O, Ctrl+Shift+B, Ctrl+Shift+F, Ctrl+Shift+H, Alt+Enter, F2, F9 | none | No clash | — |
+| Ctrl+G / Ctrl+Shift+G (find next / previous, ED-21) | none on the view; every `GtkSearchEntry`'s own `next-match` / `previous-match` (the find bar's, and Move To…'s folder list steps with them) | A bubble-phase `GtkShortcutController` on the window, as F2: a focused search entry handles them first (§6.1 G16) | 6 |
+| Ctrl+F (find in note) while a dialog is open (quick switcher, Move To…, Unsaved Changes) | none | The window ignores `win.find`, `win.find-next` and `win.find-previous` while a dialog shows | 6 |
 | Ctrl+Z, Ctrl+Shift+Z | `text.undo`, `text.redo` (also Ctrl+Y) | The same meaning; keep them | — |
 
 Built-in bindings to keep, but know about:
 - **Alt+Up / Alt+Down** (`move-lines`) moves the current line, editing the
@@ -48,11 +50,12 @@ Built-in bindings to keep, but know about:
 | Emoji chooser (Ctrl+.) | **Safe:** opens beside the cursor | `drive.sh`, same line, root screenshot `g2-emoji` |
 | Completion (Ctrl+Space) | Inert (no providers); process survived | Binding list; `drive.sh`; Burrow uses its own popovers |
 | Clicks in text, drag selection | Safe (the spike), and with ED-04's deferral | Spike, `drive.sh` |
 | Hover providers, gutters, space drawing | Not used | Never enabled |
-| `GtkSourceSearchContext` | **To audit** before ED-21 | Milestone 6 |
+| `GtkSourceSearchContext` | **Not used** since 2026-11-27 (find matches with Burrow's matcher, §20). **Safe** (2026-11-26): it walks buffer iterators only; the view's search hooks use `gtk_text_view_get_line_at_y` | Source read and Xvfb run, below (milestone 6, ED-21) |
 | libspelling menu and word-at-pointer | **To audit** before ED-22 | Milestone 7 |
 | Drop positions (drag and drop) | **To audit**; use Burrow's own hit-testing (ED-18) | Milestone 7 |
+| GtkSourceView's colour drop (`gtk_source_view_rgba_drop`) | **Removed** (2026-11-26): it maps the drop point with `get_iter_at_location`. `LiveView::new` removes the view's `GdkRGBA` drop target | Source read (`gtksourceview.c:1578`, `4733`); fidelity check "the view has no colour drop target (G2)" (milestone 6) |
 
 Probe run, in the container (`tools/xvfb/drive.sh g2 "rclick 300,366; wait 1;
 shot g2-menu; key Escape; click 300,366; key shift+F10; wait 1; key Escape;
 key ctrl+period; wait 1; shot g2-emoji; key Escape; key ctrl+space; wait 1"
@@ -64,8 +67,86 @@ Could not connect: No such file or directory`, the container's missing
 portal backend. The screenshots show the context menu (Cut, Copy, Paste,
 Delete, Undo, Redo, Select All, Insert Emoji, Change Case) and the emoji
 chooser with the cursor inside `==highlighted==`.
 
+## `GtkSourceSearchContext` audit (ED-21, 2026-11-26)
+
+**Update (2026-11-27): find in note no longer uses `GtkSourceSearchContext`.**
+Ben ruled that it matches as the vault search does (spec §20, ED-21), so it
+uses Burrow's own matcher (`burrow_core::search`) on the buffer's text and
+draws with the match layer. The audit below stays true and is kept for
+reference; the fidelity check `find_g2_audit` still exercises the context
+and checks that the view has no colour drop target.
+
+Find in note (ED-21) uses `GtkSourceSearchContext`. G2 says to audit it
+for paths to `gtk_text_view_get_iter_at_location` and
+`gtk_text_layout_get_iter_at_position` first.
+
+**Source (GtkSourceView 5.22.0, `gtksourcesearchcontext.c`, 3,902 lines).**
+- The file includes no view or layout header and calls no `gtk_text_view_*`
+  function. Finding, scanning and stepping go through
+  `gtk_text_iter_forward_search` and `gtk_text_iter_backward_search`, tag
+  toggles on its own "found" tag, and `GtkSourceRegion`, all on buffer
+  iterators.
+- Its scan runs in a `g_idle_add` (default idle priority), 100 lines per
+  batch, and notifies `occurrences-count` when the whole buffer is done.
+- The view's part (`gtksourceview.c`) is `search_start_cb` and
+  `gtk_source_view_ensure_redrawn_rect_is_highlighted`. Both find the
+  visible lines with `gtk_text_view_get_line_at_y`, which walks line heights
+  and never maps a point to a character. The second returns at once unless
+  syntax or search highlighting is on, and runs from `size_allocate` and
+  from `snapshot_layer` (which `LiveView` doesn't chain up to anyway).
+- Elsewhere in GtkSourceView, `gtk_text_view_get_iter_at_location` is
+  called by features Burrow doesn't use or reach:
+  - `gtksourcemap.c`, `gtksourceannotations.c`, `gtksourcehover.c`,
+    `gtksourcegutter.c` and `gtksourcegutterrenderermarks.c`,
+    `gtksourcespacedrawer.c`, and `vim/` (the map, annotations, hover
+    providers, gutters, space drawing and Vim emulation): never enabled.
+  - `gtksourceview.c:2746`, the background grid pattern: drawn from
+    `snapshot_layer`, which `LiveView` doesn't chain up to.
+  - `gtksourceview.c:4733`, `gtk_source_view_rgba_drop`: **live** until
+    this milestone. The view adds a `GdkRGBA` `GtkDropTarget` in its init
+    (`gtksourceview.c:1578`), so a colour dropped from a colour picker onto
+    a note was mapped through it, a G2 path over hidden text. `LiveView::new`
+    now removes that drop target (§6.1 G2), and a fidelity check asserts
+    the view has none while a stock `GtkSourceView` does.
+
+**Two settings matter.**
+- `visible-only` defaults to **true** (since 5.12): invisible text isn't
+  searched, so a hidden wikilink target or front-matter value is never
+  found, and what is found would depend on where the cursor is (ED-03).
+  Burrow sets it false.
+- `highlight` defaults to true. With no style scheme (the editor has none,
+  THEME-01) and no match style, the context warns "No match style defined
+  nor 'search-match' style available". Burrow builds the context with
+  `highlight` false (a construct property, so the warning never fires) and
+  draws the matches itself (`LiveView::set_matches`).
+
+**Run.** The fidelity check `find_g2_audit` (`tools/xvfb/run.sh --fidelity
+target/fixtures/r1.md`) builds a context on r1.md with the Adwaita
+scheme's `search-match` style and:
+- searches `**`, `[[`, `network notes`, `status`, `e` and `---`, with
+  highlighting on and off and `visible-only` on and off in turn;
+- selects and scrolls to every match, forwards then backwards;
+- sweeps every pixel of the visible lines through `iter_at_location`
+  with the context's tag applied (five cursor states) and checks G11.
+
+Result: the process survived, `PASS G2 audit: the search context finds and
+steps over hidden text`, and its log has no GTK critical or warning from
+the search. The log's only warning, `gdk_frame_timings_submitted() called on
+submitted frame`, appears among the completion checks, which run before
+the find checks; it isn't confirmed to come from them.
+
+**Intermittent, not settled:** stepping through matches into a callout or
+a code block (r1, "restic" or "jellyfin") logged `Trying to snapshot
+GtkGizmo … without a current allocation` in about 2 runs of 8, half a
+second after a step. It is the warning Ben saw in milestone 2 without find
+(m2 checklist fixes, item 3, not reproduced then): find adds no widget, so
+it looks like a reveal and a scroll in the same frame. To catch the widget,
+run the app under `gdb --args` inside the container with
+`G_DEBUG=fatal-warnings` (attaching to a running process isn't permitted
+there) and step those matches.
+
 ## GTK behaviours found in milestone 2
 
 These extend spec §6.1: G8 (replacing heavily tagged text), G9 (unmeasured
 lines count as 0 px tall) and G10 (`scroll_to_iter` lands short).
```

- [x] **Step 18: Modify `po/POTFILES`**

The new file with strings.

```diff
diff --git a/po/POTFILES b/po/POTFILES
index c11ef10..e163ce6 100644
--- a/po/POTFILES
+++ b/po/POTFILES
@@ -27,4 +27,5 @@ crates/burrow/src/properties/types_menu.rs
 crates/burrow/src/properties/editors.rs
 crates/burrow/src/properties/chips.rs
 crates/burrow/src/properties/date.rs
 crates/burrow/src/properties/suggest.rs
+crates/burrow/src/app/window/find_bar.rs
```

- [x] **Step 19: Build, test, pot, fidelity, bench**

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
tools/i18n/update-pot.sh
export BURROW_XVFB_CONTAINER=burrow-m6-draft
cargo run -q -p burrow-core --example fixtures -- target/fixtures
tools/xvfb/run.sh --fidelity target/fixtures/r1.md
tools/xvfb/run.sh --release --bench target/fixtures/long-5000.md
```

Expect:
- fmt and clippy clean; 1026 tests pass, among them `front_value_keys_names_the_value_an_offset_is_in` and `a_phrase_query_is_the_text_as_typed` (core), `an_insert_counts_its_line_breaks_and_tail`, `matches_move_with_an_insert`, `matches_move_with_a_delete`, `groups_become_spots_and_front_matter_rows`, `next_and_previous_wrap_and_follow_the_cursor` (`editor::find`), `the_count_reads_n_of_m` (`find_bar`), and the palette asserts.
- `po/burrow.pot: 200 entries`. New msgids: "Find in note", "Previous Match ({shortcut})", "Next Match ({shortcut})", "No matches", "{current} of {total}", "{total} match" / "{total} matches" (the count strings carry `Translators:` comments).
- Fidelity: 203 PASS, 0 FAIL, no XFAIL. The find lines: the audit's five `pointer sweep survives (…)`, `no line mixes hidden text and space below (with the search context's tag applied)`, `the view has no colour drop target (G2), which a stock view has`, `G2 audit: the search context finds and steps over hidden text`; then `Ctrl+F opens the bar with its entry focused`, `typing finds case-insensitively and selects the match in **bold**`, `no line mixes hidden text and space below (with find's matches)`, `Enter and Shift+Enter step through the matches, wrapping`, `a match in a hidden wikilink target reveals it`, `a front-matter match steps onto its property row`, `a front-matter key isn't a match while the block shows`, `with Show Markdown Syntax a front-matter match is text`, `an edit moves the matches at once, and is searched again`, `Esc closes the bar, clears the matches and selects the match in the note`, `closed, find no longer owns the matches`, `Ctrl+F starts with a one-line selection, selected`, `"cafe" finds "café", as the vault search does`, `"some BOLD" finds `Some **bold**` across its markers, and reveals them`, `a match across ==highlight== and inline code is one match in pieces`, `typing the markers themselves doesn't match`. The log's only `burrow` warning is `gdk_frame_timings_submitted() called on submitted frame`, among the completion checks.
- Bench: every target PASS, including `PERF-01 keystroke with find open: median ~7.5 ms, p95 ~8.9 ms (target 16 ms)`; and `info ED-21 find the: 1764 matches, found in ~3.8 ms; matching again ~3.6 ms` ("jellyfin" 323: ~3.6 / 3.4 ms; "restic snapshots" 80: ~3.5 / 3.5 ms; "café" 0: ~3.4 / 3.3 ms).

- [x] **Step 20: Container runs (keyboard only unless said)**

Make the vaults: `mkdir -p target/t7-r1 && cp target/fixtures/r1.md "target/t7-r1/Home server.md" && cp -r target/fixtures/attachments target/t7-r1/`; `tools/sample-vault.sh target/t7-vault`; and `target/t7-ro` holding `Big log.md` (13.9 MB: 400,000 lines `line {i} restic backup ran fine`) and `Latin note.md` (`# Caf\xe9 notes\n\nThe restic job runs nightly. Restic is fine.\n` in Latin-1). Each run starts `size 1000,1000; wait 1; key ctrl+o; wait 1; type Home; wait 1; key Return; wait 2` (or `type Big` / `type Latin` on `t7-ro`) and runs with `tools/xvfb/app.sh NAME "ACTIONS" VAULT`. There is no mockup for find (ED-21); compare the note around the bar with R1/R2.

- **`t7-a` (`key ctrl+f; type restic`):** `t7-a1-typed`: the bar under the header bar: the entry with "restic" focused, "1 of 2", up and down buttons joined, the close button at the far right. The callout's match is orange with the selection over it, and the callout's `> [!tip]` shows. `key Return` → `t7-a2-next`: "2 of 2", the code block's match, its fences shown, scrolled into view; the first match is yellow again.
- **`t7-b`:** `type progress` → `t7-b1-front-row`: "1 of 1", the Status value cell orange, nothing selected in the text. `ctrl+a; type homelab` → `t7-b2-homelab-body`: "2 of 2" (the first match at or after the cursor is the body's `#homelab`), the Tags cell yellow. `Return` → `t7-b3-homelab-row`: "1 of 2", the Tags cell orange, the body match yellow and no longer selected. `type zzq` → `t7-b4-none`: "No matches". `type network notes; Return` → `t7-b5-target`: "2 of 3", the aliased link's hidden target revealed and current, the visible text matches yellow. `Escape` → `t7-b6-esc`: the bar and highlights gone, the target still selected; `type X` → `t7-b7-typed-after-esc`: X replaced it (focus was in the note).
- **`t7-c` (`BURROW_APP_ENV="ADW_DEBUG_COLOR_SCHEME=prefer-dark"`):** `t7-c1-dark`, `t7-c2-dark-row`: the dark yellow and orange, in the text and the Tags cell. Then (a click) `click 420,680; key End; type jellyfin` → `t7-c3-edited`: "2 of 5" at once, the new match yellow. `ctrl+g` from the note → `t7-c4-ctrlg-from-note`: the next match after the cursor is selected.
- **`t7-d`:** `ctrl+shift+f; type restic` → `t7-d1-sidebar-search`; `ctrl+f; Escape`; `ctrl+End; ctrl+shift+Left; ctrl+shift+Left; ctrl+f` → `t7-d4-selection`: a selection over two lines doesn't fill the entry. (A click) `click 971,73` → `t7-d5-close-button`: the bar closes.
- **`t7-e`:** `ctrl+shift+f; type jellyfin` → `t7-e1-sidebar-jellyfin`: the note's matches yellow. `ctrl+f` → `t7-e2-find-replaces`: the empty bar, and the sidebar search's highlights gone from the note. `Escape` → `t7-e3-esc`: they don't come back. `ctrl+End; Up; End; ctrl+shift+Left; ctrl+f` → `t7-e4-selection`: the entry holds the selected "." and "24 of 24".
- **`t7-f` (`t7-ro`):** `Big`, `ctrl+f` → `t7-f1-plain-no-find`: the too-large banner, no bar. `Latin`, `ctrl+f; type restic` → `t7-f2-readonly-live-find`: the UTF-8 banner and the bar, "1 of 2", both cases found.
- **`t7-i`:** `type jellyfin; ctrl+shift+g` → `t7-i1-ctrl-shift-g-wrap`: "4 of 4", the table cell (the table shows its source while the match is selected). `ctrl+g; ctrl+g` → `t7-i2-ctrl-g`: "2 of 4".
- **`t7-m`, `t7-n` (review round 1):** `act move-to Home.md; type r` → `t7-m1-moveto`, then `ctrl+g` → `t7-m2-moveto-ctrlg`: the folder list's selection moves from Journal to Projects (the entry's own `next-match`, not find). With Move To… still open, `ctrl+o; ctrl+f` → `t7-m3-switcher-ctrlf`: nothing opens behind it. On `t7-vault`'s Home: `ctrl+o; ctrl+f` → `t7-n1-switcher-ctrlf`: the switcher, no bar; `Escape` → `t7-n2-no-bar`. `ctrl+f; type the; ctrl+g` → `t7-n4-entry-ctrlg` "2 of 5"; (a click in the note) `ctrl+g` → `t7-n5-note-ctrlg` "4 of 5", the next after the cursor; `ctrl+shift+g` → `t7-n6-note-ctrlshiftg` "3 of 5".
- **`t7-p` (Ben's matcher ruling):** `ctrl+f; type restic; Return` → `t7-p1-matcher-step`: "2 of 2", the code block's match current and its fences shown. `ctrl+a; type homelab; Return` → `t7-p2-matcher-row`: "1 of 2", the Tags cell orange and scrolled into view, the body's `#homelab` yellow. (Shots `t7-a` to `t7-n` above were taken with the first, search-context version; the bar, keys and drawing are the same.)
- **`t7-q` (match groups, one phrase):** `ctrl+f; type struck, highlighted and inline` → `t7-q1-across-marks`: "1 of 1"; the match's pieces are orange and the `~~`, `==` and backtick markers between them are revealed by the selection. `Escape` → `t7-q2-esc`.
- **Leak probe:** `BURROW_APP_ENV="BURROW_LEAK_PROBE=20 BURROW_LEAK_PROBE_FIND=the" tools/xvfb/app.sh t7-leak "wait 8" target/t7-vault` prints `LEAK PROBE: 20 switches, 20 old panes, alive: [("buffer", 0), ("view", 0), ("scroller", 0), ("header", 0), ("properties", 0), ("editor", 0), ("find bar", 0)], … -> PASS`.
- `grep -iE "critical|Gtk-WARNING|match style|off the end" shots/t7-*.log` finds nothing from find, except possibly `Trying to snapshot GtkGizmo … without a current allocation` while stepping into a callout or code block (intermittent; see the report).

Remove the container: `tools/xvfb/down.sh`.

- [x] **Step 21: Commit**

```sh
git add -A crates docs po
git commit -m "feat(app): find in note (ED-21)"
```

(The section reproduces all four commits; round 1's message is `fix(app): find review round 1 (ED-21, §6.1 G2, G16)`, the matcher change's `feat(app): find in note matches as vault search does (ED-21, §20)`, and the last `feat(app): find in note on the core's match groups, one phrase as typed (ED-21, §20)`. Each message ends with the harness's `Co-Authored-By` line.)

### Task 8: Close out milestone 6

- [x] **Step 1: Merge.** Merge `m6-draft` into `m6-finding` once Ben has approved this plan.
- [x] **Step 2: Verify.** `cargo test --workspace`, clippy and fmt; fidelity r1, spacing, home-server and long-5000 (release) at 0 FAIL; the bench; PERF-05 indexing and search (`cargo run --release -p burrow-core --example index_bench`); the leak probe; the pot.
- [x] **Step 3: Final review** of the whole branch on the most capable model; one fix round, one scoped re-review.
- [x] **Step 4: As built.** Append an "As built" section to this plan.
- [x] **Step 5: Ben's checklist.** Hand it to Ben, in fish. Anything he reports is fixed or logged before the merge.

**Ben's checklist (exit: search a large vault, and use the switcher with only the keyboard):**
1. Quick switcher: Ctrl+O, recents on an empty query, fuzzy titles and aliases, Enter, Shift+Enter, Ctrl+Enter to create, Esc; keyboard only; compare with C1, light and dark.
2. Search: Ctrl+Shift+F, words, a "quoted phrase", accents, a front-matter value, opening results (highlights, scroll, the property row), editing clears highlights, Esc; compare with C2 and C4.
3. A large vault: the fixture vault (`cargo run --release -p burrow-core --example fixtures -- $HOME/burrow-fixtures`), searching while it opens and once ready; typing speed in the entry.
4. Tags: the Tags section, the tag filter (C3), body tag clicks, property tag chips, nested tags, Back and Esc.
5. Find in note: Ctrl+F, Enter/Shift+Enter, matches inside bold and link targets, front-matter matches, Esc.
6. Feel: dark mode across everything new, focus after each close, screen reader names if you use Orca.

## As built

### Commits by task
| Task | Commits |
|---|---|
| 0 Planning decisions, plan | 8651361, 247e0bc (plan), 561ad92 (plan after Ben's rulings) |
| 1 Search corpus and queries | f48f153, 9bff6ee; controller 9934a40 (§20) |
| 2 Notes and lines for a tag | 09f56d2 |
| 3 Search service | 6843f08, 0fb63d2 |
| 4 Quick switcher | 2b03e58, 1596827, 92397d5 (pot) |
| 5 Sidebar search, match highlights | 79501f4, 3ffb8c7; controller f346642 (§20) |
| 6 Tags section, tag filter, tag clicks | fec7624, eb258cd; controller 796a94f (§20) |
| 7 Find in note | 53b9adb, 6442aa4; controller 3f58165 (§20) |
| Ben's rulings on the drafted plan | 9f2f249, 42e040d, 8df309f, 6796296 (§20); 93f7e9a, 4c604d1, 2132833, 24e467e |
| 8 Close out | 8cf3224 (merge), e748fa0, 172f3bc, 62d0ddd, 1100087 (final review) |

### How it differs from the original plan
- **Drafted from code.** As in milestones 3 to 5, every task was built and reviewed on `m6-draft`, and this plan records that code. Execution was the merge (8cf3224) plus Task 8.
- **Ben's rulings after the draft (2026-11-26)** changed three things before the merge:
  - **Memory:** search keeps one copy of the text, not a folded copy beside it. That is 70.1 MB for the 69.3 MB fixture vault, down from 139.2 MB.
  - **Find:** it uses the same matcher as vault search instead of `GtkSourceSearchContext`. Its text is one phrase, exactly as typed, not trimmed.
  - **Formatting marks:** search and find match across hidden formatting marks.
- **GtkSourceView's GdkRGBA drop target is removed** (a live G2 path found in the Task 7 audit). Dropping a colour on the editor does nothing.
- **The find checks skip long-5000** (e748fa0). They count R1's matches.

### Rulings
Every ruling is in spec §20 under "Decided while planning milestone 6", with its reason and cost. Ben is most likely to notice:
- **Results:** up to five lines per note, plus "{n} more in this note".
- **Front matter:** a match highlights its property row.
- **Matching:** search words match anywhere in a word. Find text is one phrase.
- **Highlights:** a search's highlights in other windows clear when that search closes or changes.
- **Tags:** listed flat in the sidebar, with a root strip between the tree and Tags. A tag filters itself and its nested tags.
- **Quick switcher:** while indexing, Create opens an existing note of the same name.
- **Ctrl+F:** works with focus in the sidebar.

### Final review (Task 8 Step 3)
- **Fixed (Important):** in a note with a non-Latin property key, matches later on that line got wrong byte ranges and lost their property row (172f3bc). The oracle proptest now builds front matter with non-ASCII keys.
- **Fixed (Minor):**
  - Highlighting matches re-parsed the whole note on the main thread. It now uses the editor's parsed model: 164 ms down to 6.1 ms on a dense 1 MB note (62d0ddd).
  - Closing a window now clears the highlights its search put in other windows.
  - Ctrl+Shift+F is ignored while a dialog is open.
  - A reveal now applies only to the note it was made for.
  - "{n} more in this note" goes to the right line with the find bar open (1100087).
- **Re-review:** approved, with one new minor, which is logged below.

### Known limits
- **GtkGizmo warning:** "snapshot without allocation" shows in the log when stepping through find matches (logged in `docs/editor-notes.md`). No visible effect found.
- **Front matter left open:** a match re-run that lands before an edit's idle re-parse can skip closing typed front matter for that edit. The next cursor move or edit corrects it. This is the same pattern as the link and overlay handlers.
- **Not driven automatically:** these need a live window, so they're on Ben's checklist instead:
  - closing a window whose search highlighted another window
  - Ctrl+Shift+F over a dialog
  - the reveal race
  - "{n} more" with find open
- **Orca:** not checked under Xvfb.

### Deferred items
| Item | Target |
|---|---|
| Replace in find | v2 (ED-21) |

### Final verification (1100087)
- **Checks:** `cargo fmt --check`, clippy `-D warnings` and `cargo test --workspace` (1,028 tests) are clean.
- **Fidelity:** at e748fa0, r1 203/0, spacing 153/0, home-server 180/0, long-5000 (release) 187/0 (find suite skipped). After the final fixes, r1 203/0.
- **Bench (release, long-5000):** every check passes, on two runs:
  - keystroke median 7.15–8.31 ms (p95 under 10 ms)
  - keystroke with find open median 8.59–8.94 ms
  - ED-21 "the": 1,764 matches
  - open, first screen styled: median 23 ms

  The first run failed p95 at 27–31 ms while the reviewer was using the CPU.
- **PERF-05:**
  - scan and build: median 222 ms (target 3 s)
  - corpus fill: 76–94 ms, 70.1 MB held (1.01× the notes)
  - searches: median 8.8–51.0 ms (target 150 ms)
  - `matches_in` on 1 MB: 6.4 ms
  - `match_groups` on a 580 KB line with 40,000 marks: 10.8 ms
- **Leak probe:** 20 switches, 0 alive (buffer, view, scroller, header, properties, editor, find bar), with search highlights and with find open.
- **pot:** 211 entries.

### Ben's checklist (2026-11-28)
Ben went through the checklist and reported no problems.
