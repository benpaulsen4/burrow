use burrow_core::links::Catalog;
use burrow_core::links::rewrite::{Edit, Moves, apply, revert, rewrite};
use std::path::{Path, PathBuf};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn moves(pairs: &[(&str, &str)]) -> Moves {
    Moves::new(pairs.iter().map(|(a, b)| (p(a), p(b))).collect())
}

/// The catalog after the moves: every file mapped through them.
fn after_of(files: &[&str], m: &Moves) -> Catalog {
    Catalog::new(
        files
            .iter()
            .map(|f| m.map(Path::new(f)).unwrap_or_else(|| p(f))),
    )
}

/// Rewrites `text`, a note at `note` (before the moves), and returns the new
/// text.
fn run(files: &[&str], note: &str, text: &str, pairs: &[(&str, &str)]) -> String {
    let m = moves(pairs);
    let before = Catalog::new(files.iter().map(|f| p(f)));
    let after = after_of(files, &m);
    let edits = rewrite(text, Path::new(note), &m, &before, &after);
    apply(text, &edits)
}

fn edits(files: &[&str], note: &str, text: &str, pairs: &[(&str, &str)]) -> Vec<Edit> {
    let m = moves(pairs);
    let before = Catalog::new(files.iter().map(|f| p(f)));
    let after = after_of(files, &m);
    rewrite(text, Path::new(note), &m, &before, &after)
}

#[test]
fn moves_map_files_folders_and_inverse() {
    let m = moves(&[("a", "b"), ("x/One.md", "x/Two.md")]);
    assert_eq!(m.map(Path::new("a/n.md")), Some(p("b/n.md")));
    assert_eq!(m.map(Path::new("a/s/n.md")), Some(p("b/s/n.md")));
    assert_eq!(m.map(Path::new("a")), Some(p("b")));
    assert_eq!(m.map(Path::new("ab/n.md")), None);
    assert_eq!(m.map(Path::new("x/One.md")), Some(p("x/Two.md")));
    assert_eq!(m.map(Path::new("x/Other.md")), None);
    let inv = m.inverse();
    assert_eq!(inv.map(Path::new("b/s/n.md")), Some(p("a/s/n.md")));
    assert_eq!(inv.map(Path::new("x/Two.md")), Some(p("x/One.md")));
}

#[test]
fn most_specific_move_wins() {
    let m = moves(&[("a", "b"), ("a/n.md", "c/n.md")]);
    assert_eq!(m.map(Path::new("a/n.md")), Some(p("c/n.md")));
    assert_eq!(m.map(Path::new("a/o.md")), Some(p("b/o.md")));
}

#[test]
fn rename_rewrites_every_wikilink_form() {
    let files = ["Old.md", "folder/Old2.md", "img.png", "from.md"];
    let text = "[[Old]] [[Old|alias]] [[Old#Heading]] [[Old#^id]] [[Old.md]] [[old]]\n\
                ![[Old]] ![[img.png|300]] ![[img.png]]\n[[folder/Old2]]\n";
    let out = run(
        &files,
        "from.md",
        text,
        &[
            ("Old.md", "New.md"),
            ("img.png", "pic.png"),
            ("folder/Old2.md", "folder/Two.md"),
        ],
    );
    assert_eq!(
        out,
        "[[New]] [[New|alias]] [[New#Heading]] [[New#^id]] [[New]] [[New]]\n\
         ![[New]] ![[pic.png|300]] ![[pic.png]]\n[[Two]]\n"
    );
}

#[test]
fn only_the_target_part_changes() {
    let out = run(
        &["Old.md", "x.md"],
        "x.md",
        "see [[ Old #Head|the | alias]] now",
        &[("Old.md", "New.md")],
    );
    assert_eq!(out, "see [[ New #Head|the | alias]] now");
}

#[test]
fn same_name_in_other_folders_is_not_touched() {
    let files = ["a/Old.md", "b/Old.md", "c.md", "b/x.md", "a/y.md"];
    let m = [("a/Old.md", "a/New.md")];
    let text = "[[a/Old]] [[b/Old]] [[Old]]";
    // From c.md: `[[Old]]` is ambiguous and picks a/Old (alphabetical).
    let out = run(&files, "c.md", text, &m);
    assert_eq!(out, "[[New]] [[b/Old]] [[New]]");
    // From b/x.md: the same-folder preference makes `[[Old]]` b/Old.
    let out = run(&files, "b/x.md", text, &m);
    assert_eq!(out, "[[New]] [[b/Old]] [[Old]]");
    // From a/y.md it is a/Old.
    let out = run(&files, "a/y.md", text, &m);
    assert_eq!(out, "[[New]] [[b/Old]] [[New]]");
}

#[test]
fn exact_vault_path_beats_the_notes_folder() {
    // `[[A]]` is the root A.md even from a folder holding another A.
    let files = ["A.md", "f/A.md", "f/n.md"];
    let out = run(&files, "f/n.md", "[[A]]", &[("A.md", "Z.md")]);
    assert_eq!(out, "[[Z]]");
    let out = run(&files, "f/n.md", "[[A]]", &[("f/A.md", "f/Z.md")]);
    assert_eq!(out, "[[A]]");
}

#[test]
fn a_move_that_still_resolves_leaves_the_link_alone() {
    let files = ["a/Old.md", "n.md"];
    let text = "[[Old]] [[a/Old]] [[a/Old.md]]";
    // Folder moved: bare name still resolves, the path forms don't.
    let out = run(&files, "n.md", text, &[("a/Old.md", "b/Old.md")]);
    assert_eq!(out, "[[Old]] [[Old]] [[Old]]");
    assert!(edits(&files, "n.md", "[[Old]]", &[("a/Old.md", "b/Old.md")]).is_empty());
}

#[test]
fn ambiguity_after_a_move_gets_a_path() {
    let files = ["a/Old.md", "b/Old.md", "n.md"];
    // `[[a/Old]]` moves to b/… beside the other Old: the name alone is
    // ambiguous, so the shortest unambiguous path is written.
    let out = run(&files, "n.md", "[[a/Old]]", &[("a/Old.md", "b/sub/Old.md")]);
    assert_eq!(out, "[[sub/Old]]");
}

#[test]
fn aliases_are_left_alone() {
    let files = ["Old.md", "n.md"];
    let m = moves(&[("Old.md", "New.md")]);
    let mut before = Catalog::new(files.iter().map(|f| p(f)));
    before.set_aliases(Path::new("Old.md"), vec!["Nick".into()]);
    let mut after = after_of(&files, &m);
    after.set_aliases(Path::new("New.md"), vec!["Nick".into()]);
    let text = "[[Nick]] and [[Old]]";
    let e = rewrite(text, Path::new("n.md"), &m, &before, &after);
    assert_eq!(apply(text, &e), "[[Nick]] and [[New]]");
}

#[test]
fn markdown_links_keep_their_style() {
    let files = ["Old.md", "Old note.md", "img.png", "n.md", "sub/s.md"];
    let text = "[x](Old.md) [x](Old.md#Heading) [x](Old.md \"Title\") [x](Old)\n\
                [y](<Old note.md>) [y](Old%20note.md) ![i](img.png) ![i](<img.png>)\n";
    let out = run(
        &files,
        "n.md",
        text,
        &[
            ("Old.md", "New.md"),
            ("Old note.md", "New note.md"),
            ("img.png", "pics/new pic.png"),
        ],
    );
    assert_eq!(
        out,
        "[x](New.md) [x](New.md#Heading) [x](New.md \"Title\") [x](New)\n\
         [y](<New note.md>) [y](New%20note.md) ![i](pics/new%20pic.png) ![i](<pics/new pic.png>)\n"
    );
}

#[test]
fn markdown_links_from_folders_use_relative_paths() {
    let files = ["folder/Old.md", "sub/s.md", "folder/t.md"];
    let out = run(
        &files,
        "sub/s.md",
        "[x](../folder/Old.md) [y](/folder/Old.md)",
        &[("folder/Old.md", "other/New.md")],
    );
    assert_eq!(out, "[x](../other/New.md) [y](../other/New.md)");
    // Untouched when it still resolves (both moved together).
    let out = run(
        &files,
        "folder/t.md",
        "[x](Old.md)",
        &[("folder", "renamed")],
    );
    assert_eq!(out, "[x](Old.md)");
}

#[test]
fn nested_image_in_a_link_rewrites_both() {
    let files = ["a.png", "Old.md", "n.md"];
    let out = run(
        &files,
        "n.md",
        "[![alt](a.png)](Old.md)",
        &[("a.png", "b.png"), ("Old.md", "New.md")],
    );
    assert_eq!(out, "[![alt](b.png)](New.md)");
}

#[test]
fn web_and_missing_links_are_ignored() {
    let files = ["Old.md", "n.md"];
    let text =
        "[a](https://x.org/Old.md) [[Nope]] [b](Nope.md) [[#Heading]] [c](#h) <https://x.org>";
    let out = run(&files, "n.md", text, &[("Old.md", "New.md")]);
    assert_eq!(out, text);
}

#[test]
fn folder_moves_cover_everything_beneath() {
    let files = ["a/One.md", "a/s/Two.md", "a/pic.png", "n.md"];
    let out = run(
        &files,
        "n.md",
        "[[a/One]] [[a/s/Two]] [[s/Two]] ![[pic.png]] [x](a/One.md) ![y](a/pic.png)",
        &[("a", "b/c")],
    );
    assert_eq!(
        out,
        "[[One]] [[Two]] [[s/Two]] ![[pic.png]] [x](b/c/One.md) ![y](b/c/pic.png)"
    );
}

#[test]
fn a_moved_note_keeps_working_relative_markdown_links() {
    let files = ["a/n.md", "a/img.png", "b/o.md", "top.md"];
    let text = "![i](img.png) [o](../b/o.md) [t](../top.md)";
    // Moved one folder down: every relative path gets a level.
    let out = run(&files, "a/n.md", text, &[("a/n.md", "a/deep/n.md")]);
    assert_eq!(out, "![i](../img.png) [o](../../b/o.md) [t](../../top.md)");
    // Moved to the root.
    let out = run(&files, "a/n.md", text, &[("a/n.md", "n.md")]);
    assert_eq!(out, "![i](a/img.png) [o](b/o.md) [t](top.md)");
}

#[test]
fn a_moved_note_whose_short_wikilink_would_change() {
    // `[[Shared]]` was a/Shared via the same-folder preference. From the
    // root it would be 0/Shared (alphabetical), so it is written as a path.
    let files = ["a/n.md", "a/Shared.md", "0/Shared.md"];
    let out = run(
        &files,
        "a/n.md",
        "[[Shared]] [[Shared#H|s]]",
        &[("a/n.md", "n.md")],
    );
    assert_eq!(out, "[[a/Shared]] [[a/Shared#H|s]]");
    // Moving into a folder that has its own Shared: the bare name would now
    // mean that one.
    let files = ["a/n.md", "a/Shared.md", "z/Shared.md"];
    let out = run(&files, "a/n.md", "[[Shared]]", &[("a/n.md", "z/n.md")]);
    assert_eq!(out, "[[a/Shared]]");
}

#[test]
fn a_moved_note_whose_wikilink_would_break_gets_a_path() {
    // Moved with its sibling out of reach: `[[Sib]]` would not change.
    let files = ["a/n.md", "a/Sib.md"];
    let out = run(&files, "a/n.md", "[[Sib]]", &[("a/n.md", "b/n.md")]);
    assert_eq!(out, "[[Sib]]");
}

#[test]
fn relative_and_anchored_wikilinks() {
    let files = ["a/n.md", "a/A.md", "A.md"];
    // Both move together: the relative form still resolves.
    let out = run(&files, "a/n.md", "[[./A]]", &[("a", "b")]);
    assert_eq!(out, "[[./A]]");
    // The target moved away: the relative form no longer resolves.
    let out = run(&files, "a/n.md", "[[./A]]", &[("a/A.md", "c/A.md")]);
    assert_eq!(out, "[[c/A]]");
    // The note moved but `[[../A]]` still reaches the root A.md.
    let out = run(&files, "a/n.md", "[[../A]]", &[("a/n.md", "b/n.md")]);
    assert_eq!(out, "[[../A]]");
    // Moved to the root, `../A` climbs out of the vault: written as a name.
    let out = run(&files, "a/n.md", "[[../A]]", &[("a/n.md", "n.md")]);
    assert_eq!(out, "[[A]]");
    // `/` anchored: the root A.md renamed.
    let out = run(&files, "a/n.md", "[[/A]]", &[("A.md", "B.md")]);
    assert_eq!(out, "[[B]]");
    // Never written with a leading `/` or `./`.
    assert!(!out.contains("[[/") && !out.contains("[[./"));
}

#[test]
fn code_is_never_touched() {
    let files = ["Old.md", "n.md"];
    let text = "---\ntitle: [[Old]]\n---\n\
                `[[Old]]` and `[x](Old.md)` but [[Old]]\n\n\
                ```\n[[Old]]\n[x](Old.md)\n```\n\n\
                ~~~md\n[[Old]]\n~~~\n\n\
                \x20   [[Old]] indented\n\n\
                ``a `[[Old]]` b``\n\n\
                | a | b |\n|---|---|\n| `[[Old]]` | [[Old]] |\n\n\
                ```\nunterminated [[Old]]\n";
    let out = run(&files, "n.md", text, &[("Old.md", "New.md")]);
    let expected = text
        .replace("but [[Old]]", "but [[New]]")
        .replace("| [[Old]] |", "| [[New]] |");
    assert_eq!(out, expected);
}

#[test]
fn escaped_brackets_are_not_links() {
    let out = run(
        &["Old.md", "n.md"],
        "n.md",
        "\\[[Old]] [[Old]]",
        &[("Old.md", "New.md")],
    );
    assert_eq!(out, "\\[[Old]] [[New]]");
}

#[test]
fn bytes_outside_the_edits_are_identical() {
    let files = ["Old.md", "n.md"];
    let m = [("Old.md", "New.md")];
    let text = "\u{feff}---\r\ntags: [a]\r\n---\r\n\u{e9}\u{4e16}\u{754c} \u{1f600} [[Old]]\r\n\
                lone\rcr [x](Old.md)\u{2029}\u{fc}ber [[Old|\u{e4}]]\n";
    let out = run(&files, "n.md", text, &m);
    assert_eq!(
        out,
        text.replace("[[Old]]", "[[New]]")
            .replace("(Old.md)", "(New.md)")
            .replace("[[Old|\u{e4}]]", "[[New|\u{e4}]]")
    );
    assert!(out.starts_with('\u{feff}'));
}

#[test]
fn edits_are_ordered_and_report_old_and_new() {
    let e = edits(
        &["Old.md", "n.md"],
        "n.md",
        "\u{e9} [[Old]] [x](Old.md)",
        &[("Old.md", "New.md")],
    );
    assert_eq!(e.len(), 2);
    assert!(e[0].range.end <= e[1].range.start);
    assert_eq!(e[0].old, "[[Old]]");
    assert_eq!(e[0].new, "[[New]]");
    assert_eq!(e[1].old, "](Old.md)");
    assert_eq!(e[1].new, "](New.md)");
    let text = "\u{e9} [[Old]] [x](Old.md)";
    assert_eq!(&text[e[0].range.clone()], e[0].old);
}

#[test]
fn nothing_to_do_is_empty() {
    let m = moves(&[("Old.md", "New.md")]);
    let c = Catalog::new([p("Old.md"), p("n.md")]);
    assert!(rewrite("plain text", Path::new("n.md"), &m, &c, &c).is_empty());
    assert!(rewrite("[[Other]]", Path::new("n.md"), &m, &c, &c).is_empty());
}

fn revertible(text: &str) -> (String, Vec<Edit>) {
    let files = ["Old.md", "n.md"];
    let e = edits(&files, "n.md", text, &[("Old.md", "New.md")]);
    (apply(text, &e), e)
}

#[test]
fn revert_round_trips() {
    let text = "a [[Old]] b [x](Old.md) c";
    let (new, e) = revertible(text);
    let r = revert(&new, &e).unwrap();
    assert_eq!(apply(&new, &r), text);
}

#[test]
fn revert_survives_an_edit_before_the_link() {
    let text = "a [[Old]] b [x](Old.md) c";
    let (new, e) = revertible(text);
    let edited = format!("INSERTED \u{e9}\n{new}");
    let r = revert(&edited, &e).unwrap();
    assert_eq!(apply(&edited, &r), format!("INSERTED \u{e9}\n{text}"));
    // And a deletion before it.
    let edited = new.replacen("a ", "", 1);
    let r = revert(&edited, &e).unwrap();
    assert_eq!(apply(&edited, &r), text.replacen("a ", "", 1));
}

#[test]
fn revert_fails_when_a_link_changed() {
    let text = "a [[Old]] b [x](Old.md) c";
    let (new, e) = revertible(text);
    assert!(revert(&new.replace("[[New]]", "[[Newer]]"), &e).is_none());
    assert!(revert(&new.replace("[[New]]", ""), &e).is_none());
}

#[test]
fn revert_handles_two_links_on_one_line() {
    let text = "[[Old]][[Old|x]] [[Old]]";
    let (new, e) = revertible(text);
    assert_eq!(new, "[[New]][[New|x]] [[New]]");
    let edited = format!("> {new}");
    let r = revert(&edited, &e).unwrap();
    assert_eq!(apply(&edited, &r), format!("> {text}"));
}

#[test]
fn revert_pairs_repeated_links_with_the_right_occurrence() {
    // A pre-existing `[[New]]` before the rewritten ones is not an edit.
    let files = ["Old.md", "New.md", "n.md"];
    let text = "[[New]] [[Old]] [[Old]]";
    let m = moves(&[("Old.md", "Gone.md")]);
    let before = Catalog::new(files.iter().map(|f| p(f)));
    let after = after_of(&files, &m);
    let e = rewrite(text, Path::new("n.md"), &m, &before, &after);
    let new = apply(text, &e);
    assert_eq!(new, "[[New]] [[Gone]] [[Gone]]");
    let r = revert(&new, &e).unwrap();
    assert_eq!(apply(&new, &r), text);
}

#[test]
fn revert_of_no_edits_is_empty() {
    assert_eq!(revert("anything", &[]), Some(vec![]));
}

#[test]
fn five_hundred_notes_are_fast() {
    let mut files: Vec<String> = (0..500).map(|i| format!("dir{}/n{i}.md", i % 20)).collect();
    files.push("Old.md".into());
    let refs: Vec<&str> = files.iter().map(String::as_str).collect();
    let m = moves(&[("Old.md", "New.md")]);
    let before = Catalog::new(refs.iter().map(|f| p(f)));
    let after = after_of(&refs, &m);
    let body =
        "# Title\n\nSome text with a [[Old]] link and `code`.\n\n- item [x](Old.md)\n".repeat(40);
    let start = std::time::Instant::now();
    let mut total = 0;
    for f in &files[..500] {
        total += rewrite(&body, Path::new(f), &m, &before, &after).len();
    }
    assert_eq!(total, 500 * 80);
    assert!(
        start.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_move_that_captures_a_link_keeps_its_target() {
    // `[[Other]]` in C/ meant C/Other. B/Other moves to the root, and the
    // exact-path rule would now make `[[Other]]` mean the root note.
    let files = ["B/Other.md", "C/Other.md", "C/n2.md"];
    let out = run(
        &files,
        "C/n2.md",
        "[[Other]] [[Other#H|a]] ![[Other]]",
        &[("B/Other.md", "Other.md")],
    );
    assert_eq!(out, "[[C/Other]] [[C/Other#H|a]] ![[C/Other]]");
    // Markdown links are captured the same way.
    let files = ["B/Other.md", "C/Other.md", "C/n2.md"];
    let out = run(
        &files,
        "C/n2.md",
        "[x](Other.md)",
        &[("B/Other.md", "C/sub/Other.md")],
    );
    assert_eq!(out, "[x](Other.md)");
}

#[test]
fn new_names_lists_what_a_move_makes_reachable() {
    let m = moves(&[
        ("B/Other.md", "Other.md"),
        ("pics", "img"),
        ("x/Äpfel.md", "y/Äpfel.md"),
    ]);
    let files = [
        "B/Other.md",
        "pics/Cat.PNG",
        "pics/s/Dog.png",
        "x/Äpfel.md",
        "k.md",
    ];
    let after = after_of(&files, &m);
    assert_eq!(
        m.new_names(&after),
        vec!["cat.png", "dog.png", "other", "\u{e4}pfel"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>()
    );
}

#[test]
fn quoted_front_matter_strings_are_links() {
    let files = ["Old.md", "n.md"];
    let text = "---\nrelated: \"[[Old]]\"\nlist:\n  - \"[[Old|a]]\"\n  - '[[Old]]'\n\
                inline: [\"[[Old]]\", plain]\nbare: [[Old]]\nnote: x [[Old]] # \"[[Old]]\"\n\
                tags: [a]\n---\n[[Old]]\n";
    let out = run(&files, "n.md", text, &[("Old.md", "New.md")]);
    assert_eq!(
        out,
        "---\nrelated: \"[[New]]\"\nlist:\n  - \"[[New|a]]\"\n  - '[[New]]'\n\
         inline: [\"[[New]]\", plain]\nbare: [[Old]]\nnote: x [[Old]] # \"[[Old]]\"\n\
         tags: [a]\n---\n[[New]]\n"
    );
}

#[test]
fn front_matter_strings_never_get_quote_characters() {
    let files = ["Old.md", "n.md"];
    let text = "---\nr: \"[[Old]]\"\ns: '[[Old]]'\n---\n[[Old]]\n";
    for name in ["a\"b.md", "it's.md", "a\\b.md"] {
        let out = run(&files, "n.md", text, &[("Old.md", name)]);
        let stem = name.trim_end_matches(".md");
        assert_eq!(
            out,
            format!("---\nr: \"[[Old]]\"\ns: '[[Old]]'\n---\n[[{stem}]]\n"),
            "{name}"
        );
    }
}

#[test]
fn reference_definitions_are_rewritten() {
    let files = ["Old.md", "Old note.md", "n.md", "d/img.png"];
    let text = "[a]: Old.md \"Title\"\n[b]: <Old note.md>\n   [c]: Old.md#H\n[d]: d/img.png\n\
                [^1]: Old.md\n    [e]: Old.md\n```\n[f]: Old.md\n```\n[g]: https://x.org/Old.md\n\
                [h]: Old.md trailing junk\n";
    let out = run(
        &files,
        "n.md",
        text,
        &[
            ("Old.md", "New.md"),
            ("Old note.md", "New note.md"),
            ("d/img.png", "d/pic.png"),
        ],
    );
    assert_eq!(
        out,
        "[a]: New.md \"Title\"\n[b]: <New note.md>\n   [c]: New.md#H\n[d]: d/pic.png\n\
         [^1]: Old.md\n    [e]: Old.md\n```\n[f]: Old.md\n```\n[g]: https://x.org/Old.md\n\
         [h]: Old.md trailing junk\n"
    );
}

#[test]
fn html_comments_and_blocks_are_left_alone() {
    let files = ["Old.md", "n.md"];
    let text = "<!-- [[Old]] -->\n<!--\n[[Old]]\n[x](Old.md)\n-->\n[[Old]] <!-- [[Old]] --> [[Old]]\n\n\
                <div>\n[[Old]]\n\n[[Old]]\n<pre>\n[[Old]]\n\n[[Old]]\n</pre>\n[[Old]]\n";
    let out = run(&files, "n.md", text, &[("Old.md", "New.md")]);
    assert_eq!(
        out,
        "<!-- [[Old]] -->\n<!--\n[[Old]]\n[x](Old.md)\n-->\n[[New]] <!-- [[Old]] --> [[New]]\n\n\
         <div>\n[[Old]]\n\n[[New]]\n<pre>\n[[Old]]\n\n[[Old]]\n</pre>\n[[New]]\n"
    );
}

#[test]
fn code_inside_link_text_and_brackets_in_code() {
    let files = ["Old.md", "n.md"];
    let text = "`[` x](Old.md) and [`code`](Old.md) and [a `]` b](Old.md)";
    let out = run(&files, "n.md", text, &[("Old.md", "New.md")]);
    assert_eq!(
        out,
        "`[` x](Old.md) and [`code`](New.md) and [a `]` b](New.md)"
    );
}

#[test]
fn link_text_may_wrap_but_not_across_a_blank_line() {
    let files = ["Old.md", "n.md"];
    let m = [("Old.md", "New.md")];
    let out = run(&files, "n.md", "[a\nb](Old.md)", &m);
    assert_eq!(out, "[a\nb](New.md)");
    let out = run(&files, "n.md", "[a\r\nb](Old.md)", &m);
    assert_eq!(out, "[a\r\nb](New.md)");
    let text = "[a\n\nb](Old.md)";
    assert_eq!(run(&files, "n.md", text, &m), text);
    let text = "[a\n  \nb](Old.md)";
    assert_eq!(run(&files, "n.md", text, &m), text);
}

#[test]
fn a_wikilink_inside_a_markdown_links_text() {
    let files = ["Old.md", "n.md"];
    let out = run(
        &files,
        "n.md",
        "[[[Old]]](Old.md) [see [[Old]]](Old.md)",
        &[("Old.md", "New.md")],
    );
    assert_eq!(out, "[[[New]]](New.md) [see [[New]]](New.md)");
}

#[test]
fn an_escaped_bang_makes_no_image() {
    // `\![x](Old.md)` is a plain link (the note, not an image).
    let files = ["Old.md", "n.md"];
    let out = run(&files, "n.md", "\\![x](Old.md)", &[("Old.md", "New.md")]);
    assert_eq!(out, "\\![x](New.md)");
}

#[test]
fn edits_that_change_nothing_are_dropped() {
    // `[[Same]]` can't be told apart from the other note by any text, so the
    // rewrite would write what is already there.
    let files = ["a/Same.md", "A/same.md", "n.md"];
    let m = moves(&[("a/Same.md", "Same.md")]);
    let before = Catalog::new(files.iter().map(|f| p(f)));
    let after = after_of(&files, &m);
    let e = rewrite("[[A/same]]", Path::new("n.md"), &m, &before, &after);
    for e in &e {
        assert_ne!(e.old, e.new);
    }
}

#[test]
fn revert_never_matches_code_or_plain_text() {
    // The rewritten link was deleted, but the same text sits in a code span,
    // a code block and an HTML comment: none of them is a link, so Undo must
    // skip the note rather than "revert" them.
    let text = "a [[Old]] b [x](Old.md) c";
    let (new, e) = revertible(text);
    let edited = "a `[[New]]` b `[x](New.md)` c\n\n```\n[[New]] [x](New.md)\n```\n";
    assert!(revert(edited, &e).is_none());
    assert!(revert("<!-- [[New]] [x](New.md) -->\n", &e).is_none());
    // The real links in place still revert, whatever else is around them.
    let mixed = format!("`[[New]]` {new}");
    let r = revert(&mixed, &e).unwrap();
    assert_eq!(apply(&mixed, &r), format!("`[[New]]` {text}"));
}
