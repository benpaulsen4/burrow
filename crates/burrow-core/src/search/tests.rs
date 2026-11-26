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
fn front_value_keys_names_the_value_an_offset_is_in() {
    // ED-21 (§20): find in note steps onto a value's row, and drops a match
    // in a key, a delimiter or a comment.
    let text = "---\ntitle: Café notes # c\ntags: [cafe, b]\n---\nbody tags\n";
    let at = |s: &str| text.find(s).unwrap();
    assert_eq!(
        front_value_keys(text, &[at("Café"), at("notes"), at("cafe"), at(" b]") + 1]),
        vec![
            Some("title".to_string()),
            Some("title".to_string()),
            Some("tags".to_string()),
            Some("tags".to_string()),
        ]
    );
    assert_eq!(
        front_value_keys(
            text,
            &[0, at("title"), at("# c") + 2, at("tags:"), at("body")]
        ),
        vec![None, None, None, None, None]
    );
    assert_eq!(
        front_value_keys("no front matter\n", &[0, 3]),
        vec![None, None]
    );
    assert!(front_value_keys(text, &[]).is_empty());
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
