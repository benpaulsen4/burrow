use super::*;
use crate::markdown::{LinkKind, Pos};
use std::fs;

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

/// An index over in-memory notes (and bare files for names ending in
/// something other than `.md`).
fn index(notes: &[(&str, &str)]) -> Index {
    let mut ix = Index::build(Path::new("/nonexistent"), &[]);
    for (path, text) in notes {
        if path.ends_with(".md") {
            ix.update(Path::new(path), text);
        } else {
            ix.add_file(p(path));
        }
    }
    ix
}

#[test]
fn index_is_send() {
    fn assert_send<T: Send>() {}
    assert_send::<Index>();
}

#[test]
fn build_reads_files_and_survives_bad_ones() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("sub")).unwrap();
    fs::write(dir.path().join("A.md"), "# A\n\nSee [[B]].\n").unwrap();
    fs::write(dir.path().join("sub/B.md"), "# B\n").unwrap();
    fs::write(dir.path().join("Bad.md"), [0xFF, 0xFE, 0x00]).unwrap();
    let files = vec![
        p("A.md"),
        p("sub/B.md"),
        p("Bad.md"),
        p("Gone.md"),
        p("pic.png"),
    ];
    let ix = Index::build(dir.path(), &files);
    assert_eq!(ix.note(Path::new("A.md")).unwrap().links.len(), 1);
    let bad = ix.note(Path::new("Bad.md")).unwrap();
    assert_eq!(bad.title, "Bad");
    assert!(bad.links.is_empty() && bad.headings.is_empty());
    // A note that can't be read still counts as a note, and as a link target.
    assert!(ix.note(Path::new("Gone.md")).is_some());
    assert!(ix.note(Path::new("pic.png")).is_none());
    assert_eq!(ix.backlinks(Path::new("sub/B.md")).len(), 1);
    assert!(ix.catalog().contains(Path::new("pic.png")));
}

#[test]
fn build_knows_a_nul_note_by_title_only() {
    // FILE-01: a note with a NUL byte is treated like invalid UTF-8.
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("B.md"), "# B\n").unwrap();
    fs::write(
        dir.path().join("Nul.md"),
        "---\ntags: [t]\nk: 1\n---\n# Head\n\n#tag [[B]]\0\n",
    )
    .unwrap();
    let ix = Index::build(dir.path(), &[p("B.md"), p("Nul.md")]);
    let nul = ix.note(Path::new("Nul.md")).unwrap();
    assert_eq!(nul.title, "Nul");
    assert!(nul.links.is_empty() && nul.headings.is_empty() && nul.tags.is_empty());
    assert!(nul.aliases.is_empty());
    assert!(ix.backlinks(Path::new("B.md")).is_empty());
    assert!(ix.notes_with_tag("tag").is_empty());
    assert!(ix.notes_with_tag("t").is_empty());
    assert!(ix.property_names().is_empty());
}

#[test]
fn title_is_the_file_stem_and_headings_are_listed() {
    let ix = index(&[(
        "f/My note.md",
        "---\ntitle: x\n---\n# One\n\ntext\n\n## Two ##\n\nSetext\n======\n\n```\n# not a heading\n```\n> ### Quoted\n",
    )]);
    let n = ix.note(Path::new("f/My note.md")).unwrap();
    assert_eq!(n.title, "My note");
    let got: Vec<_> = n
        .headings
        .iter()
        .map(|h| (h.level, h.text.as_str(), h.line))
        .collect();
    assert_eq!(
        got,
        [
            (1, "One", 3),
            (2, "Two", 7),
            (1, "Setext", 9),
            (3, "Quoted", 15)
        ]
    );
    let titles: Vec<_> = ix.titles().collect();
    assert_eq!(titles, [(Path::new("f/My note.md"), "My note")]);
}

#[test]
fn links_carry_kind_target_heading_range_and_embed() {
    let ix = index(&[(
        "a.md",
        "See [[B#Part|alias]] and [md](b.md) and inline ![x](in.png) too.\n\n![[pic.png]]\n\nhttps://example.com\n\n![alt](img/x.png)\n\n![remote](https://e.com/r.png)\n\n`[[Code]]`\n",
    )]);
    let links = &ix.note(Path::new("a.md")).unwrap().links;
    let got: Vec<_> = links
        .iter()
        .map(|l| {
            (
                l.kind,
                l.target.as_str(),
                l.heading.as_deref(),
                l.line,
                l.embed,
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (LinkKind::Wiki, "B", Some("Part"), 0, false),
            (LinkKind::Markdown, "b.md", None, 0, false),
            (LinkKind::Markdown, "in.png", None, 0, true),
            (LinkKind::Wiki, "pic.png", None, 2, true),
            (LinkKind::Markdown, "img/x.png", None, 6, true),
            (LinkKind::Markdown, "https://e.com/r.png", None, 8, true),
        ]
    );
    assert_eq!(links[0].range.start, Pos::new(0, 4));
    assert_eq!(links[0].range.end, Pos::new(0, 20));
}

/// A backlink's snippet and the text of its one mark.
fn marked(b: &Backlink) -> (&str, &str) {
    assert_eq!(b.snippet.marks.len(), 1, "{:?}", b.snippet);
    (&b.snippet.text, &b.snippet.text[b.snippet.marks[0].clone()])
}

#[test]
fn backlinks_resolve_and_carry_a_snippet() {
    let ix = index(&[
        ("T.md", "# T\n"),
        (
            "x/From.md",
            "intro\n   Go to [[T|the target]] now  \nmore\n",
        ),
        ("Md.md", "A [link](T.md) here.\n"),
        ("Other.md", "[[Nothing]] and [[T#Missing heading]]\n"),
        ("Self.md", "[[Self]] only\n"),
    ]);
    let got = ix.backlinks(Path::new("T.md"));
    let paths: Vec<_> = got.iter().map(|b| b.from.clone()).collect();
    assert_eq!(paths, [p("Md.md"), p("Other.md"), p("x/From.md")]);
    let b = &got[2];
    assert_eq!(b.line, 1);
    // The line as it shows, the link marked (§20, R4).
    assert_eq!(marked(b), ("Go to the target now", "the target"));
    assert_eq!(marked(&got[0]), ("A link here.", "link"));
    assert!(ix.has_backlinks(Path::new("T.md")));
    assert!(!ix.has_backlinks(Path::new("x/From.md")));
    // A note's link to itself isn't a backlink.
    assert!(ix.backlinks(Path::new("Self.md")).is_empty());
}

#[test]
fn long_lines_give_a_bounded_snippet() {
    let line = format!("{} [[T]] {}", "word ".repeat(200), "tail ".repeat(200));
    let ix = index(&[("T.md", ""), ("L.md", &line)]);
    let b = &ix.backlinks(Path::new("T.md"))[0];
    let n = b.snippet.text.chars().count();
    assert!(n <= crate::snippet::CHARS + 2, "{n}");
    assert_eq!(marked(b).1, "T");
}

#[test]
fn aliases_resolve_and_count_as_backlinks() {
    let ix = index(&[
        ("Target.md", "---\naliases: [Nick, 'Long Name']\n---\n"),
        ("a.md", "[[nick]] and [[Long name]]\n"),
    ]);
    assert_eq!(
        ix.note(Path::new("Target.md")).unwrap().aliases,
        ["Nick", "Long Name"]
    );
    assert_eq!(ix.backlinks(Path::new("Target.md")).len(), 2);
    assert!(ix.unresolved().is_empty());
}

#[test]
fn embeds_of_files_and_notes_count_and_missing_ones_are_unresolved() {
    let ix = index(&[
        ("pic.png", ""),
        ("Note.md", ""),
        ("a.md", "![[pic.png]]\n\n![[Note]]\n\n![](missing.png)\n"),
    ]);
    assert_eq!(ix.backlinks(Path::new("pic.png")).len(), 1);
    // Note embeds are links.
    let n = ix.backlinks(Path::new("Note.md"));
    assert_eq!(n.len(), 1);
    // A note embed shows as written, as the editor shows it.
    assert_eq!(marked(&n[0]), ("![[Note]]", "![[Note]]"));
    assert!(ix.has_backlinks(Path::new("Note.md")));
    assert_eq!(ix.unresolved(), [(p("a.md"), "missing.png".into())]);
    assert_eq!(ix.note(Path::new("a.md")).unwrap().links.len(), 3);
}

#[test]
fn block_references_are_links_without_a_heading() {
    let ix = index(&[
        ("A.md", ""),
        ("b.md", "See [[A#^abc123]] and [[A#Real|x]].\n"),
    ]);
    let links = &ix.note(Path::new("b.md")).unwrap().links;
    assert_eq!(links[0].target, "A");
    assert_eq!(links[0].heading, None);
    assert_eq!(links[1].heading.as_deref(), Some("Real"));
    assert_eq!(ix.backlinks(Path::new("A.md")).len(), 2);
}

#[test]
fn reference_definitions_inline_images_and_front_matter_links_count() {
    let ix = index(&[
        ("T.md", ""),
        ("pic.png", ""),
        (
            "a.md",
            "---\nrelated: \"[[T]]\"\nplain: [[Ignored]]\n---\nText [ref][r] and ![i](pic.png) inline.\n\n[r]: T.md \"title\"\n\n```\n[[Code]]\n```\n<!-- [[Comment]] -->\n",
        ),
    ]);
    let t = ix.backlinks(Path::new("T.md"));
    assert_eq!(t.len(), 2, "front matter string and the definition");
    assert_eq!(t[0].line, 1);
    // Front matter shows as search showed it; a definition and an image in
    // a line of text show as written, as the editor shows them.
    assert_eq!(marked(&t[0]), ("related: \"T\"", "T"));
    assert_eq!(marked(&t[1]), ("[r]: T.md \"title\"", "[r]: T.md"));
    let pic = ix.backlinks(Path::new("pic.png"));
    assert_eq!(marked(&pic[0]).1, "![i](pic.png)");
    assert!(ix.unresolved().is_empty(), "{:?}", ix.unresolved());
}

#[test]
fn linking_notes_counts_every_link_form() {
    let ix = index(&[
        ("T.md", ""),
        ("pic.png", ""),
        ("block.md", "[[T#^id]]\n"),
        ("embed.md", "![[T]]\n"),
        ("def.md", "[r]: T.md\n"),
        ("img.md", "text ![i](pic.png) text\n"),
        ("front.md", "---\nk: '[[T]]'\n---\n"),
        ("none.md", "[[Other]] `[[T]]`\n"),
    ]);
    assert_eq!(
        ix.linking_notes(&[p("T.md"), p("pic.png")]),
        [
            p("block.md"),
            p("def.md"),
            p("embed.md"),
            p("front.md"),
            p("img.md")
        ]
    );
}

#[test]
fn linking_by_names_finds_links_a_move_could_capture() {
    let ix = index(&[
        (
            "a.md",
            "[[Gone]] [[sub/Gone]] [x](../Gone.md#h) ![[Gone]]\n",
        ),
        ("b.md", "[[Other]] [[GONE.md]]\n"),
        ("c.md", "[[Nothing]] `[[Gone]]`\n"),
        ("d.md", "[r]: My%20File.PNG\n"),
    ]);
    let names = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        ix.linking_by_names(&names(&["gone"])),
        [p("a.md"), p("b.md")]
    );
    assert_eq!(ix.linking_by_names(&names(&["my file.png"])), [p("d.md")]);
    assert!(ix.linking_by_names(&names(&["nothing else"])).is_empty());
    assert!(ix.linking_by_names(&[]).is_empty());
}

#[test]
fn unresolved_links_resolve_live_when_the_note_is_created() {
    let mut ix = index(&[(
        "a.md",
        "[[Later]] and [x](Later.md) and [web](https://e.com) and https://e.com\n",
    )]);
    let mut un = ix.unresolved();
    un.sort();
    assert_eq!(
        un,
        [(p("a.md"), "Later".into()), (p("a.md"), "Later.md".into())]
    );
    assert!(!ix.has_backlinks(Path::new("Later.md")));
    ix.update(Path::new("sub/Later.md"), "# Later\n");
    assert!(ix.unresolved().is_empty());
    assert_eq!(ix.backlinks(Path::new("sub/Later.md")).len(), 2);
    ix.remove(Path::new("sub/Later.md"));
    assert_eq!(ix.unresolved().len(), 2);
}

#[test]
fn relative_and_ambiguous_links() {
    let ix = index(&[
        ("A.md", ""),
        ("f/A.md", ""),
        ("f/n.md", "[[A]] [[./A]] [[../A]]\n"),
        ("g/m.md", "[[A]]\n"),
    ]);
    // Exact vault path first: `[[A]]` is the root note from everywhere.
    assert_eq!(ix.backlinks(Path::new("A.md")).len(), 3);
    assert_eq!(ix.backlinks(Path::new("f/A.md")).len(), 1);
}

#[test]
fn accent_twins_are_both_indexed_and_a_link_picks_the_same_one() {
    // Two notes whose names differ only by Unicode form (composed and
    // decomposed "Café"): a disk can hold both, so the index keeps both and
    // a link to either spelling resolves to one of them the same way every
    // time (the alphabetical tie-break: the decomposed path sorts first).
    let composed = "Caf\u{e9}.md";
    let decomposed = "Cafe\u{301}.md";
    let notes = [
        (composed, "# composed\n"),
        (decomposed, "# decomposed\n"),
        ("from.md", "[[Caf\u{e9}]] [[Cafe\u{301}]]\n"),
    ];
    let ix = index(&notes);
    let mut reversed = notes;
    reversed.reverse();
    let rix = index(&reversed);
    for ix in [&ix, &rix] {
        let cat: Vec<_> = ix.catalog().notes().collect();
        assert!(cat.contains(&Path::new(composed)) && cat.contains(&Path::new(decomposed)));
        assert!(ix.note(Path::new(composed)).is_some() && ix.note(Path::new(decomposed)).is_some());
        for target in ["Caf\u{e9}", "cafe\u{301}", "CAF\u{c9}"] {
            let got = ix.catalog().resolve_wiki(Path::new("from.md"), target);
            assert_eq!(
                got.map(|r| r.path),
                Some(PathBuf::from(decomposed)),
                "{target:?}"
            );
        }
        // Both of the links go to the same note; the other has none.
        assert_eq!(ix.backlinks(Path::new(decomposed)).len(), 2);
        assert!(ix.backlinks(Path::new(composed)).is_empty());
    }
}

#[test]
fn linking_notes_lists_notes_to_rewrite() {
    let ix = index(&[
        ("T.md", ""),
        ("U.md", ""),
        ("a.md", "[[T]]\n"),
        ("b.md", "[[U]] [[T]]\n"),
        ("c.md", "[[Other]]\n"),
        ("T2.md", "[[T2]]\n"),
    ]);
    assert_eq!(
        ix.linking_notes(&[p("T.md"), p("U.md")]),
        [p("a.md"), p("b.md")]
    );
    assert_eq!(
        ix.linking_notes(&[p("T2.md")]),
        [p("T2.md")],
        "self links are included"
    );
    assert!(ix.linking_notes(&[]).is_empty());
}

#[test]
fn tags_merge_inline_and_property_case_insensitively_with_nesting() {
    let ix = index(&[
        (
            "a.md",
            "---\ntags: [Home, work/Deep]\n---\n#home #Work/deep #home\n",
        ),
        ("b.md", "#HOME and #work/other and #other/\n`#code`\n"),
        ("c.md", "---\ntags: lonely\n---\n"),
    ]);
    let a = ix.note(Path::new("a.md")).unwrap();
    assert_eq!(a.tags, ["Home", "work/Deep"]);
    let tags = ix.tags();
    let get = |n: &str| tags.iter().find(|(t, _)| t == n).map(|(_, c)| *c);
    // First seen wins the display case, in path order: a.md's property.
    assert_eq!(get("Home"), Some(2));
    assert_eq!(get("work"), Some(2));
    assert_eq!(get("work/Deep"), Some(1));
    assert_eq!(get("work/other"), Some(1));
    assert_eq!(get("lonely"), Some(1));
    assert_eq!(get("other"), Some(1));
    assert!(get("code").is_none());
    // Sorted by folded name.
    let names: Vec<_> = tags.iter().map(|(t, _)| t.to_lowercase()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
}

#[test]
fn update_replaces_a_note_and_its_aliases() {
    let mut ix = index(&[
        ("T.md", "---\naliases: [Old]\n---\n"),
        ("a.md", "[[Old]] [[New]]\n"),
    ]);
    assert_eq!(ix.backlinks(Path::new("T.md")).len(), 1);
    ix.update(Path::new("T.md"), "---\naliases: [New]\n---\n# H\n");
    let got = ix.backlinks(Path::new("T.md"));
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].snippet.marks, vec![4..7]);
    assert_eq!(ix.note(Path::new("T.md")).unwrap().headings.len(), 1);
    assert_eq!(ix.unresolved(), [(p("a.md"), "Old".into())]);
}

#[test]
fn remove_a_file_or_a_folder() {
    let mut ix = index(&[
        ("d/A.md", "[[B]]\n"),
        ("d/s/B.md", "# B\n"),
        ("d/s/pic.png", ""),
        ("d2/C.md", ""),
        ("o.md", "[[B]] [[C]]\n"),
    ]);
    assert_eq!(ix.backlinks(Path::new("d/s/B.md")).len(), 2);
    ix.remove(Path::new("d"));
    assert!(ix.note(Path::new("d/A.md")).is_none());
    assert!(ix.note(Path::new("d/s/B.md")).is_none());
    assert!(!ix.catalog().contains(Path::new("d/s/pic.png")));
    assert!(ix.note(Path::new("d2/C.md")).is_some(), "d2 is not under d");
    assert_eq!(ix.unresolved(), [(p("o.md"), "B".into())]);
    ix.remove(Path::new("d2/C.md"));
    assert_eq!(ix.unresolved().len(), 2);
}

#[test]
fn rename_a_file_or_a_folder_keeps_info() {
    let mut ix = index(&[
        ("a.md", "[[Old]] [[Dir/In]]\n"),
        ("Old.md", "---\naliases: [Al]\n---\n# H\n"),
        ("Dir/In.md", "[[Old]]\n"),
        ("Dir/pic.png", ""),
    ]);
    ix.rename(Path::new("Old.md"), Path::new("New.md"));
    let n = ix.note(Path::new("New.md")).unwrap();
    assert_eq!((n.title.as_str(), n.headings.len()), ("New", 1));
    assert!(ix.note(Path::new("Old.md")).is_none());
    // Links aren't rewritten here: `[[Old]]` now dangles, the alias moved.
    assert_eq!(ix.backlinks(Path::new("New.md")).len(), 0);
    assert_eq!(ix.unresolved().len(), 2);
    ix.rename(Path::new("Dir"), Path::new("Moved/Dir2"));
    assert!(ix.note(Path::new("Moved/Dir2/In.md")).is_some());
    assert!(ix.catalog().contains(Path::new("Moved/Dir2/pic.png")));
    assert!(!ix.catalog().contains(Path::new("Dir/pic.png")));
    // `[[Dir/In]]` named the old folder.
    assert!(ix.backlinks(Path::new("Moved/Dir2/In.md")).is_empty());
    assert!(ix.unresolved().contains(&(p("a.md"), "Dir/In".into())));
}

#[test]
fn add_file_adds_a_target_without_a_note_entry() {
    let mut ix = index(&[("a.md", "![[pic.png]]\n")]);
    assert_eq!(ix.unresolved().len(), 1);
    ix.add_file(p("img/pic.png"));
    assert!(ix.unresolved().is_empty());
    assert!(ix.note(Path::new("img/pic.png")).is_none());
}

/// The name prefilter never changes an answer: compare every target of a
/// generated vault against resolving each link in full.
#[test]
fn prefilter_agrees_with_full_resolution() {
    let dir = tempfile::tempdir().unwrap();
    crate::fixture::write_fixture_vault(dir.path(), 120, 3).unwrap();
    let files: Vec<PathBuf> = crate::vault::scan(dir.path())
        .unwrap()
        .into_iter()
        .filter(|e| e.kind != crate::vault::EntryKind::Folder)
        .map(|e| e.path)
        .collect();
    let ix = Index::build(dir.path(), &files);
    let mut total = 0;
    for target in &files {
        let mut slow = Vec::new();
        for (from, stored) in &ix.notes {
            if from == target {
                continue;
            }
            for (i, l) in stored.info.links.iter().enumerate() {
                if matches!(ix.resolve(from, l), Res::To(t) if &t == target) {
                    slow.push((from.clone(), l.line, stored.info.links[i].range));
                }
            }
        }
        let fast: Vec<_> = ix
            .backlinks(target)
            .into_iter()
            .map(|b| (b.from, b.line, b.range))
            .collect();
        assert_eq!(fast, slow, "{target:?}");
        assert_eq!(ix.has_backlinks(target), !slow.is_empty(), "{target:?}");
        total += slow.len();
    }
    assert!(total > 100, "{total}");
}

#[test]
fn prefilter_handles_encoding_fragments_aliases_and_self_links() {
    let ix = index(&[
        (
            "My Note.md",
            "---\naliases: ['x/y z']\n---\n[self](#h) [[#h]]\n",
        ),
        (
            "d/a.md",
            "[a](../My%20Note.md#top) [b](</My Note.md?q=1>)\n[[x/Y Z]] [[MY NOTE.md]]\n",
        ),
    ]);
    assert_eq!(ix.backlinks(Path::new("My Note.md")).len(), 4);
    assert_eq!(
        ix.linking_notes(&[p("My Note.md")]),
        [p("My Note.md"), p("d/a.md")]
    );
}

#[test]
fn rename_across_note_and_other_extensions() {
    let mut ix = index(&[("a.md", "# A\n"), ("b.txt", "")]);
    ix.rename(Path::new("a.md"), Path::new("a.txt"));
    assert!(ix.note(Path::new("a.txt")).is_none());
    assert_eq!(ix.titles().count(), 0);
    assert!(ix.catalog().contains(Path::new("a.txt")));
    ix.rename(Path::new("b.txt"), Path::new("b.md"));
    assert_eq!(ix.note(Path::new("b.md")).unwrap().title, "b");
    assert_eq!(ix.titles().collect::<Vec<_>>(), [(Path::new("b.md"), "b")]);
}

#[test]
fn rename_onto_an_existing_note_replaces_it_and_its_aliases() {
    let mut ix = index(&[
        ("a.md", "---\naliases: [Al]\n---\n# A\n"),
        ("b.md", "---\naliases: [Bee]\n---\n# B\n"),
    ]);
    ix.rename(Path::new("a.md"), Path::new("b.md"));
    assert_eq!(ix.titles().collect::<Vec<_>>(), [(Path::new("b.md"), "b")]);
    assert_eq!(ix.note(Path::new("b.md")).unwrap().headings[0].text, "A");
    let c = ix.catalog();
    assert!(!c.contains(Path::new("a.md")));
    assert_eq!(
        c.resolve_wiki(Path::new("b.md"), "Al").unwrap().path,
        p("b.md")
    );
    assert!(c.resolve_wiki(Path::new("b.md"), "Bee").is_none());
}

#[test]
fn rename_a_file_onto_a_folder_replaces_what_is_in_it() {
    let mut ix = index(&[
        ("a.md", "# A\n"),
        ("b/x.md", "# X\n"),
        ("b/pic.png", ""),
        ("bc/keep.md", ""),
    ]);
    ix.rename(Path::new("a.md"), Path::new("b"));
    let c = ix.catalog();
    assert!(c.contains(Path::new("b")));
    assert!(!c.contains(Path::new("b/x.md")) && !c.contains(Path::new("b/pic.png")));
    assert!(ix.note(Path::new("b/x.md")).is_none());
    assert_eq!(
        ix.titles().map(|(p, _)| p).collect::<Vec<_>>(),
        [Path::new("bc/keep.md")]
    );
}

#[test]
fn rename_a_plain_file_onto_notes_replaces_them() {
    let mut ix = index(&[
        ("a.txt", ""),
        ("b/x.md", "# X\n"),
        ("c.txt", ""),
        ("d.md", "# D\n[[b/x]]\n"),
    ]);
    ix.rename(Path::new("a.txt"), Path::new("b"));
    assert!(ix.note(Path::new("b/x.md")).is_none());
    assert!(!ix.catalog().contains(Path::new("b/x.md")));
    // A plain file renamed to `.md` onto a note is a note not read yet.
    ix.rename(Path::new("c.txt"), Path::new("d.md"));
    let d = ix.note(Path::new("d.md")).unwrap();
    assert!(d.headings.is_empty() && d.links.is_empty());
}

#[test]
fn rename_a_folder_onto_a_folder_replaces_only_the_files_it_lands_on() {
    let mut ix = index(&[
        ("a/x.md", "# From a\n"),
        ("b/x.md", "# Was in b\n"),
        ("b/keep.md", ""),
    ]);
    ix.rename(Path::new("a"), Path::new("b"));
    assert_eq!(
        ix.note(Path::new("b/x.md")).unwrap().headings[0].text,
        "From a"
    );
    assert!(ix.note(Path::new("b/keep.md")).is_some());
    assert!(!ix.catalog().contains(Path::new("a/x.md")));
    assert_eq!(ix.catalog().files().count(), 2);
}

#[test]
fn renaming_what_the_index_does_not_know_changes_nothing() {
    let mut ix = index(&[("a.md", "# A\n")]);
    ix.rename(Path::new("gone.md"), Path::new("new.md"));
    assert!(!ix.catalog().contains(Path::new("new.md")));
    assert_eq!(ix.titles().count(), 1);
}

#[test]
fn link_targets_resolves_only_that_notes_links() {
    let ix = index(&[
        (
            "a.md",
            "[[B]] [[B]] [[sub/C]] [[Nowhere]] [D](D.md) https://x.org [[a]]",
        ),
        ("B.md", "[[a]]"),
        ("sub/C.md", ""),
        ("D.md", ""),
        ("pic.png", ""),
    ]);
    // Resolved, distinct, in path order; the self link is listed (callers
    // decide), the missing and web links aren't.
    assert_eq!(
        ix.link_targets(Path::new("a.md")),
        [p("B.md"), p("D.md"), p("a.md"), p("sub/C.md")]
    );
    assert_eq!(
        ix.link_targets(Path::new("sub/C.md")),
        Vec::<PathBuf>::new()
    );
    assert_eq!(
        ix.link_targets(Path::new("unknown.md")),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn the_public_headings_are_the_ones_the_index_stores() {
    // The editor scrolls to a `#Heading` link's line with these (LINK-01).
    let text = "---\ntitle: x\n---\n# One\n\n## Two ##\n\nSetext\n======\n";
    let ix = index(&[("n.md", text)]);
    let model = crate::markdown::parse(text);
    assert_eq!(
        headings(text, &model),
        ix.note(Path::new("n.md")).unwrap().headings
    );
    assert_eq!(headings(text, &model).len(), 3);
}

// ---- plan_move (NOTE-04, NOTE-05, NOTE-06) ----

use crate::links::rewrite::Moves;

fn moves_of(pairs: &[(&str, &str)]) -> Moves {
    Moves::new(pairs.iter().map(|(a, b)| (p(a), p(b))).collect())
}

fn paths(v: &[PathBuf]) -> Vec<&str> {
    v.iter().map(|p| p.to_str().unwrap()).collect()
}

#[test]
fn a_plan_lists_the_notes_that_link_to_the_moved_one() {
    let ix = index(&[
        ("A.md", "See [[B]]."),
        ("B.md", "# B"),
        ("C.md", "Nothing."),
    ]);
    let plan = ix.plan_move(&moves_of(&[("B.md", "Bee.md")]));
    assert_eq!(paths(&plan.moved), ["B.md"]);
    assert_eq!(paths(&plan.affected), ["A.md"]);
    assert!(plan.after.contains(Path::new("Bee.md")));
    assert!(!plan.after.contains(Path::new("B.md")));
}

#[test]
fn a_moved_note_with_links_is_affected_and_one_without_is_not() {
    let ix = index(&[
        ("F/Has.md", "[[Other]]"),
        ("F/None.md", "plain"),
        ("Other.md", ""),
    ]);
    let plan = ix.plan_move(&moves_of(&[("F", "G")]));
    assert_eq!(paths(&plan.moved), ["F/Has.md", "F/None.md"]);
    assert_eq!(paths(&plan.affected), ["F/Has.md"]);
    assert!(plan.after.contains(Path::new("G/None.md")));
}

#[test]
fn a_plan_includes_notes_a_moved_name_could_capture() {
    // [[Other]] in C/ meant C/Other; B/Other moving to the root changes that.
    let ix = index(&[
        ("C/N.md", "[[Other]]"),
        ("C/Other.md", ""),
        ("B/Other.md", ""),
        ("Z.md", "[[Zebra]]"),
    ]);
    let plan = ix.plan_move(&moves_of(&[("B/Other.md", "Other.md")]));
    assert_eq!(paths(&plan.affected), ["C/N.md"]);
}

#[test]
fn aliases_follow_a_moved_note_in_the_after_catalog() {
    let ix = index(&[("A.md", "---\naliases: [Ay]\n---\n"), ("L.md", "[[Ay]]")]);
    let plan = ix.plan_move(&moves_of(&[("A.md", "Sub/A.md")]));
    let r = plan.after.resolve_wiki(Path::new("L.md"), "Ay").unwrap();
    assert_eq!(r.path, p("Sub/A.md"));
}

fn name_of(ix: &Index, key: &str) -> Option<PropertyName> {
    ix.property_names().into_iter().find(|n| n.key == key)
}

#[test]
fn property_names_are_sorted_naturally_with_counts() {
    let ix = index(&[
        ("a.md", "---\nitem 10: x\nitem 2: y\nStatus: z\n---\n"),
        ("b.md", "---\nitem 2: q\nstatus: z\n---\n"),
        ("c.md", "# no front matter\n"),
    ]);
    let names = ix.property_names();
    let keys: Vec<_> = names.iter().map(|n| n.key.as_str()).collect();
    assert_eq!(keys, ["item 2", "item 10", "Status", "status"]);
    assert_eq!(names[0].notes, 2);
    assert_eq!(names[2].notes, 1, "keys are case-sensitive");
    assert_eq!(names[3].notes, 1);
}

#[test]
fn property_type_is_the_majority_ties_go_to_table_order() {
    let ix = index(&[
        ("a.md", "---\nk: 1\nt: 2026-11-14\nonly:\nmix: 1\n---\n"),
        ("b.md", "---\nk: 2\nt: hello\nonly:\nmix: [a]\n---\n"),
        ("c.md", "---\nk: three\nt: 2026-11-15\nmix: x\n---\n"),
        ("d.md", "---\nk: 4\nmix:\n---\n"),
    ]);
    assert_eq!(name_of(&ix, "k").unwrap().ty, PropType::Number);
    assert_eq!(name_of(&ix, "t").unwrap().ty, PropType::Date);
    assert_eq!(name_of(&ix, "only").unwrap().ty, PropType::Text);
    // Text, List and Text again: Text 2, List 1.
    assert_eq!(name_of(&ix, "mix").unwrap().ty, PropType::Text);
    let ix = index(&[
        ("a.md", "---\nk: 1\n---\n"),
        ("b.md", "---\nk: [x]\n---\n"),
        ("c.md", "---\nk: true\n---\n"),
    ]);
    assert_eq!(
        name_of(&ix, "k").unwrap().ty,
        PropType::List,
        "three-way tie: List comes before Number and Checkbox"
    );
}

#[test]
fn empty_and_read_only_values_name_the_key_without_voting() {
    let ix = index(&[
        ("a.md", "---\nk:\nn:\n  x: 1\ns: 5\n---\n"),
        ("b.md", "---\nk: [a]\nn: 3\ns: 5\ns: 6\n---\n"),
    ]);
    let k = name_of(&ix, "k").unwrap();
    assert_eq!((k.ty, k.notes), (PropType::List, 2));
    let n = name_of(&ix, "n").unwrap();
    assert_eq!((n.ty, n.notes), (PropType::Number, 2));
    let s = name_of(&ix, "s").unwrap();
    assert_eq!((s.ty, s.notes), (PropType::Number, 2));
    assert_eq!(
        ix.property_values("s"),
        [("5".to_string(), 1)],
        "the duplicated key in b.md is read-only and offers no value"
    );
}

#[test]
fn tags_and_aliases_keep_their_special_types() {
    let ix = index(&[("a.md", "---\ntags: a, b\naliases:\n---\n")]);
    assert_eq!(name_of(&ix, "tags").unwrap().ty, PropType::Tags);
    assert_eq!(name_of(&ix, "aliases").unwrap().ty, PropType::Aliases);
}

#[test]
fn property_values_count_notes_and_list_items_most_used_first() {
    let ix = index(&[
        ("a.md", "---\nstatus: Draft\nlabels: [x, y, x]\nn: 2\n---\n"),
        ("b.md", "---\nstatus: Done\nlabels: [y, item 10]\n---\n"),
        (
            "c.md",
            "---\nstatus: Draft\nlabels: [item 2]\nok: true\n---\n",
        ),
        ("d.md", "---\nstatus:\nlabels: ''\n---\n"),
    ]);
    assert_eq!(
        ix.property_values("status"),
        [("Draft".to_string(), 2), ("Done".to_string(), 1)]
    );
    assert_eq!(
        ix.property_values("labels"),
        [
            ("y".to_string(), 2),
            ("item 2".to_string(), 1),
            ("item 10".to_string(), 1),
            ("x".to_string(), 1),
        ],
        "a note counts once per value, ties in natural order"
    );
    assert_eq!(ix.property_values("n"), [("2".to_string(), 1)]);
    assert_eq!(ix.property_values("ok"), [("true".to_string(), 1)]);
    assert!(ix.property_values("missing").is_empty());
    assert!(ix.property_values("Status").is_empty(), "case-sensitive");
}

#[test]
fn an_update_replaces_a_notes_old_properties() {
    let mut ix = index(&[("a.md", "---\nold: 1\nshared: x\n---\n")]);
    ix.update(Path::new("a.md"), "---\nnew: true\nshared: y\n---\n");
    assert!(name_of(&ix, "old").is_none());
    assert_eq!(name_of(&ix, "new").unwrap().ty, PropType::Checkbox);
    assert_eq!(ix.property_values("shared"), [("y".to_string(), 1)]);
    ix.update(Path::new("a.md"), "# front matter removed\n");
    assert!(ix.property_names().is_empty());
}

#[test]
fn remove_and_rename_keep_properties_current() {
    let mut ix = index(&[
        ("dir/a.md", "---\nk: 1\n---\n"),
        ("b.md", "---\nk: 2\nonly-b: x\n---\n"),
    ]);
    ix.rename(Path::new("dir"), Path::new("moved"));
    assert_eq!(name_of(&ix, "k").unwrap().notes, 2);
    ix.remove(Path::new("b.md"));
    assert!(name_of(&ix, "only-b").is_none());
    assert_eq!(ix.property_values("k"), [("1".to_string(), 1)]);
    ix.remove(Path::new("moved"));
    assert!(ix.property_names().is_empty());
    // A rename over a note replaces the note that was there.
    let mut ix = index(&[
        ("a.md", "---\nfrom-a: 1\n---\n"),
        ("b.md", "---\nfrom-b: 1\n---\n"),
    ]);
    ix.rename(Path::new("a.md"), Path::new("b.md"));
    let keys: Vec<_> = ix.property_names().into_iter().map(|n| n.key).collect();
    assert_eq!(keys, ["from-a"]);
}

#[test]
fn invalid_front_matter_contributes_nothing() {
    let ix = index(&[
        ("a.md", "---\nk: [unclosed\n  : : {\n---\n"),
        ("b.md", "---\n- a\n- b\n---\n"),
        ("c.md", "---\nk: 1\n"),
    ]);
    assert!(ix.property_names().is_empty());
}

#[test]
fn build_reads_properties_from_disk() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("A.md"), "---\nk: 1\n---\n# A\n").unwrap();
    let ix = Index::build(dir.path(), &[p("A.md")]);
    assert_eq!(name_of(&ix, "k").unwrap().ty, PropType::Number);
}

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
