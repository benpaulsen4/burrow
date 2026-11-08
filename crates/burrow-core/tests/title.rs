use burrow_core::title::*;

#[test]
fn first_line_becomes_the_title() {
    assert_eq!(derive_title("Groceries for Saturday\n- Oat milk"), "Groceries for Saturday");
}

#[test]
fn skips_blank_lines_and_front_matter() {
    assert_eq!(derive_title("---\ntags: [x]\n---\n\n\nReal title\nbody"), "Real title");
    assert_eq!(derive_title("\n\n  \nHello"), "Hello");
}

#[test]
fn strips_markdown_syntax() {
    assert_eq!(derive_title("## **Home** _server_ `setup`"), "Home server setup");
    assert_eq!(derive_title("- [ ] Buy [oat milk](https://x.y)"), "Buy oat milk");
    assert_eq!(derive_title("> [!tip] Use [[Passwords|a passphrase]]"), "Use a passphrase");
    assert_eq!(derive_title("1. ![photo](a.png) of the rack"), "photo of the rack");
    assert_eq!(derive_title("[[Network notes]] review"), "Network notes review");
}

#[test]
fn replaces_forbidden_characters_and_collapses_space() {
    assert_eq!(derive_title("Q3: plan / budget?  \"draft\""), "Q3 plan budget draft");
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
    assert_eq!(unique_name("Untitled", |n| taken.contains(&n)), "Untitled 3");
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
        assert_eq!(validate_title(&format!("a{c}b")), Err(TitleError::InvalidChar(c)));
    }
    assert_eq!(validate_title("Trailing."), Err(TitleError::TrailingDotOrSpace));
    assert_eq!(derive_title("Issue #12 [draft]."), "Issue 12 draft");
}
