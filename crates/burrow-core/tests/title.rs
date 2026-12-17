use burrow_core::title::*;

#[test]
fn first_line_becomes_the_title() {
    assert_eq!(
        derive_title("Groceries for Saturday\n- Oat milk"),
        "Groceries for Saturday"
    );
}

#[test]
fn skips_blank_lines_and_front_matter() {
    assert_eq!(
        derive_title("---\ntags: [x]\n---\n\n\nReal title\nbody"),
        "Real title"
    );
    assert_eq!(derive_title("\n\n  \nHello"), "Hello");
}

#[test]
fn strips_markdown_syntax() {
    assert_eq!(
        derive_title("## **Home** _server_ `setup`"),
        "Home server setup"
    );
    assert_eq!(
        derive_title("- [ ] Buy [oat milk](https://x.y)"),
        "Buy oat milk"
    );
    assert_eq!(
        derive_title("> [!tip] Use [[Passwords|a passphrase]]"),
        "Use a passphrase"
    );
    assert_eq!(
        derive_title("1. ![photo](a.png) of the rack"),
        "photo of the rack"
    );
    assert_eq!(
        derive_title("[[Network notes]] review"),
        "Network notes review"
    );
}

#[test]
fn replaces_forbidden_characters_and_collapses_space() {
    assert_eq!(
        derive_title("Q3: plan / budget?  \"draft\""),
        "Q3 plan budget draft"
    );
}

#[test]
fn drops_leading_dots() {
    assert_eq!(derive_title("...and then"), "and then");
}

#[test]
fn truncates_at_a_word_boundary() {
    let long = "word ".repeat(30);
    let t = derive_title(&long);
    assert!(t.chars().count() <= MAX_TITLE_CHARS);
    assert!(t.ends_with("word"));
}

#[test]
fn empty_body_is_untitled() {
    assert_eq!(derive_title(""), UNTITLED);
    assert_eq!(derive_title("---\na: b\n---\n"), UNTITLED);
    assert_eq!(derive_title("**`**`"), UNTITLED);
}

#[test]
fn unique_name_appends_numbers() {
    let taken = ["Untitled", "Untitled 2"];
    assert_eq!(
        unique_name("Untitled", |n| taken.contains(&n)),
        "Untitled 3"
    );
    assert_eq!(unique_name("Fresh", |n| taken.contains(&n)), "Fresh");
}

#[test]
fn validate_rejects_bad_titles() {
    assert_eq!(validate_title("  "), Err(TitleError::Empty));
    assert_eq!(validate_title("a/b"), Err(TitleError::InvalidChar('/')));
    assert_eq!(validate_title(".hidden"), Err(TitleError::LeadingDot));
    assert_eq!(validate_title("Home server setup"), Ok(()));
}

#[test]
fn wikilink_characters_are_not_allowed_in_titles() {
    for c in ['#', '^', '[', ']', '|'] {
        assert_eq!(
            validate_title(&format!("a{c}b")),
            Err(TitleError::InvalidChar(c))
        );
    }
    assert_eq!(
        validate_title("Trailing."),
        Err(TitleError::TrailingDotOrSpace)
    );
    assert_eq!(derive_title("Issue #12 [draft]."), "Issue 12 draft");
}

// --- Front matter, line endings and truncation edge cases ------------------

#[test]
fn unclosed_front_matter_fence_is_a_plain_line() {
    // No closing fence: the parser treats the first `---` as an ordinary line
    // (a thematic break), which yields no text, so the next line is the title.
    assert_eq!(derive_title("---\nHello"), "Hello");
    assert_eq!(derive_title("- - -\nHello"), "Hello");
}

#[test]
fn bom_before_front_matter_is_still_front_matter() {
    assert_eq!(derive_title("\u{feff}---\na: b\n---\nTitle"), "Title");
}

#[test]
fn bom_is_not_part_of_the_title() {
    assert_eq!(derive_title("\u{feff}Title"), "Title");
}

#[test]
fn lone_cr_and_paragraph_separator_end_the_first_line() {
    assert_eq!(derive_title("Title\rbody"), "Title");
    assert_eq!(derive_title("Title\u{2029}body"), "Title");
}

#[test]
fn crlf_front_matter_and_lines() {
    assert_eq!(derive_title("---\r\na: b\r\n---\r\nTitle\r\n"), "Title");
}

#[test]
fn fence_with_trailing_space_is_not_front_matter() {
    // Matches the parser: "--- " is not a fence, so "a: b" is the first text
    // line (its colon is a forbidden title character, so it becomes a space).
    assert_eq!(derive_title("--- \na: b\n--- \nX"), "a b");
}

#[test]
fn trailing_dot_after_truncation_is_trimmed() {
    // The 80-character cut ends in a period; the title must not.
    let long = format!("{}. tail words here", "a".repeat(79));
    let t = derive_title(&long);
    assert!(t.chars().count() <= MAX_TITLE_CHARS);
    assert!(!t.ends_with('.'));
    assert_eq!(t, "a".repeat(79));
}

#[test]
fn truncation_keeps_exactly_eighty_and_breaks_at_a_space_before_81() {
    let eighty = "a".repeat(80);
    assert_eq!(derive_title(&eighty), eighty);
    // 81st character is a space: the 80-char cut is already a word boundary.
    assert_eq!(derive_title(&format!("{eighty} b")), eighty);
    // A space inside the cut but the 81st char is also a space: keep all 80.
    let spaced = format!("{} {}", "x".repeat(40), "y".repeat(39));
    assert_eq!(derive_title(&format!("{spaced} z")), spaced);
    // 81 characters with no space: hard cut at 80.
    assert_eq!(derive_title(&"a".repeat(81)), eighty);
}

#[test]
fn leading_dots_are_trimmed_until_stable() {
    assert_eq!(derive_title(". .x"), "x");
}

#[test]
fn emphasis_strips_only_real_delimiters() {
    assert_eq!(derive_title("snake_case_name"), "snake_case_name");
    assert_eq!(derive_title("a=b"), "a=b");
    assert_eq!(derive_title("==hi=="), "hi");
    assert_eq!(derive_title("~~x~~"), "x");
    assert_eq!(derive_title("_em_"), "em");
}

#[test]
fn validate_checks_byte_length_and_trailing_space() {
    let too_long = "é".repeat(126); // 252 bytes
    assert_eq!(validate_title(&too_long), Err(TitleError::TooLong));
    assert_eq!(validate_title(&"é".repeat(125)), Ok(())); // 250 bytes
    assert_eq!(
        validate_title("Title "),
        Err(TitleError::TrailingDotOrSpace)
    );
}

#[test]
fn derived_titles_are_capped_in_bytes_too() {
    let emoji = "😀".repeat(80);
    let t = derive_title(&emoji);
    assert!(t.len() <= MAX_DERIVED_TITLE_BYTES, "{} bytes", t.len());
    assert_eq!(t.chars().count(), 60);
    assert_eq!(validate_title(&t), Ok(()));

    let cjk = "日本語のとても長いタイトルです".repeat(10);
    let t = derive_title(&cjk);
    assert!(t.len() <= MAX_DERIVED_TITLE_BYTES);
    assert!(t.chars().count() <= MAX_TITLE_CHARS);
    assert_eq!(validate_title(&t), Ok(()));

    // Word boundary preferred when cutting for bytes.
    let words = "ééééé ".repeat(40);
    let t = derive_title(&words);
    assert!(t.len() <= MAX_DERIVED_TITLE_BYTES);
    assert!(t.ends_with("ééééé"));
}

proptest::proptest! {
    #[test]
    fn derived_titles_always_validate(s in "(\\PC|[ -~\\n]|😀|日本|\\[\\[|\\]\\]|\\.|#| ){0,200}") {
        proptest::prop_assert_eq!(validate_title(&derive_title(&s)), Ok(()));
    }

    #[test]
    fn derived_titles_from_any_string_validate(s in proptest::prelude::any::<String>()) {
        proptest::prop_assert_eq!(validate_title(&derive_title(&s)), Ok(()));
    }
}

// --- Graphemes, sibling names and renames ----------------------------------

#[test]
fn lone_setext_underline_never_titles_a_note() {
    assert_eq!(derive_title("===\nHello"), "Hello");
    assert_eq!(derive_title("  =  \nHello"), "Hello");
    assert_eq!(derive_title("==="), UNTITLED);
    // Real highlight markup still works.
    assert_eq!(derive_title("==hi=="), "hi");
}

#[test]
fn truncation_never_splits_a_grapheme() {
    // 79 letters then a family emoji (7 chars, one grapheme): the 80-char cut
    // would land inside it.
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
    let t = derive_title(&format!("{}{family}", "a".repeat(79)));
    assert_eq!(t, "a".repeat(79));
    // A combining accent stays with its base.
    let t = derive_title(&format!("{}e\u{301}x", "a".repeat(79)));
    assert_eq!(t, "a".repeat(79));
    // Flags (two regional indicators) stay whole.
    let flags = "\u{1F1E9}\u{1F1EA}".repeat(50);
    let t = derive_title(&flags);
    assert_eq!(t.chars().count() % 2, 0);
    assert!(t.chars().count() <= MAX_TITLE_CHARS);
    // The byte cap also respects graphemes.
    let t = derive_title(&family.repeat(30));
    assert!(t.len() <= MAX_DERIVED_TITLE_BYTES);
    assert_eq!(t.chars().count() % 7, 0);
}

#[test]
fn file_name_adds_the_extension() {
    assert_eq!(file_name("Groceries"), "Groceries.md");
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[test]
fn auto_title_is_unique_among_siblings() {
    let sib = s(&["Untitled", "untitled 2", "Plan"]);
    assert_eq!(auto_title("", &sib), "Untitled 3");
    assert_eq!(auto_title("Plan\nbody", &sib), "Plan 2");
    assert_eq!(auto_title("Fresh", &sib), "Fresh");
}

#[test]
fn auto_title_is_idempotent_and_ignores_itself() {
    // `siblings` never includes the note itself.
    let sib = s(&["Plan", "Other"]);
    // Already named correctly: keeps its own name.
    assert_eq!(auto_title("Plan 2\nbody", &sib), "Plan 2");
    // Feeding the result back in changes nothing.
    let first = auto_title("Plan\nbody", &sib);
    assert_eq!(first, "Plan 2");
    assert_eq!(auto_title("Plan\nbody", &sib), first);
    // A case-only change of its own name is fine.
    let sib = s(&["Other"]);
    assert_eq!(auto_title("plan\nbody", &sib), "plan");
}

#[test]
fn auto_title_avoids_a_case_variant_sibling() {
    // "Plan" and "plan" can be two notes on a case-sensitive filesystem.
    let sib = s(&["plan"]);
    assert_eq!(auto_title("Plan\nbody", &sib), "Plan 2");
}

#[test]
fn check_rename_validates_then_checks_siblings() {
    let sib = s(&["Plan", "Other"]);
    assert_eq!(check_rename("Fresh", &sib), Ok(()));
    assert_eq!(
        check_rename("a/b", &sib),
        Err(RenameError::Invalid(TitleError::InvalidChar('/')))
    );
    assert_eq!(
        check_rename("", &sib),
        Err(RenameError::Invalid(TitleError::Empty))
    );
    assert_eq!(check_rename("other", &sib), Err(RenameError::Taken));
    assert_eq!(check_rename("OTHER", &sib), Err(RenameError::Taken));
}

#[test]
fn check_rename_allows_a_case_only_rename_of_itself() {
    let sib = s(&["Other"]);
    assert_eq!(check_rename("plan", &sib), Ok(()));
    assert_eq!(check_rename("Plan", &sib), Ok(()));
}

#[test]
fn check_rename_refuses_a_case_variant_sibling() {
    // Another note "plan" exists next to "Plan": renaming over it would
    // overwrite it.
    let sib = s(&["plan"]);
    assert_eq!(check_rename("plan", &sib), Err(RenameError::Taken));
}

#[test]
fn forbidden_chars_are_refused_as_you_type() {
    for c in [
        '/', '\\', ':', '*', '?', '"', '<', '>', '|', '#', '^', '[', ']', '\n', '\u{7}',
    ] {
        assert!(is_forbidden_char(c), "{c:?}");
    }
    for c in ['a', ' ', '.', 'é', '日', '-', '_'] {
        assert!(!is_forbidden_char(c), "{c:?}");
    }
}

#[test]
fn empty_notes_are_whitespace_only_without_front_matter() {
    assert!(is_empty_note(""));
    assert!(is_empty_note(" \n\t\r\n"));
    assert!(is_empty_note("\u{feff}\n"));
    assert!(!is_empty_note("x"));
    assert!(!is_empty_note("---\na: b\n---\n"));
    assert!(!is_empty_note("---\na: b\n---"));
}

/// Titles read a list or task marker as the editor does (`edit::prefix`).
#[test]
fn a_title_reads_list_markers_as_the_editor_does() {
    // Over ten digits is text, not a marker.
    assert_eq!(derive_title("1234567890. x"), "1234567890. x");
    // A lone marker has no text: the next line titles the note.
    assert_eq!(derive_title("-\nReal"), "Real");
    assert_eq!(derive_title("1.\nReal"), "Real");
    assert_eq!(derive_title("- [ ]\nReal"), "Real");
    // A tab after the marker, and a bare box that is text.
    assert_eq!(derive_title("-\tx"), "x");
    assert_eq!(derive_title("[ ] x"), "x");
    // A quote around a task marker.
    assert_eq!(derive_title("> - [ ] x"), "x");
}

// The one name comparison: NFC, then lowercase.
//
// | pair                         | ASCII | lowercase | NFC + lowercase |
// |------------------------------|-------|-----------|-----------------|
// | `ß` / `SS`                   | no    | no        | no              |
// | `İ` / `i`                    | no    | no        | no              |
// | `é` composed / decomposed    | no    | no        | YES             |
// | `Straße` / `STRAßE`          | no    | yes       | yes             |
// | `ΑΣ` / `ασ` (final sigma)    | no    | no        | YES             |

#[test]
fn names_clash_ignores_case() {
    assert!(names_clash("Straße", "STRAßE"));
    assert!(names_clash("Note", "nOTE"));
    assert!(!names_clash("Note", "Notes"));
}

#[test]
fn names_clash_treats_composed_and_decomposed_accents_as_one() {
    assert!(names_clash("caf\u{e9}", "cafe\u{301}"));
}

#[test]
fn names_clash_final_sigma_is_one_name() {
    assert!(names_clash("ΑΣ", "ασ"));
}

#[test]
fn names_clash_keeps_sharp_s_and_dotted_i_distinct() {
    assert!(!names_clash("ß", "SS"));
    assert!(!names_clash("Straße", "STRASSE"));
    assert!(!names_clash("İ", "i"));
}

#[test]
fn fold_is_nfc_then_lowercase() {
    assert_eq!(fold("Cafe\u{301}"), "caf\u{e9}");
}

#[test]
fn is_taken_checks_a_set() {
    let names = vec!["Alpha".to_string(), "Beta".to_string()];
    assert!(is_taken("alpha", &names));
    assert!(is_taken("BETA", names.iter().map(String::as_str)));
    assert!(!is_taken("Gamma", &names));
    assert!(!is_taken("x", Vec::<String>::new()));
}

#[test]
fn rename_to_a_decomposed_twin_is_taken() {
    let sibs = vec!["caf\u{e9}".to_string()];
    assert_eq!(check_rename("cafe\u{301}", &sibs), Err(RenameError::Taken));
}

#[test]
fn of_path_is_the_file_stem() {
    use std::path::Path;
    assert_eq!(of_path(Path::new("a/b/Note.md")), "Note");
    assert_eq!(of_path(Path::new("Note.v2.md")), "Note.v2");
    assert_eq!(of_path(Path::new("")), "");
}

#[test]
fn of_path_drops_only_the_last_extension_in_any_case() {
    use std::path::Path;
    assert_eq!(
        of_path(Path::new("Homelab/Home server setup.md")),
        "Home server setup"
    );
    assert_eq!(of_path(Path::new("v1.2 plan.MD")), "v1.2 plan");
    assert_eq!(of_path(Path::new("Sub/My note.md")), "My note");
}
