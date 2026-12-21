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
    let s = r.notes[0].lines[0].shown.snippet();
    assert_eq!(s.text, "status: draft");
    assert_eq!(s.marks, vec![8..13]);
}

#[test]
fn non_ascii_keys_and_comments_keep_value_offsets() {
    // Masked characters that fold to themselves keep the note on the
    // in-place path; each must still take its full width in bytes.
    for (text, line, range, key) in [
        ("---\n日本: rest\n---\nbody\n", 1, 8..12, "日本"),
        ("---\nтеги: rest\n---\n", 1, 10..14, "теги"),
        ("---\nk: [x, rest] # 🦀 rest\n---\n", 1, 7..11, "k"),
        ("---\n# 🦀\nk: rest\n---\n", 2, 3..7, "k"),
    ] {
        let q = Query::parse("rest");
        let want = vec![MatchGroup {
            line,
            ranges: vec![range.clone()],
            property: Some(key.into()),
        }];
        assert_eq!(match_groups(text, &q), want, "{text:?}");
        assert_eq!(match_groups_folded(text, &q), want, "{text:?}");
        let r = search(&corpus(&[("n.md", text)]), "rest");
        assert_eq!(lines_of(&r), vec![(line, vec![range], Some(key.into()))]);
    }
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
    let s = hit.shown.snippet();
    assert_eq!(s.text, "hello world");
    assert_eq!(s.marks, vec![6..11]);

    let long = format!("{}needle{} needle", "a ".repeat(200), " b".repeat(200));
    let c = corpus(&[("n.md", &long)]);
    let r = search(&c, "needle");
    let hit = &r.notes[0].lines[0];
    assert_eq!(hit.ranges, vec![400..406, long.len() - 6..long.len()]);
    let s = &hit.shown.snippet();
    assert!(s.text.starts_with('…') && s.text.ends_with('…'));
    assert_eq!(s.text.chars().count(), crate::snippet::CHARS + 2);
    // The second match is outside the window.
    assert_eq!(s.marks.len(), 1);
    assert_eq!(&s.text[s.marks[0].clone()], "needle");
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
fn rename_onto_a_folder_or_into_one_replaces_only_what_it_lands_on() {
    let mut c = corpus(&[
        ("a.md", "from a"),
        ("b/x.md", "was in b"),
        ("b/sub/y.md", "was in b"),
        ("bc/keep.md", "keeper"),
    ]);
    // A note renamed onto a folder takes its place; the folder's notes go.
    c.rename(Path::new("a.md"), Path::new("b"));
    assert!(search(&c, "was").notes.is_empty());
    assert_eq!(paths(&search(&c, "keeper")), vec!["bc/keep.md"]);
    // Not a note any more, as the new name has no `.md`.
    assert!(search(&c, "from").notes.is_empty());

    let mut c = corpus(&[
        ("a/x.md", "from a"),
        ("b/x.md", "was in b"),
        ("b/keep.md", "keeper"),
    ]);
    c.rename(Path::new("a"), Path::new("b"));
    assert_eq!(paths(&search(&c, "from")), vec!["b/x.md"]);
    assert!(search(&c, "was").notes.is_empty());
    assert_eq!(paths(&search(&c, "keeper")), vec!["b/keep.md"]);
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
fn build_finds_a_nul_note_by_title_only() {
    // FILE-01: a note with a NUL byte is treated like invalid UTF-8.
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Plum jam.md"), "plum in the body\0\n").unwrap();
    let c = Corpus::build(dir.path(), &[p("Plum jam.md")]);
    let r = search(&c, "plum");
    assert_eq!(paths(&r), vec!["Plum jam.md"]);
    assert!(r.notes[0].lines.is_empty());
    assert!(search(&c, "body").notes.is_empty());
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
                    let s = l.shown.snippet();
                    for sr in &s.marks {
                        prop_assert!(s.text.is_char_boundary(sr.start));
                        prop_assert!(s.text.is_char_boundary(sr.end));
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
        // ß, →, 日, ж and 🦀 fold to themselves and CRLF is plain (the text is still
        // matched in place); é, 한, a lone CR and a combining mark need the
        // folded copy.
        mixed.extend(["é", "ß", "→", "한", "\r", "\u{301}"]);
        // Non-ASCII keys and comments that fold to themselves: masked, yet
        // still on the in-place path.
        mixed.extend(["日: ", "ж: ", "# 🦀 "]);
        let mixed = prop::collection::vec(prop::sample::select(mixed), 0..40);
        // A valid block more often than chance gives one: lines that open
        // with a key or comment, ASCII or not, then values.
        let key = prop::sample::select(vec!["k: ", "日: ", "ж: ", "# 🦀 ", "# ", "  - "]);
        let value = prop::sample::select(vec!["a", "b", "ab ", " ", "\"", "*", "→", "日", "# "]);
        let line = (key, prop::collection::vec(value, 0..6))
            .prop_map(|(k, v)| format!("{k}{}\n", v.concat()));
        let body = prop::collection::vec(prop::sample::select(ASCII.to_vec()), 0..10);
        let front = (prop::collection::vec(line, 1..4), body)
            .prop_map(|(lines, body)| format!("---\n{}---\n{}", lines.concat(), body.concat()));
        prop_oneof![
            plain.prop_map(|v| v.concat()),
            mixed.prop_map(|v| v.concat()),
            front
        ]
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
            // From the editor's parsed model too.
            let model = crate::markdown::parse(&text);
            prop_assert_eq!(&match_groups_with(&text, &model, &query), &want);
            // The forced folded copy agrees too.
            prop_assert_eq!(&match_groups_folded(&text, &query), &want);
            let flat: Vec<(i32, Range<usize>, Option<String>)> = want
                .iter()
                .flat_map(|g| g.ranges.iter().map(|r| (g.line, r.clone(), g.property.clone())))
                .collect();
            prop_assert_eq!(&matches_in(&text, &query), &flat);
            prop_assert_eq!(&match_pieces(match_groups_with(&text, &model, &query)), &flat);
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
    // A worst case: one 566 KB line with 20,000 bold runs. Before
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
