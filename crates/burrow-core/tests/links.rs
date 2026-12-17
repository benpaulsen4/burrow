use burrow_core::links::*;
use burrow_core::markdown::ImageSource;
use proptest::prelude::*;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

fn cat(files: &[&str]) -> Catalog {
    Catalog::new(files.iter().map(PathBuf::from))
}

fn wiki(c: &Catalog, from: &str, target: &str) -> Option<String> {
    c.resolve_wiki(Path::new(from), target)
        .map(|r| r.path.to_string_lossy().into_owned())
}

#[test]
fn matches_case_insensitively_and_defaults_to_md() {
    let c = cat(&["Home Server.md", "pic.PNG"]);
    assert_eq!(
        wiki(&c, "x.md", "home server").as_deref(),
        Some("Home Server.md")
    );
    assert_eq!(
        wiki(&c, "x.md", "Home Server.md").as_deref(),
        Some("Home Server.md")
    );
    assert_eq!(wiki(&c, "x.md", "PIC.png").as_deref(), Some("pic.PNG"));
    assert_eq!(wiki(&c, "x.md", "nope"), None);
    assert_eq!(wiki(&c, "x.md", ""), None);
    assert_eq!(
        wiki(&c, "x.md", "  Home Server  ").as_deref(),
        Some("Home Server.md")
    );
}

#[test]
fn ambiguity_prefers_the_linking_notes_folder() {
    let c = cat(&["a/Note.md", "b/Note.md", "b/c/Note.md"]);
    assert_eq!(wiki(&c, "b/from.md", "Note").as_deref(), Some("b/Note.md"));
    assert_eq!(
        wiki(&c, "b/c/from.md", "Note").as_deref(),
        Some("b/c/Note.md")
    );
}

#[test]
fn an_exact_vault_path_beats_the_linking_notes_folder() {
    let c = cat(&["A.md", "Folder/A.md", "Folder/B.md"]);
    assert_eq!(wiki(&c, "Folder/B.md", "A").as_deref(), Some("A.md"));
    assert_eq!(wiki(&c, "Folder/B.md", "a.md").as_deref(), Some("A.md"));
    // Without a root file, the linking note's folder still wins.
    let c = cat(&["x/A.md", "Folder/A.md"]);
    assert_eq!(wiki(&c, "Folder/B.md", "A").as_deref(), Some("Folder/A.md"));
}

#[test]
fn relative_wikilinks_resolve_against_the_notes_folder() {
    let c = cat(&["A.md", "a/A.md", "a/b/A.md", "x/A.md", "a/pic.png"]);
    assert_eq!(wiki(&c, "a/f.md", "./A").as_deref(), Some("a/A.md"));
    assert_eq!(wiki(&c, "a/f.md", "../A").as_deref(), Some("A.md"));
    assert_eq!(wiki(&c, "a/f.md", "./b/a.md").as_deref(), Some("a/b/A.md"));
    assert_eq!(
        wiki(&c, "a/b/f.md", "../../x/../A").as_deref(),
        Some("A.md")
    );
    assert_eq!(
        wiki(&c, "a/f.md", "./pic.png").as_deref(),
        Some("a/pic.png")
    );
    assert_eq!(wiki(&c, "a/f.md", "../../A"), None);
    assert_eq!(wiki(&c, "f.md", "../A"), None);
    assert_eq!(wiki(&c, "a/f.md", "./missing"), None);
}

#[test]
fn ambiguity_then_the_shortest_path() {
    let c = cat(&["a/b/Note.md", "z/Note.md"]);
    assert_eq!(wiki(&c, "q/from.md", "Note").as_deref(), Some("z/Note.md"));
}

#[test]
fn ambiguity_then_alphabetical() {
    let c = cat(&["b/Note.md", "a/Note.md"]);
    assert_eq!(wiki(&c, "q/from.md", "Note").as_deref(), Some("a/Note.md"));
}

#[test]
fn explicit_paths_match_whole_and_partial() {
    let c = cat(&["a/b/Note.md", "Note.md", "x/a/b/Note.md"]);
    assert_eq!(wiki(&c, "f.md", "a/b/Note").as_deref(), Some("a/b/Note.md"));
    assert_eq!(
        wiki(&c, "f.md", "A/B/note.md").as_deref(),
        Some("a/b/Note.md")
    );
    assert_eq!(
        wiki(&c, "f.md", "/a/b/Note").as_deref(),
        Some("a/b/Note.md")
    );
    // A partial suffix matches, on folder boundaries only.
    assert_eq!(wiki(&c, "f.md", "b/Note").as_deref(), Some("a/b/Note.md"));
    assert_eq!(wiki(&c, "f.md", "ab/Note"), None);
    // The whole path beats a suffix match, even from the other folder.
    assert_eq!(
        wiki(&c, "x/a/b/f.md", "a/b/Note").as_deref(),
        Some("a/b/Note.md")
    );
}

#[test]
fn aliases_resolve_but_filenames_win() {
    let mut c = cat(&["Passwords.md", "Notes/Other.md"]);
    c.set_aliases(
        Path::new("Passwords.md"),
        vec!["Secrets".into(), " ".into()],
    );
    c.set_aliases(Path::new("Notes/Other.md"), vec!["Passwords".into()]);
    let r = c.resolve_wiki(Path::new("f.md"), "secrets").unwrap();
    assert_eq!(
        r,
        Resolved {
            path: "Passwords.md".into(),
            via_alias: true
        }
    );
    let r = c.resolve_wiki(Path::new("f.md"), "Passwords").unwrap();
    assert_eq!(
        r,
        Resolved {
            path: "Passwords.md".into(),
            via_alias: false
        }
    );
    // Replacing aliases drops the old ones.
    c.set_aliases(Path::new("Passwords.md"), vec!["Vault".into()]);
    assert_eq!(wiki(&c, "f.md", "Secrets"), None);
    assert_eq!(wiki(&c, "f.md", "vault").as_deref(), Some("Passwords.md"));
    // Removing the note removes its aliases.
    c.remove(Path::new("Passwords.md"));
    assert_eq!(wiki(&c, "f.md", "vault"), None);
    assert!(!c.contains(Path::new("Passwords.md")));
}

#[test]
fn alias_ties_use_the_same_tie_break() {
    let mut c = cat(&["a/One.md", "b/Two.md"]);
    c.set_aliases(Path::new("a/One.md"), vec!["X".into()]);
    c.set_aliases(Path::new("b/Two.md"), vec!["X".into()]);
    assert_eq!(wiki(&c, "b/f.md", "X").as_deref(), Some("b/Two.md"));
    assert_eq!(wiki(&c, "q/f.md", "X").as_deref(), Some("a/One.md"));
}

#[test]
fn unicode_folds_and_normalises() {
    let c = cat(&["Äpfel.md"]);
    assert_eq!(wiki(&c, "f.md", "äpfel").as_deref(), Some("Äpfel.md"));
    // NFD input finds an NFC file and the other way round.
    assert_eq!(
        wiki(&c, "f.md", "A\u{308}pfel").as_deref(),
        Some("Äpfel.md")
    );
    let nfd = cat(&["A\u{308}pfel.md"]);
    assert_eq!(
        wiki(&nfd, "f.md", "Äpfel").as_deref(),
        Some("A\u{308}pfel.md")
    );
}

#[test]
fn dots_in_a_name_are_not_an_extension() {
    let c = cat(&["v1.2 notes.md", "doc.pdf"]);
    assert_eq!(
        wiki(&c, "f.md", "v1.2 notes").as_deref(),
        Some("v1.2 notes.md")
    );
    assert_eq!(wiki(&c, "f.md", "doc.pdf").as_deref(), Some("doc.pdf"));
}

#[test]
fn catalog_insert_remove_and_notes() {
    let mut c = cat(&["b.md", "a.md", "img.png"]);
    assert_eq!(
        c.notes().collect::<Vec<_>>(),
        [Path::new("a.md"), Path::new("b.md")]
    );
    c.insert("c.MD".into());
    c.insert("c.MD".into());
    assert_eq!(c.notes().count(), 3);
    c.remove(Path::new("c.MD"));
    c.remove(Path::new("c.MD"));
    assert_eq!(c.notes().count(), 2);
    assert!(c.contains(Path::new("img.png")));
}

#[test]
fn markdown_links_resolve_relative_and_decoded() {
    let c = cat(&["a/b/Note One.md", "a/doc.pdf", "top.md"]);
    let from = Path::new("a/from.md");
    let md = |u: &str| c.resolve_markdown(from, u);
    assert_eq!(
        md("b/Note%20One.md"),
        MdTarget::Note("a/b/Note One.md".into())
    );
    assert_eq!(
        md("./b/../b/Note%20One.md#Heading"),
        MdTarget::Note("a/b/Note One.md".into())
    );
    assert_eq!(md("doc.pdf"), MdTarget::File("a/doc.pdf".into()));
    assert_eq!(md("../top.md"), MdTarget::Note("top.md".into()));
    assert_eq!(md("/top.md"), MdTarget::Note("top.md".into()));
    assert_eq!(md("gone.md"), MdTarget::Missing("a/gone.md".into()));
    assert_eq!(md("#frag"), MdTarget::Note(from.into()));
    assert_eq!(
        md("B/NOTE%20one.md"),
        MdTarget::Note("a/b/Note One.md".into())
    );
    // A bad escape stays literal.
    assert_eq!(md("100%.md"), MdTarget::Missing("a/100%.md".into()));
    assert_eq!(md("100%"), MdTarget::Missing("a/100%".into()));
}

#[test]
fn markdown_links_fall_back_to_a_wikilike_lookup() {
    let c = cat(&[
        "z/Note One.md",
        "a/b/Deep.md",
        "a/from.md",
        "A.md",
        "a/doc.pdf",
        "q/doc.pdf",
    ]);
    let from = Path::new("a/from.md");
    let md = |u: &str| c.resolve_markdown(from, u);
    // By name, anywhere in the vault.
    assert_eq!(md("Note%20One.md"), MdTarget::Note("z/Note One.md".into()));
    assert_eq!(md("note%20one"), MdTarget::Note("z/Note One.md".into()));
    // By trailing vault path.
    assert_eq!(md("b/Deep.md"), MdTarget::Note("a/b/Deep.md".into()));
    // Relative first: a/doc.pdf, not q/doc.pdf.
    assert_eq!(md("doc.pdf"), MdTarget::File("a/doc.pdf".into()));
    // A fallback hit by exact vault path beats the folder preference.
    assert_eq!(md("A.md"), MdTarget::Note("A.md".into()));
    // The would-be path stays relative.
    assert_eq!(
        md("nope/Gone.md"),
        MdTarget::Missing("a/nope/Gone.md".into())
    );
    // Aliases don't apply to Markdown links.
    let mut c2 = cat(&["Real.md"]);
    c2.set_aliases(Path::new("Real.md"), vec!["Nick".into()]);
    assert_eq!(
        c2.resolve_markdown(from, "Nick"),
        MdTarget::Missing("a/Nick".into())
    );
}

#[test]
fn markdown_links_never_leave_the_vault() {
    let c = cat(&["top.md"]);
    let from = Path::new("a/from.md");
    assert_eq!(
        c.resolve_markdown(from, "../../etc/passwd"),
        MdTarget::Missing("../etc/passwd".into())
    );
    assert_eq!(
        c.resolve_markdown(Path::new("f.md"), "../top.md"),
        MdTarget::Missing("../top.md".into())
    );
    assert_eq!(
        c.resolve_markdown(from, "..%2F..%2Fx.md"),
        MdTarget::Missing("../x.md".into())
    );
}

#[test]
fn markdown_web_links() {
    let c = cat(&[]);
    let from = Path::new("f.md");
    for u in [
        "https://x.y/a b",
        "http://x",
        "mailto:a@b.c",
        "obsidian://open",
        "//cdn.x/y",
    ] {
        assert_eq!(c.resolve_markdown(from, u), MdTarget::Web(u.into()));
    }
    // A colon later in a path isn't a scheme.
    assert_eq!(
        c.resolve_markdown(from, "a/b:c.md"),
        MdTarget::Missing("a/b:c.md".into())
    );
}

#[test]
fn images_resolve_relative_then_root_then_by_name() {
    let c = cat(&[
        "a/pic.png",
        "pic.png",
        "img/Cat Photo.jpg",
        "a/n.md",
        "deep/x/Cat Photo.jpg",
    ]);
    let from = Path::new("a/n.md");
    let path = |p: &str| c.resolve_image(from, &ImageSource::Path(p.into()));
    assert_eq!(path("pic.png"), ImageTarget::File("a/pic.png".into()));
    assert_eq!(path("/pic.png"), ImageTarget::File("pic.png".into()));
    assert_eq!(
        path("img/Cat%20Photo.jpg"),
        ImageTarget::File("img/Cat Photo.jpg".into())
    );
    assert_eq!(path("nope.png"), ImageTarget::Missing("nope.png".into()));
    assert_eq!(
        path("../../x.png"),
        ImageTarget::Missing("../../x.png".into())
    );
    assert_eq!(
        path("data:image/png;base64,AAAA"),
        ImageTarget::Missing("data:image/png;base64,AAAA".into())
    );
    assert_eq!(
        path("HTTPS://x/y.png"),
        ImageTarget::Remote("HTTPS://x/y.png".into())
    );
    let embed = |n: &str| c.resolve_image(from, &ImageSource::Embed(n.into()));
    assert_eq!(embed("pic.png"), ImageTarget::File("pic.png".into()));
    assert_eq!(
        embed("cat photo.jpg"),
        ImageTarget::File("img/Cat Photo.jpg".into())
    );
    assert_eq!(embed("zip.png"), ImageTarget::Missing("zip.png".into()));
    assert_eq!(
        c.resolve_image(from, &ImageSource::Remote("https://x/y.png".into())),
        ImageTarget::Remote("https://x/y.png".into())
    );
}

#[test]
fn a_note_is_never_an_image() {
    let c = cat(&["Note.md", "a/n.md"]);
    let from = Path::new("a/n.md");
    assert_eq!(
        c.resolve_image(from, &ImageSource::Embed("Note".into())),
        ImageTarget::Missing("Note".into())
    );
    assert_eq!(
        c.resolve_image(from, &ImageSource::Path("../Note.md".into())),
        ImageTarget::Missing("../Note.md".into())
    );
}

#[test]
fn image_relative_to_note_beats_root() {
    let c = cat(&["a/pic.png", "pic.png"]);
    let r = c.resolve_image(Path::new("a/n.md"), &ImageSource::Path("pic.png".into()));
    assert_eq!(r, ImageTarget::File("a/pic.png".into()));
    let r = c.resolve_image(Path::new("b/n.md"), &ImageSource::Path("pic.png".into()));
    assert_eq!(r, ImageTarget::File("pic.png".into()));
}

/// A source that doesn't decode to UTF-8 is read as written, so a file
/// literally named `%FF.png` is found.
#[test]
fn an_image_path_that_does_not_decode_finds_the_file_named_so() {
    let c = cat(&["a/%FF.png"]);
    let r = c.resolve_image(Path::new("a/n.md"), &ImageSource::Path("%FF.png".into()));
    assert_eq!(r, ImageTarget::File("a/%FF.png".into()));
}

#[test]
fn wiki_text_is_the_bare_name_when_unique() {
    let c = cat(&["a/Note.md", "b/Other.md", "b/pic.png", "Äpfel.md"]);
    let from = Path::new("b/from.md");
    assert_eq!(c.wiki_text(from, Path::new("a/Note.md")), "Note");
    assert_eq!(c.wiki_text(from, Path::new("b/pic.png")), "pic.png");
    assert_eq!(c.wiki_text(from, Path::new("Äpfel.md")), "Äpfel");
}

#[test]
fn wiki_text_adds_the_shortest_disambiguating_path() {
    let c = cat(&[
        "a/Note.md",
        "b/Note.md",
        "a/x/Note.md",
        "c/y/Deep.md",
        "d/y/Deep.md",
    ]);
    let from = Path::new("q/from.md");
    // a/Note and b/Note tie on name; the shortest-path tie-break doesn't pick a/x/Note.
    assert_eq!(c.wiki_text(from, Path::new("a/x/Note.md")), "x/Note");
    // Same folder wins the bare name.
    assert_eq!(
        c.wiki_text(Path::new("b/f.md"), Path::new("b/Note.md")),
        "Note"
    );
    assert_eq!(c.wiki_text(from, Path::new("b/Note.md")), "b/Note");
    assert_eq!(c.wiki_text(from, Path::new("d/y/Deep.md")), "d/y/Deep");
    // The alphabetical winner needs no path.
    assert_eq!(c.wiki_text(from, Path::new("a/Note.md")), "Note");
}

#[test]
fn wiki_text_is_not_fooled_by_an_alias_or_an_exact_deeper_path() {
    let mut c = cat(&["Real.md", "Other.md", "x/a/Note.md", "a/Note.md"]);
    c.set_aliases(Path::new("Other.md"), vec!["Alias".into()]);
    assert_eq!(c.wiki_text(Path::new("f.md"), Path::new("Real.md")), "Real");
    // From next to x/a/Note.md, a/Note.md still gets a path that finds it.
    let t = c.wiki_text(Path::new("x/a/f.md"), Path::new("a/Note.md"));
    assert_eq!(wiki(&c, "x/a/f.md", &t).as_deref(), Some("a/Note.md"));
}

#[test]
fn a_leading_slash_anchors_at_the_root_but_is_never_written() {
    let c = cat(&["n.md", "a/n.md", "a/b/n.md"]);
    assert_eq!(wiki(&c, "a/f.md", "/n").as_deref(), Some("n.md"));
    assert_eq!(wiki(&c, "a/f.md", "/a/n").as_deref(), Some("a/n.md"));
    assert_eq!(wiki(&c, "a/f.md", "/b/n"), None);
    assert_eq!(c.wiki_text(Path::new("a/f.md"), Path::new("n.md")), "n");
    assert_eq!(c.wiki_text(Path::new("a/f.md"), Path::new("a/n.md")), "a/n");
    assert_eq!(c.wiki_text(Path::new("f.md"), Path::new("a/b/n.md")), "b/n");
}

#[test]
fn wiki_text_edge_cases() {
    // A stem ending in .md keeps the whole file name.
    let c = cat(&["x.md.md", "x.md", "y.md.png"]);
    let f = Path::new("f.md");
    assert_eq!(c.wiki_text(f, Path::new("x.md.md")), "x.md.md");
    assert_eq!(wiki(&c, "f.md", "x.md.md").as_deref(), Some("x.md.md"));
    assert_eq!(c.wiki_text(f, Path::new("x.md")), "x");
    assert_eq!(c.wiki_text(f, Path::new("y.md.png")), "y.md.png");
    // An extensionless file that no note shadows.
    let c = cat(&["LICENSE", "a/Note.md"]);
    assert_eq!(c.wiki_text(f, Path::new("LICENSE")), "LICENSE");
    assert_eq!(wiki(&c, "f.md", "LICENSE").as_deref(), Some("LICENSE"));
    // NFC and NFD twins in different folders get a path.
    let c = cat(&["a/\u{e9}.md", "b/e\u{301}.md"]);
    assert_eq!(c.wiki_text(f, Path::new("a/\u{e9}.md")), "\u{e9}");
    assert_eq!(c.wiki_text(f, Path::new("b/e\u{301}.md")), "b/e\u{301}");
}

#[test]
fn markdown_url_is_relative_and_encoded() {
    let u = |f: &str, t: &str| markdown_url(Path::new(f), Path::new(t));
    assert_eq!(u("a/from.md", "a/Note One.md"), "Note%20One.md");
    assert_eq!(u("a/from.md", "b/Note.md"), "../b/Note.md");
    assert_eq!(u("from.md", "a/b/Note.md"), "a/b/Note.md");
    assert_eq!(u("a/b/from.md", "a/Note.md"), "../Note.md");
    assert_eq!(u("a/from.md", "a/from.md"), "from.md");
    assert_eq!(u("a/b/from.md", "a/c/Note.md"), "../c/Note.md");
    assert_eq!(
        u("from.md", "100% (draft) #1.md"),
        "100%25%20%28draft%29%20%231.md"
    );
    assert_eq!(u("from.md", "Äpfel.md"), "Äpfel.md");
    assert_eq!(u("from.md", "a|b.md"), "a%7Cb.md");
}

#[test]
fn markdown_url_round_trips_through_resolve_markdown() {
    let c = cat(&["a/b/from.md", "x/100% (draft) #1?.md", "a/Äpfel [1].md"]);
    for f in ["a/b/from.md", "x/100% (draft) #1?.md"] {
        for t in ["x/100% (draft) #1?.md", "a/Äpfel [1].md", "a/b/from.md"] {
            let url = markdown_url(Path::new(f), Path::new(t));
            assert_eq!(
                c.resolve_markdown(Path::new(f), &url),
                MdTarget::Note(t.into()),
                "{f} -> {url}"
            );
        }
    }
}

#[test]
fn headings_match_loosely() {
    let h: Vec<String> = ["Intro", "Setup  steps", "setup steps", "Ünï"]
        .map(String::from)
        .to_vec();
    assert_eq!(find_heading(&h, "intro"), Some(0));
    assert_eq!(find_heading(&h, " Setup steps "), Some(1));
    assert_eq!(find_heading(&h, "ünï"), Some(3));
    assert_eq!(find_heading(&h, "Missing"), None);
    assert_eq!(find_heading(&[], "x"), None);
}

fn path_strategy() -> impl Strategy<Value = String> {
    let dir = prop::sample::select(vec!["", "a/", "b/", "a/b/", "x/a/", "b/a/", "\u{c4}/"]);
    let name = prop::sample::select(vec![
        "n1", "N1", "n2", "\u{e9}", "e\u{301}", "Note", "a b", "x.md", "v1.2",
    ]);
    let ext = prop::sample::select(vec![".md", ".md", ".md", ".png", ".pdf", ""]);
    (dir, name, ext).prop_map(|(d, n, e)| format!("{d}{n}{e}"))
}

fn folded(p: &str) -> String {
    p.nfc().collect::<String>().to_lowercase()
}

/// The text a trailing-`k`-parts form of `t` would be written as.
fn tail_text(t: &Path, k: usize) -> String {
    let parts: Vec<String> = t.iter().map(|c| c.to_string_lossy().into_owned()).collect();
    let mut tail = parts[parts.len() - k..].to_vec();
    let last = tail.last_mut().unwrap();
    let is_note = t.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"));
    if is_note && !last[..last.len() - 3].to_lowercase().ends_with(".md") {
        last.truncate(last.len() - 3);
    }
    tail.join("/")
}

proptest! {
    #[test]
    fn writing_rule_round_trips(
        raw in prop::collection::vec(path_strategy(), 1..14),
        alias_picks in prop::collection::vec(
            prop::sample::select(vec!["n1", "Note", "x.md", "zzz", "\u{e9}"]), 0..6),
    ) {
        // Files whose folded paths collide can't be told apart by design.
        let mut seen = std::collections::HashSet::new();
        let files: Vec<PathBuf> = raw
            .iter()
            .filter(|p| seen.insert(folded(p)))
            .map(PathBuf::from)
            .collect();
        let mut c = Catalog::new(files.clone());
        let notes: Vec<PathBuf> = c.notes().map(Path::to_path_buf).collect();
        for (n, a) in notes.iter().zip(&alias_picks) {
            c.set_aliases(n, vec![a.to_string()]);
        }
        let all: std::collections::HashSet<String> =
            files.iter().map(|f| folded(&f.to_string_lossy())).collect();
        // A non-note whose name plus `.md` is a note (`Note` beside `Note.md`)
        // can't be written as a wikilink: the extensionless form means the note.
        let reachable = |t: &PathBuf| {
            let is_note = t.extension().is_some_and(|e| e.eq_ignore_ascii_case("md"));
            let name = folded(&t.file_name().unwrap().to_string_lossy());
            is_note
                || !all
                    .iter()
                    .any(|f| f.rsplit('/').next() == Some(&format!("{name}.md")))
        };
        for from in &notes {
            for t in files.iter().filter(|t| reachable(t)) {
                let text = c.wiki_text(from, t);
                let r = c.resolve_wiki(from, &text);
                prop_assert_eq!(r.map(|r| r.path), Some(t.clone()), "from {:?} text {:?}", from, text);
                // Shortest: no shorter trailing form finds the target.
                let n = text.split('/').count();
                for k in 1..n.min(t.iter().count()) {
                    let shorter = tail_text(t, k);
                    let r = c.resolve_wiki(from, &shorter).map(|r| r.path);
                    prop_assert_ne!(r, Some(t.clone()), "from {:?} {:?} is shorter than {:?}", from, shorter, text);
                }
                let url = markdown_url(from, t);
                let m = c.resolve_markdown(from, &url);
                let want = if t.extension().is_some_and(|e| e == "md") {
                    MdTarget::Note(t.clone())
                } else {
                    MdTarget::File(t.clone())
                };
                prop_assert_eq!(m, want, "from {:?} url {:?}", from, url);
            }
        }
    }
}

#[test]
fn resolves_a_big_catalog_quickly() {
    let files: Vec<PathBuf> = (0..5000)
        .map(|i| PathBuf::from(format!("f{}/Note {i}.md", i % 50)))
        .collect();
    let c = Catalog::new(files);
    let start = std::time::Instant::now();
    for i in 0..5000 * 5 {
        assert!(
            c.resolve_wiki(Path::new("f1/x.md"), &format!("Note {}", i % 5000))
                .is_some()
        );
    }
    assert!(
        start.elapsed() < std::time::Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
}
