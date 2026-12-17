use super::*;
use crate::frontmatter::ReadOnly;

fn block(text: &str) -> Block {
    match parse(text) {
        Parsed::Block(b) => b,
        other => panic!("expected a block in {text:?}, got {other:?}"),
    }
}

fn index(b: &Block, key: &str) -> usize {
    b.props.iter().position(|p| p.key == key).unwrap()
}

fn text(s: &str) -> NewValue {
    NewValue::Text(s.into())
}

fn list(items: &[&str]) -> NewValue {
    NewValue::List(items.iter().map(|s| s.to_string()).collect())
}

/// `before` with `key` set to `value` is exactly `after`.
#[track_caller]
fn set(before: &str, key: &str, value: &NewValue, after: &str) {
    let b = block(before);
    let splice = set_value(before, &b, index(&b, key), value)
        .unwrap()
        .unwrap_or_else(|| panic!("no edit for {before:?}"));
    assert_eq!(apply(before, &splice), after);
}

#[track_caller]
fn no_edit(before: &str, key: &str, value: &NewValue) {
    let b = block(before);
    assert_eq!(set_value(before, &b, index(&b, key), value), Ok(None));
}

#[track_caller]
fn refused(before: &str, key: &str, value: &NewValue, why: EditError) {
    let b = block(before);
    assert_eq!(set_value(before, &b, index(&b, key), value), Err(why));
}

#[track_caller]
fn renamed(before: &str, key: &str, new_key: &str, after: &str) {
    let b = block(before);
    let splice = rename_key(before, &b, index(&b, key), new_key)
        .unwrap()
        .unwrap();
    assert_eq!(apply(before, &splice), after);
}

#[track_caller]
fn removed(before: &str, key: &str, after: &str) {
    let b = block(before);
    let splice = remove(before, &b, index(&b, key)).unwrap();
    assert_eq!(apply(before, &splice), after);
}

#[track_caller]
fn added(before: &str, key: &str, value: &NewValue, after: &str) {
    let splice = add(before, &parse(before), key, value).unwrap();
    assert_eq!(apply(before, &splice), after);
}

// The model's item spans.

#[test]
fn item_spans_cover_each_scalar_with_its_quotes() {
    let t = "---\nk: ['a', \"b\", c]\nl:\n  - 'x y'\n  - é\n---\n";
    let b = block(t);
    let of = |p: &Prop| -> Vec<String> {
        p.item_spans
            .iter()
            .map(|s| t[s.clone()].to_string())
            .collect()
    };
    assert_eq!(of(&b.props[0]), ["'a'", "\"b\"", "c"]);
    assert_eq!(of(&b.props[1]), ["'x y'", "é"]);
}

#[test]
fn item_spans_are_empty_unless_the_list_is_editable() {
    for yaml in [
        "k: 1\n",
        "k: [a, {b: 1}]\n",
        "k:\n  - a\n  # c\n  - b\n",
        "k: [a]\nk: [b]\n",
    ] {
        let t = format!("---\n{yaml}---\n");
        assert!(block(&t).props[0].item_spans.is_empty(), "{yaml:?}");
    }
}

// Scalars.

#[test]
fn scalars_that_must_be_quoted() {
    for (value, written) in [
        ("true", r#""true""#),
        ("False", r#""False""#),
        ("12", r#""12""#),
        ("1.5", r#""1.5""#),
        ("0x1f", r#""0x1f""#),
        (".inf", r#"".inf""#),
        ("~", r#""~""#),
        ("null", r#""null""#),
        ("", r#""""#),
        (" a", r#"" a""#),
        ("a ", r#""a ""#),
        ("a: b", r#""a: b""#),
        ("a:", r#""a:""#),
        ("a #b", r#""a #b""#),
        ("- a", r#""- a""#),
        ("-", r#""-""#),
        ("? a", r#""? a""#),
        (": a", r#"": a""#),
        ("[a", r#""[a""#),
        ("]a", r#""]a""#),
        ("{a", r#""{a""#),
        ("}a", r#""}a""#),
        (",a", r#"",a""#),
        ("#a", r##""#a""##),
        ("&a", r#""&a""#),
        ("*a", r#""*a""#),
        ("!a", r#""!a""#),
        ("|a", r#""|a""#),
        (">a", r#"">a""#),
        ("'a", r#""'a""#),
        ("\"a", r#""\"a""#),
        ("%a", r#""%a""#),
        ("@a", r#""@a""#),
        ("`a", r#""`a""#),
        ("---", r#""---""#),
        ("--- a", r#""--- a""#),
        ("...", r#""...""#),
        ("a\tb", r#""a\tb""#),
        ("\"a\\b", r#""\"a\\b""#),
        ("\u{7}", r#""\x07""#),
        ("\u{feff}a", r#""\uFEFFa""#),
    ] {
        let before = "---\nk: old\n---\nBody\n";
        let after = format!("---\nk: {written}\n---\nBody\n");
        set(before, "k", &text(value), &after);
    }
}

#[test]
fn scalars_that_stay_plain() {
    for value in [
        "hello world",
        "2026-11-14",
        "2026-11-14T09:30",
        "a:b",
        "a#b",
        "C#",
        "-x",
        "https://example.org/a?b=c",
        "Zoë 日本語",
        "it's",
        "back\\slash",
    ] {
        let before = "---\nk: old\n---\nBody\n";
        let after = format!("---\nk: {value}\n---\nBody\n");
        set(before, "k", &text(value), &after);
    }
}

#[test]
fn bools_and_numbers_are_plain() {
    set(
        "---\nk: a\n---\n",
        "k",
        &NewValue::Bool(true),
        "---\nk: true\n---\n",
    );
    set(
        "---\nk: a\n---\n",
        "k",
        &NewValue::Bool(false),
        "---\nk: false\n---\n",
    );
    for n in ["12", "-1.50", "1e3", "0x1F", ".inf"] {
        let after = format!("---\nk: {n}\n---\n");
        set("---\nk: a\n---\n", "k", &NewValue::Number(n.into()), &after);
    }
}

#[test]
fn only_the_values_bytes_change() {
    set(
        "---\n# above\nk:    old   # note\n# below\nz: 1\n---\nBody\n",
        "k",
        &text("new"),
        "---\n# above\nk:    new   # note\n# below\nz: 1\n---\nBody\n",
    );
    set(
        "---\n\"k\" : 'old'\n---\n",
        "k",
        &text("new"),
        "---\n\"k\" : new\n---\n",
    );
}

#[test]
fn a_value_on_the_line_after_its_key_stays_there() {
    set(
        "---\nk:\n  old\n---\n",
        "k",
        &text("new"),
        "---\nk:\n  new\n---\n",
    );
}

#[test]
fn empty_values_are_just_the_key_and_colon() {
    set(
        "---\nk: old\n---\n",
        "k",
        &NewValue::Empty,
        "---\nk:\n---\n",
    );
    set(
        "---\nk: old # c\n---\n",
        "k",
        &NewValue::Empty,
        "---\nk: # c\n---\n",
    );
    set(
        "---\nk:\n  old\n---\n",
        "k",
        &NewValue::Empty,
        "---\nk:\n---\n",
    );
    set(
        "---\nk: # a\n  # b\n  old # c\n---\n",
        "k",
        &NewValue::Empty,
        "---\nk: # a\n  # b\n  # c\n---\n",
    );
}

#[test]
fn setting_a_value_on_an_empty_key_inserts_one_space() {
    set("---\nk:\n---\n", "k", &text("v"), "---\nk: v\n---\n");
    set(
        "---\nk: # c\n---\n",
        "k",
        &text("v"),
        "---\nk: v # c\n---\n",
    );
    set(
        "---\nk: ~ # c\n---\n",
        "k",
        &text("v"),
        "---\nk: v # c\n---\n",
    );
    set(
        "---\nk: null\n---\n",
        "k",
        &NewValue::Bool(true),
        "---\nk: true\n---\n",
    );
}

#[test]
fn line_endings_and_multi_byte_text_around_a_value() {
    set(
        "---\r\nk: é\r\nz: 1\r\n---\r\n",
        "k",
        &text("日本"),
        "---\r\nk: 日本\r\nz: 1\r\n---\r\n",
    );
    set(
        "---\rk: é\rz: 1\r---\r",
        "k",
        &text("日本"),
        "---\rk: 日本\rz: 1\r---\r",
    );
    set(
        "\u{feff}---\nk: é\n---\n",
        "k",
        &text("a"),
        "\u{feff}---\nk: a\n---\n",
    );
}

// Flow lists.

#[test]
fn flow_lists_keep_their_separators() {
    let abc = list(&["a", "b", "c"]);
    set(
        "---\nk: [a, b]\n---\n",
        "k",
        &abc,
        "---\nk: [a, b, c]\n---\n",
    );
    set("---\nk: [a,b]\n---\n", "k", &abc, "---\nk: [a,b,c]\n---\n");
    set(
        "---\nk: [ a,  b ]\n---\n",
        "k",
        &abc,
        "---\nk: [ a,  b,  c ]\n---\n",
    );
    set(
        "---\nk: [a, b,]\n---\n",
        "k",
        &abc,
        "---\nk: [a, b, c,]\n---\n",
    );
    set(
        "---\nk: [a]\n---\n",
        "k",
        &list(&["a", "b"]),
        "---\nk: [a, b]\n---\n",
    );
    set(
        "---\nk: []\n---\n",
        "k",
        &list(&["a", "b"]),
        "---\nk: [a, b]\n---\n",
    );
}

#[test]
fn flow_lists_remove_and_change_items() {
    let t = "---\nk: [a, b, c] # note\n---\n";
    set(t, "k", &list(&["b", "c"]), "---\nk: [b, c] # note\n---\n");
    set(t, "k", &list(&["a", "c"]), "---\nk: [a, c] # note\n---\n");
    set(t, "k", &list(&["a", "b"]), "---\nk: [a, b] # note\n---\n");
    set(
        t,
        "k",
        &list(&["a", "x", "c"]),
        "---\nk: [a, x, c] # note\n---\n",
    );
    set(t, "k", &list(&[]), "---\nk: # note\n---\n");
}

#[test]
fn flow_lists_quote_flow_indicators_and_keep_quoted_items() {
    set(
        "---\nk: [a]\n---\n",
        "k",
        &list(&["a", "x,y", "[z]", "{w}", "12"]),
        "---\nk: [a, \"x,y\", \"[z]\", \"{w}\", \"12\"]\n---\n",
    );
    set(
        "---\nk: ['a', \"b\"]\n---\n",
        "k",
        &list(&["a", "b", "c"]),
        "---\nk: ['a', \"b\", c]\n---\n",
    );
    set(
        "---\nk: ['a', \"b\"]\n---\n",
        "k",
        &list(&["b", "a"]),
        "---\nk: [\"b\", 'a']\n---\n",
    );
}

#[test]
fn flow_lists_with_other_line_endings() {
    set(
        "---\r\nk: [é, b]\r\n---\r\n",
        "k",
        &list(&["é"]),
        "---\r\nk: [é]\r\n---\r\n",
    );
    set(
        "---\rk: [é, b]\r---\r",
        "k",
        &list(&["é", "ü"]),
        "---\rk: [é, ü]\r---\r",
    );
    set(
        "\u{feff}---\nk: [é]\n---\n",
        "k",
        &list(&["é", "b"]),
        "\u{feff}---\nk: [é, b]\n---\n",
    );
}

// Block lists.

const BLOCK: &str = "---\nk:\n  - a\n  - b\n  - c\nz: 1\n---\nBody\n";

#[test]
fn block_lists_add_an_item_on_a_new_line() {
    set(
        BLOCK,
        "k",
        &list(&["a", "b", "c", "d"]),
        "---\nk:\n  - a\n  - b\n  - c\n  - d\nz: 1\n---\nBody\n",
    );
}

#[test]
fn adding_a_chip_touches_only_the_new_line() {
    let b = block(BLOCK);
    let splice = set_value(BLOCK, &b, 0, &list(&["a", "b", "c", "d"]))
        .unwrap()
        .unwrap();
    assert_eq!(&BLOCK[splice.range.clone()], "");
    assert_eq!(splice.text, "\n  - d");
    assert_eq!(splice.range.start, BLOCK.find("\nz: 1").unwrap());
}

#[test]
fn block_lists_remove_and_change_items() {
    set(
        BLOCK,
        "k",
        &list(&["b", "c"]),
        "---\nk:\n  - b\n  - c\nz: 1\n---\nBody\n",
    );
    set(
        BLOCK,
        "k",
        &list(&["a", "c"]),
        "---\nk:\n  - a\n  - c\nz: 1\n---\nBody\n",
    );
    set(
        BLOCK,
        "k",
        &list(&["a", "b"]),
        "---\nk:\n  - a\n  - b\nz: 1\n---\nBody\n",
    );
    set(
        BLOCK,
        "k",
        &list(&["a", "x", "c"]),
        "---\nk:\n  - a\n  - x\n  - c\nz: 1\n---\nBody\n",
    );
    set(BLOCK, "k", &list(&[]), "---\nk:\nz: 1\n---\nBody\n");
    set(BLOCK, "k", &NewValue::Empty, "---\nk:\nz: 1\n---\nBody\n");
}

#[test]
fn block_lists_keep_odd_indentation_and_dash_spacing() {
    set(
        "---\nk:\n     -   a\n     -   b\n---\n",
        "k",
        &list(&["a", "b", "c"]),
        "---\nk:\n     -   a\n     -   b\n     -   c\n---\n",
    );
    set(
        "---\nk:\n- a\n---\n",
        "k",
        &list(&["a", "b"]),
        "---\nk:\n- a\n- b\n---\n",
    );
}

#[test]
fn block_lists_keep_quoted_items() {
    set(
        "---\nk:\n  - 'a'\n  - \"b\"\n---\n",
        "k",
        &list(&["a", "x", "b"]),
        "---\nk:\n  - 'a'\n  - x\n  - \"b\"\n---\n",
    );
}

#[test]
fn a_comment_on_the_last_items_line_makes_the_list_read_only() {
    let t = "---\nk:\n  - a\n  - b # tail\nz: 1\n---\n";
    let b = block(t);
    assert_eq!(b.props[0].read_only, Some(ReadOnly::CommentInList));
    assert!(b.props[0].item_spans.is_empty());
    refused(t, "k", &list(&["a", "b", "c"]), EditError::NotEditable);
    refused(t, "k", &list(&[]), EditError::NotEditable);
    refused(t, "k", &text("x"), EditError::NotEditable);
    removed(t, "k", "---\nz: 1\n---\n");
}

#[test]
fn block_lists_leave_comments_around_them_in_place() {
    let t = "---\nk: # head\n  # above\n  - a\n  - b\n  # below\nz: 1\n---\n";
    set(
        t,
        "k",
        &list(&["a", "b", "c"]),
        "---\nk: # head\n  # above\n  - a\n  - b\n  - c\n  # below\nz: 1\n---\n",
    );
    set(
        t,
        "k",
        &list(&["a"]),
        "---\nk: # head\n  # above\n  - a\n  # below\nz: 1\n---\n",
    );
    set(
        t,
        "k",
        &list(&[]),
        "---\nk: # head\n  # above\n  # below\nz: 1\n---\n",
    );
}

#[test]
fn trailing_spaces_stay_with_their_item() {
    let t = "---\nk:\n  - a\n  - b   \n---\n";
    set(
        t,
        "k",
        &list(&["a", "b", "c"]),
        "---\nk:\n  - a\n  - b   \n  - c\n---\n",
    );
    set(t, "k", &list(&["a"]), "---\nk:\n  - a\n---\n");
    set(
        t,
        "k",
        &list(&["a", "x"]),
        "---\nk:\n  - a\n  - x   \n---\n",
    );
}

#[test]
fn a_comment_after_a_flow_list_stays_where_it_is() {
    set(
        "---\nk: [a, b] # tail\n---\n",
        "k",
        &list(&["a", "b", "c"]),
        "---\nk: [a, b, c] # tail\n---\n",
    );
}

#[test]
fn block_lists_with_other_line_endings() {
    set(
        "---\r\nk:\r\n  - é\r\n---\r\nB\r\n",
        "k",
        &list(&["é", "ü"]),
        "---\r\nk:\r\n  - é\r\n  - ü\r\n---\r\nB\r\n",
    );
    set(
        "---\rk:\r  - é\r---\r",
        "k",
        &list(&["é", "ü"]),
        "---\rk:\r  - é\r  - ü\r---\r",
    );
    set(
        "\u{feff}---\nk:\n  - é\n  - b\n---\n",
        "k",
        &list(&["b"]),
        "\u{feff}---\nk:\n  - b\n---\n",
    );
}

#[test]
fn a_block_list_becomes_a_scalar_on_the_keys_line() {
    set(
        "---\nk:\n  - a\n  - b\n---\n",
        "k",
        &text("x"),
        "---\nk: x\n---\n",
    );
    set(
        "---\nk: # a\n  # b\n  - c\n---\n",
        "k",
        &text("x"),
        "---\nk: x # a\n  # b\n---\n",
    );
    set(
        "---\nk: [a, b] # c\n---\n",
        "k",
        &text("x"),
        "---\nk: x # c\n---\n",
    );
}

#[test]
fn an_empty_item_takes_a_value_after_its_dash() {
    set(
        "---\nk:\n  -\n  - b\n---\n",
        "k",
        &list(&["x", "b"]),
        "---\nk:\n  - x\n  - b\n---\n",
    );
    set(
        "---\nk:\n  - a\n  -\n---\n",
        "k",
        &list(&["a", "x"]),
        "---\nk:\n  - a\n  - x\n---\n",
    );
    set(
        "---\nk:\n  -\n  - b\n---\n",
        "k",
        &list(&["b"]),
        "---\nk:\n  - b\n---\n",
    );
}

// New lists.

#[test]
fn a_single_text_becomes_a_block_list() {
    set(
        "---\ntags: a, b\n---\n",
        "tags",
        &list(&["a", "b"]),
        "---\ntags:\n  - a\n  - b\n---\n",
    );
    set(
        "---\ntags: a, b # c\nz: 1\n---\n",
        "tags",
        &list(&["a", "b"]),
        "---\ntags: # c\n  - a\n  - b\nz: 1\n---\n",
    );
}

#[test]
fn a_tab_before_a_comment_does_not_survive_on_the_keys_line() {
    set(
        "---\nk: a\t# c\n---\n",
        "k",
        &list(&["x"]),
        "---\nk: # c\n  - x\n---\n",
    );
    set(
        "---\nk: a\t\n---\n",
        "k",
        &list(&["x"]),
        "---\nk:\n  - x\n---\n",
    );
}

#[test]
fn an_empty_value_becomes_a_block_list() {
    set(
        "---\nk:\n---\n",
        "k",
        &list(&["a"]),
        "---\nk:\n  - a\n---\n",
    );
    set(
        "---\nk: # c\n---\n",
        "k",
        &list(&["a"]),
        "---\nk: # c\n  - a\n---\n",
    );
    set(
        "---\nk: ~\n---\n",
        "k",
        &list(&["12"]),
        "---\nk:\n  - \"12\"\n---\n",
    );
}

#[test]
fn a_new_list_is_indented_under_an_indented_key() {
    set(
        "---\n  k: x\n  z: 1\n---\n",
        "k",
        &list(&["a"]),
        "---\n  k:\n    - a\n  z: 1\n---\n",
    );
}

#[test]
fn new_lists_use_the_blocks_line_ending() {
    set(
        "---\r\nk: x\r\n---\r\n",
        "k",
        &list(&["a", "b"]),
        "---\r\nk:\r\n  - a\r\n  - b\r\n---\r\n",
    );
    set(
        "---\rk: x\r---\r",
        "k",
        &list(&["a", "b"]),
        "---\rk:\r  - a\r  - b\r---\r",
    );
}

#[test]
fn a_value_on_the_next_line_becomes_a_list_after_its_comments() {
    set(
        "---\nk: # a\n  # b\n  old # c\n---\n",
        "k",
        &list(&["x"]),
        "---\nk: # a\n  # b\n  # c\n  - x\n---\n",
    );
    set(
        "---\nk:\n  old   \n---\n",
        "k",
        &list(&["x"]),
        "---\nk:\n  - x\n---\n",
    );
}

// No-ops.

#[test]
fn a_value_the_note_already_has_is_no_edit() {
    no_edit("---\nk:\n---\n", "k", &NewValue::Empty);
    no_edit("---\nk: ~\n---\n", "k", &NewValue::Empty);
    no_edit("---\nk:\n---\n", "k", &list(&[]));
    no_edit("---\nk: []\n---\n", "k", &list(&[]));
    no_edit("---\nk: True\n---\n", "k", &NewValue::Bool(true));
    no_edit("---\nk: 1.50\n---\n", "k", &NewValue::Number("1.50".into()));
    no_edit("---\nk: 'x'\n---\n", "k", &text("x"));
    no_edit("---\nk: \"12\"\n---\n", "k", &text("12"));
    no_edit("---\nk: ['a', b]\n---\n", "k", &list(&["a", "b"]));
    no_edit("---\nk:\n  - 'a'\n  - b\n---\n", "k", &list(&["a", "b"]));
}

#[test]
fn a_different_kind_of_the_same_text_is_an_edit() {
    set(
        "---\nk: 12\n---\n",
        "k",
        &text("12"),
        "---\nk: \"12\"\n---\n",
    );
    set(
        "---\nk: \"12\"\n---\n",
        "k",
        &NewValue::Number("12".into()),
        "---\nk: 12\n---\n",
    );
    set("---\nk: []\n---\n", "k", &NewValue::Empty, "---\nk:\n---\n");
}

#[test]
fn setting_a_value_and_setting_it_back_restores_the_bytes() {
    for (original, other, back) in [
        ("---\nk: a # c\nz: 1\n---\nB\n", text("b"), text("a")),
        ("---\nk:\nz: 1\n---\nB\n", text("b"), NewValue::Empty),
        (
            "---\nk: # c\n---\nB\n",
            NewValue::Number("3".into()),
            NewValue::Empty,
        ),
        (
            "---\nk: true\n---\n",
            NewValue::Bool(false),
            NewValue::Bool(true),
        ),
        (
            "---\nk: 2026-11-14\n---\n",
            text("2026-11-15"),
            text("2026-11-14"),
        ),
        ("---\nk: [a, b]\n---\n", list(&["a"]), list(&["a", "b"])),
        (
            "---\nk:\n  - a\n  - b\n---\n",
            list(&["a", "b", "c"]),
            list(&["a", "b"]),
        ),
        (
            "---\r\nk:\r\n  - a\r\n---\r\n",
            list(&["a", "b"]),
            list(&["a"]),
        ),
    ] {
        let b = block(original);
        let changed = apply(
            original,
            &set_value(original, &b, 0, &other).unwrap().unwrap(),
        );
        let b = block(&changed);
        let restored = apply(
            &changed,
            &set_value(&changed, &b, 0, &back).unwrap().unwrap(),
        );
        assert_eq!(restored, original);
    }
}

// Renames.

#[test]
fn a_rename_changes_only_the_key() {
    renamed(
        "---\na: 1 # c\nb: 2\n---\n",
        "a",
        "z",
        "---\nz: 1 # c\nb: 2\n---\n",
    );
    renamed("---\na  :   1\n---\n", "a", "z", "---\nz  :   1\n---\n");
    renamed("---\n\"a\": 1\n---\n", "a", "z", "---\nz: 1\n---\n");
    renamed(
        "---\n  a: 1\n---\n",
        "a",
        "due date",
        "---\n  due date: 1\n---\n",
    );
    renamed("---\r\na: 1\r\n---\r\n", "a", "é", "---\r\né: 1\r\n---\r\n");
}

#[test]
fn a_rename_quotes_a_key_that_needs_it() {
    for (key, written) in [
        ("true", r#""true""#),
        ("12", r#""12""#),
        ("~", r#""~""#),
        ("a: b", r#""a: b""#),
        ("a #b", r#""a #b""#),
        (" a", r#"" a""#),
        ("#a", r##""#a""##),
        ("---", r#""---""#),
        ("[a]", r#""[a]""#),
    ] {
        let after = format!("---\n{written}: 1\n---\n");
        renamed("---\na: 1\n---\n", "a", key, &after);
    }
}

#[test]
fn a_rename_to_the_same_key_is_no_edit() {
    let t = "---\n'a': 1\n---\n";
    assert_eq!(rename_key(t, &block(t), 0, "a"), Ok(None));
}

#[test]
fn a_rename_refuses_a_taken_or_unusable_key() {
    let t = "---\na: 1\nb: 2\n---\n";
    let b = block(t);
    assert_eq!(rename_key(t, &b, 0, "b"), Err(EditError::KeyTaken));
    for key in ["", "   ", "a\nb", "a\rb", "a\u{2029}b"] {
        assert_eq!(
            rename_key(t, &b, 0, key),
            Err(EditError::BadInput),
            "{key:?}"
        );
    }
}

#[test]
fn a_rename_is_exact_about_case() {
    renamed("---\na: 1\nb: 2\n---\n", "a", "B", "---\nB: 1\nb: 2\n---\n");
}

// Removing.

#[test]
fn removing_takes_the_whole_entry() {
    let t = "---\na: 1\n# keep\nb:\n  - x\n  - y\nc: 3 # gone\n---\nBody\n";
    removed(
        t,
        "a",
        "---\n# keep\nb:\n  - x\n  - y\nc: 3 # gone\n---\nBody\n",
    );
    removed(t, "b", "---\na: 1\n# keep\nc: 3 # gone\n---\nBody\n");
    removed(t, "c", "---\na: 1\n# keep\nb:\n  - x\n  - y\n---\nBody\n");
}

#[test]
fn removing_the_only_property_removes_the_block() {
    removed("---\na: 1\n---\nBody\n", "a", "Body\n");
    removed("---\na: 1 # with it\n---\nBody\n", "a", "Body\n");
    removed("---\n\na: 1\n\n---\nBody\n", "a", "Body\n");
    removed("---\r\na: 1\r\n---\r\nBody\r\n", "a", "Body\r\n");
    removed("---\ra: 1\r---\rBody\r", "a", "Body\r");
    removed("\u{feff}---\na: 1\n---\nBody\n", "a", "\u{feff}Body\n");
    removed("---\na: 1\n---", "a", "");
}

#[test]
fn removing_the_only_property_keeps_a_block_with_comments() {
    removed(
        "---\n# keep\na: 1\n---\nBody\n",
        "a",
        "---\n# keep\n---\nBody\n",
    );
    removed(
        "---\na: 1\n# keep\n---\nBody\n",
        "a",
        "---\n# keep\n---\nBody\n",
    );
}

#[test]
fn removing_works_on_read_only_rows() {
    removed("---\na:\n  b: 1\nz: 2\n---\n", "a", "---\nz: 2\n---\n");
    removed(
        "---\na: |\n  one\n  two\nz: 2\n---\n",
        "a",
        "---\nz: 2\n---\n",
    );
    removed(
        "---\na: 1\na: 2\nz: 3\n---\n",
        "z",
        "---\na: 1\na: 2\n---\n",
    );
}

#[test]
fn removing_a_block_that_would_expose_another_is_unsafe() {
    let t = "---\na: 1\n---\n---\nb: 2\n---\nBody\n";
    assert_eq!(remove(t, &block(t), 0), Err(EditError::Unsafe));
}

// Adding.

#[test]
fn adding_the_first_property_inserts_a_block() {
    added("# Title\n", "k", &text("v"), "---\nk: v\n---\n# Title\n");
    added("", "k", &text("v"), "---\nk: v\n---\n");
    added(
        "no line end",
        "k",
        &NewValue::Empty,
        "---\nk:\n---\nno line end",
    );
    added(
        "# T\r\nb\r\n",
        "k",
        &NewValue::Empty,
        "---\r\nk:\r\n---\r\n# T\r\nb\r\n",
    );
    added("# T\rb\r", "k", &NewValue::Empty, "---\rk:\r---\r# T\rb\r");
    added(
        "\u{feff}# T\n",
        "k",
        &text("v"),
        "\u{feff}---\nk: v\n---\n# T\n",
    );
    added(
        "---\n---\nBody\n",
        "k",
        &text("v"),
        "---\nk: v\n---\n---\n---\nBody\n",
    );
}

#[test]
fn adding_goes_last_in_the_block() {
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &NewValue::Empty,
        "---\na: 1\nk:\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &text("true"),
        "---\na: 1\nk: \"true\"\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &NewValue::Bool(false),
        "---\na: 1\nk: false\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &NewValue::Number("3".into()),
        "---\na: 1\nk: 3\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &list(&["x", "y"]),
        "---\na: 1\nk:\n  - x\n  - y\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "k",
        &list(&[]),
        "---\na: 1\nk:\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "due date",
        &NewValue::Empty,
        "---\na: 1\ndue date:\n---\nB\n",
    );
    added(
        "---\na: 1\n---\nB\n",
        "12",
        &NewValue::Empty,
        "---\na: 1\n\"12\":\n---\nB\n",
    );
}

#[test]
fn adding_to_an_empty_block() {
    added("---\n\n---\nB\n", "k", &text("v"), "---\n\nk: v\n---\nB\n");
    added(
        "---\n# c\n---\nB\n",
        "k",
        &text("v"),
        "---\n# c\nk: v\n---\nB\n",
    );
}

#[test]
fn adding_copies_the_maps_indentation() {
    added(
        "---\n  a: 1\n---\n",
        "k",
        &text("v"),
        "---\n  a: 1\n  k: v\n---\n",
    );
    added(
        "---\n  a: 1\n---\n",
        "k",
        &list(&["x"]),
        "---\n  a: 1\n  k:\n    - x\n---\n",
    );
}

#[test]
fn adding_goes_after_trailing_comments() {
    added(
        "---\na: 1\n# end\n\n---\n",
        "k",
        &text("v"),
        "---\na: 1\n# end\n\nk: v\n---\n",
    );
}

#[test]
fn adding_uses_the_blocks_line_ending() {
    added(
        "---\r\na: 1\r\n---\r\nB\r\n",
        "k",
        &text("v"),
        "---\r\na: 1\r\nk: v\r\n---\r\nB\r\n",
    );
    added(
        "---\ra: 1\r---\rB\r",
        "k",
        &list(&["x"]),
        "---\ra: 1\rk:\r  - x\r---\rB\r",
    );
    added(
        "\u{feff}---\na: 1\n---\n",
        "é",
        &text("ü"),
        "\u{feff}---\na: 1\né: ü\n---\n",
    );
}

#[test]
fn adding_refuses_a_taken_or_unusable_key() {
    let t = "---\na: 1\n---\n";
    let parsed = parse(t);
    assert_eq!(
        add(t, &parsed, "a", &NewValue::Empty),
        Err(EditError::KeyTaken)
    );
    for key in ["", "  ", "a\nb"] {
        assert_eq!(
            add(t, &parsed, key, &NewValue::Empty),
            Err(EditError::BadInput),
            "{key:?}"
        );
    }
    assert_eq!(
        add(t, &parsed, "k", &text("a\nb")),
        Err(EditError::BadInput)
    );
}

#[test]
fn adding_a_key_given_twice_is_taken() {
    let t = "---\na: 1\na: 2\n---\n";
    assert_eq!(
        add(t, &parse(t), "a", &NewValue::Empty),
        Err(EditError::KeyTaken)
    );
}

// Refusals.

#[test]
fn read_only_values_are_refused() {
    for (yaml, why) in [
        ("k:\n  a: 1\n", ReadOnly::Nested),
        ("k: |\n  a\n", ReadOnly::MultiLine),
        ("k: &x 1\n", ReadOnly::AnchorOrAlias),
        ("k: 1\nk: 2\n", ReadOnly::DuplicateKey),
        ("? k\n: 1\n", ReadOnly::ComplexKey),
        ("k:\n  - a\n  # c\n  - b\n", ReadOnly::CommentInList),
    ] {
        let t = format!("---\n{yaml}---\n");
        let b = block(&t);
        assert_eq!(b.props[0].read_only, Some(why));
        assert_eq!(
            set_value(&t, &b, 0, &text("x")),
            Err(EditError::NotEditable),
            "{yaml:?}"
        );
    }
}

#[test]
fn a_read_only_value_keeps_its_bytes_when_its_key_is_renamed() {
    renamed(
        "---\nk:\n  a: 1\nz: 2\n---\n",
        "k",
        "n",
        "---\nn:\n  a: 1\nz: 2\n---\n",
    );
    renamed(
        "---\nk: |\n  a\n  b\n---\n",
        "k",
        "n",
        "---\nn: |\n  a\n  b\n---\n",
    );
    renamed("---\nk: &x 1\n---\n", "k", "n", "---\nn: &x 1\n---\n");
    renamed(
        "---\nk:\n  - a\n  # c\n  - b\n---\n",
        "k",
        "n",
        "---\nn:\n  - a\n  # c\n  - b\n---\n",
    );
}

#[test]
fn renaming_a_key_leaves_what_depends_on_its_anchor_alone() {
    renamed(
        "---\nk: &x 1\nz: *x\n---\n",
        "k",
        "n",
        "---\nn: &x 1\nz: *x\n---\n",
    );
    renamed(
        "---\nb: &b\n  x: 1\nm:\n  <<: *b\n---\n",
        "b",
        "base",
        "---\nbase: &b\n  x: 1\nm:\n  <<: *b\n---\n",
    );
    renamed(
        "---\nb: &b\n  x: 1\nm:\n  <<: *b\n---\n",
        "m",
        "merged",
        "---\nb: &b\n  x: 1\nmerged:\n  <<: *b\n---\n",
    );
}

#[test]
fn the_merge_key_is_not_a_name() {
    for t in ["---\nm: {x: 1}\nx: 2\n---\n", "---\na: 1\n---\n"] {
        let b = block(t);
        assert_eq!(
            rename_key(t, &b, 0, "<<"),
            Err(EditError::BadInput),
            "{t:?}"
        );
        assert_eq!(
            add(t, &parse(t), "<<", &NewValue::Empty),
            Err(EditError::BadInput),
            "{t:?}"
        );
    }
}

#[test]
fn a_key_given_twice_or_a_complex_key_is_not_renamed() {
    for yaml in ["k: 1\nk: 2\n", "? k\n: 1\n"] {
        let t = format!("---\n{yaml}---\n");
        assert_eq!(
            rename_key(&t, &block(&t), 0, "z"),
            Err(EditError::NotEditable),
            "{yaml:?}"
        );
    }
}

#[test]
fn invalid_front_matter_is_refused() {
    for t in [
        "---\na: [\n---\nB\n",
        "---\n- a\n---\nB\n",
        "---\n{a: 1}\n---\nB\n",
    ] {
        let parsed = parse(t);
        assert!(matches!(parsed, Parsed::Invalid { .. }), "{t:?}");
        assert_eq!(
            add(t, &parsed, "k", &NewValue::Empty),
            Err(EditError::NotEditable)
        );
    }
}

#[test]
fn a_block_from_older_text_is_refused() {
    let old = "---\na: 1\n---\n";
    let new = "---\na: 2\n---\n";
    let b = block(old);
    assert_eq!(
        set_value(new, &b, 0, &text("x")),
        Err(EditError::NotEditable)
    );
    assert_eq!(rename_key(new, &b, 0, "x"), Err(EditError::NotEditable));
    assert_eq!(remove(new, &b, 0), Err(EditError::NotEditable));
    assert_eq!(
        add(new, &Parsed::Block(b), "k", &NewValue::Empty),
        Err(EditError::NotEditable)
    );
}

#[test]
fn an_index_past_the_end_is_refused() {
    let t = "---\na: 1\n---\n";
    let b = block(t);
    assert_eq!(set_value(t, &b, 1, &text("x")), Err(EditError::NotEditable));
    assert_eq!(rename_key(t, &b, 1, "x"), Err(EditError::NotEditable));
    assert_eq!(remove(t, &b, 1), Err(EditError::NotEditable));
}

#[test]
fn unusable_values_are_refused() {
    let t = "---\nk: a\n---\n";
    for value in [
        text("a\nb"),
        text("a\rb"),
        text("a\u{85}b"),
        text("a\u{2028}b"),
        text("a\u{2029}b"),
        list(&["ok", "a\nb"]),
        NewValue::Number("twelve".into()),
        NewValue::Number("".into()),
        NewValue::Number("12\n".into()),
    ] {
        refused(t, "k", &value, EditError::BadInput);
    }
}

#[test]
fn a_block_grown_past_the_size_guard_is_unsafe() {
    let t = "---\nk: a\n---\n";
    let huge = "x".repeat(70 * 1024);
    refused(t, "k", &text(&huge), EditError::Unsafe);
    assert_eq!(add(t, &parse(t), "z", &text(&huge)), Err(EditError::Unsafe));
}

#[test]
fn a_key_too_long_for_yaml_is_refused() {
    let t = "---\nk: a\n---\n";
    let long = "x".repeat(2000);
    assert_eq!(rename_key(t, &block(t), 0, &long), Err(EditError::BadInput));
    assert_eq!(
        add(t, &parse(t), &long, &NewValue::Empty),
        Err(EditError::BadInput)
    );
}

// The safety check itself.

const CHECKED: &str = "---\na: 1\nb: 2\n---\nBody\n";

#[track_caller]
fn check(range: Range<usize>, new: &str, expect: Expect) -> Result<(), EditError> {
    let splice = Splice {
        range,
        text: new.into(),
    };
    verify(CHECKED, Some(&block(CHECKED)), &splice, expect)
}

#[test]
fn the_check_passes_an_honest_edit() {
    let want = NewValue::Number("9".into());
    assert_eq!(
        check(
            7..8,
            "9",
            Expect::Value {
                index: 0,
                value: &want
            }
        ),
        Ok(())
    );
}

#[test]
fn the_check_catches_a_changed_neighbour() {
    let want = NewValue::Number("1".into());
    let got = check(
        12..13,
        "9",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_value_that_reads_back_differently() {
    let want = text("9");
    let got = check(
        7..8,
        "9",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_an_invalid_result() {
    let want = text("x");
    let got = check(
        7..8,
        "[",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_changed_note_body() {
    let want = NewValue::Number("1".into());
    let at = CHECKED.find("Body").unwrap();
    let got = check(
        at..at + 4,
        "Bady",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_lost_or_extra_property() {
    let want = NewValue::Number("1".into());
    let got = check(
        9..14,
        "",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
    let got = check(
        9..9,
        "c: 3\n",
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
    assert_eq!(
        check(4..14, "", Expect::Removed { index: 0 }),
        Err(EditError::Unsafe)
    );
}

#[test]
fn the_check_catches_every_property_gone() {
    let t = "---\n# c\na: 1\n---\n";
    let want = text("x");
    let at = t.find("a: 1\n").unwrap();
    let splice = Splice {
        range: at..at + 5,
        text: String::new(),
    };
    let b = block(t);
    let value = Expect::Value {
        index: 0,
        value: &want,
    };
    assert_eq!(verify(t, Some(&b), &splice, value), Err(EditError::Unsafe));
    let key = Expect::Key { index: 0, key: "z" };
    assert_eq!(verify(t, Some(&b), &splice, key), Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_wrong_rename() {
    let got = check(4..5, "z", Expect::Key { index: 0, key: "y" });
    assert_eq!(got, Err(EditError::Unsafe));
    assert_eq!(check(4..5, "y", Expect::Key { index: 0, key: "y" }), Ok(()));
}

#[test]
fn the_check_catches_a_wrong_addition() {
    let want = text("v");
    let at = CHECKED.find("---\nBody").unwrap();
    let good = check(
        at..at,
        "c: v\n",
        Expect::Added {
            key: "c",
            value: &want,
        },
    );
    assert_eq!(good, Ok(()));
    let first = check(
        4..4,
        "c: v\n",
        Expect::Added {
            key: "c",
            value: &want,
        },
    );
    assert_eq!(first, Err(EditError::Unsafe));
    let other = check(
        at..at,
        "c: w\n",
        Expect::Added {
            key: "c",
            value: &want,
        },
    );
    assert_eq!(other, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_block_removal_that_leaves_front_matter() {
    let t = "---\na: 1\n---\n---\nb: 2\n---\n";
    let b = block(t);
    let splice = Splice {
        range: b.span.clone(),
        text: String::new(),
    };
    assert_eq!(
        verify(t, Some(&b), &splice, Expect::BlockRemoved),
        Err(EditError::Unsafe)
    );
}

#[test]
fn the_check_catches_a_first_block_that_swallows_the_note() {
    // Inserted without its closing fence, the new block would end at the
    // note's own `---`.
    let t = "Intro\n---\nmore\n";
    let want = text("v");
    let splice = Splice {
        range: 0..0,
        text: "---\nk: v\n".into(),
    };
    let got = verify(
        t,
        None,
        &splice,
        Expect::Added {
            key: "k",
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

// Removing a key given twice.

#[track_caller]
fn removed_at(before: &str, index: usize, after: &str) {
    let splice = remove(before, &block(before), index).unwrap();
    assert_eq!(apply(before, &splice), after);
}

#[test]
fn either_occurrence_of_a_key_given_twice_can_be_removed() {
    let t = "---\ndup: 1\ndup: 2\n---\nB\n";
    removed_at(t, 0, "---\ndup: 2\n---\nB\n");
    removed_at(t, 1, "---\ndup: 1\n---\nB\n");
    let t = "---\ndup: 1\nx: 2\ndup: 3\n---\n";
    removed_at(t, 0, "---\nx: 2\ndup: 3\n---\n");
    removed_at(t, 2, "---\ndup: 1\nx: 2\n---\n");
}

#[test]
fn removing_a_key_refuses_to_change_a_duplicated_neighbour() {
    // The blank line would join `dup`'s block scalar once `y` is gone.
    let t = "---\ndup: |+\n  lit\ny: 4\n\ndup: 1\n---\n";
    let b = block(t);
    assert_eq!(remove(t, &b, index(&b, "y")), Err(EditError::Unsafe));
}

#[test]
fn any_occurrence_of_a_key_given_three_times_can_be_removed() {
    let t = "---\ndup: 1\ndup: 2\ndup: 3\n---\n";
    removed_at(t, 0, "---\ndup: 2\ndup: 3\n---\n");
    removed_at(t, 1, "---\ndup: 1\ndup: 3\n---\n");
    removed_at(t, 2, "---\ndup: 1\ndup: 2\n---\n");
}

#[test]
fn removing_a_duplicate_still_checks_the_other_keys() {
    let t = "---\ndup: 1\ndup: 2\nz: 3\n---\n";
    let b = block(t);
    let at = t.find("z: 3").unwrap();
    let splice = Splice {
        range: b.props[0].entry_span.clone(),
        text: String::new(),
    };
    assert_eq!(
        verify(t, Some(&b), &splice, Expect::Removed { index: 0 }),
        Ok(())
    );
    let wrong = Splice {
        range: at..at + 5,
        text: String::new(),
    };
    let got = verify(t, Some(&b), &wrong, Expect::Removed { index: 0 });
    assert_eq!(got, Err(EditError::Unsafe));
}

// A stale `Parsed::None`.

#[test]
fn adding_with_a_stale_none_is_refused() {
    for t in ["---\na: 1\n---\nBody\n", "---\na: [\n---\nBody\n"] {
        let got = add(t, &Parsed::None, "k", &NewValue::Empty);
        assert_eq!(got, Err(EditError::NotEditable), "{t:?}");
    }
}

// What a removal does to its neighbours' meaning.

#[test]
fn removing_an_entry_that_would_change_a_block_scalar_is_unsafe() {
    for t in [
        "---\nn: |+\n  lit\ny: 4\n\nz: 1\n---\n",
        "---\nn: |\n  lit\ny: 4\n   \nz: 1\n---\n",
        "---\nn: >\n  lit\ny: 4\n    \nz: 1\n---\n",
    ] {
        let b = block(t);
        assert_eq!(remove(t, &b, 1), Err(EditError::Unsafe), "{t:?}");
    }
}

#[test]
fn removing_an_anchor_that_changes_an_alias_is_unsafe() {
    let t = "---\na: &x 1\nm: &x 2\nb: *x\n---\n";
    assert_eq!(remove(t, &block(t), 1), Err(EditError::Unsafe));
}

#[test]
fn removing_beside_a_block_scalar_that_keeps_its_meaning() {
    removed(
        "---\nn: |\n  lit\ny: 4\nz: 1\n---\n",
        "y",
        "---\nn: |\n  lit\nz: 1\n---\n",
    );
    removed(
        "---\na: &x 1\nm: 2\nb: *x\n---\n",
        "m",
        "---\na: &x 1\nb: *x\n---\n",
    );
}

#[test]
fn edits_beside_read_only_values_are_allowed() {
    set(
        "---\na: &x 1\nb: *x\nn: |\n  lit\ndup: 1\ndup: 2\nk: v\n---\n",
        "k",
        &text("w"),
        "---\na: &x 1\nb: *x\nn: |\n  lit\ndup: 1\ndup: 2\nk: w\n---\n",
    );
    added(
        "---\nn: |+\n  lit\n\ndup: 1\ndup: 2\n---\n",
        "k",
        &text("v"),
        "---\nn: |+\n  lit\n\ndup: 1\ndup: 2\nk: v\n---\n",
    );
}

#[test]
fn the_check_catches_a_changed_read_only_value() {
    let t = "---\nn: |\n  lit\nk: v\n---\n";
    let b = block(t);
    let at = t.find("lit").unwrap();
    let want = text("v");
    let splice = Splice {
        range: at..at + 3,
        text: "off".into(),
    };
    let got = verify(
        t,
        Some(&b),
        &splice,
        Expect::Value {
            index: 1,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

// What each kind of edit may touch.

#[test]
fn the_check_catches_a_lost_comment_between_entries() {
    let t = "---\na: 1\n# keep me\nb: 2\n---\nBody\n";
    let b = block(t);
    let want = NewValue::Number("9".into());
    let at = t.find('1').unwrap();
    let end = t.find("\nb: 2").unwrap();
    let splice = Splice {
        range: at..end,
        text: "9".into(),
    };
    let got = verify(
        t,
        Some(&b),
        &splice,
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_lost_comment_on_the_edited_line() {
    let t = "---\na: 1 # keep\nb: 2\n---\nBody\n";
    let b = block(t);
    let want = NewValue::Number("9".into());
    let at = t.find('1').unwrap();
    let end = t.find("\nb: 2").unwrap();
    let splice = Splice {
        range: at..end,
        text: "9".into(),
    };
    let got = verify(
        t,
        Some(&b),
        &splice,
        Expect::Value {
            index: 0,
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_a_rename_that_loses_a_comment() {
    let t = "---\na: 1 # keep\n---\n";
    let b = block(t);
    let end = t.find("\n---\n").unwrap();
    let splice = Splice {
        range: 4..end,
        text: "z: 1".into(),
    };
    let got = verify(t, Some(&b), &splice, Expect::Key { index: 0, key: "z" });
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_catches_an_addition_that_wipes_comments() {
    let t = "---\n# one\na: 1\n# two\n---\nBody\n";
    let b = block(t);
    let want = text("v");
    let splice = Splice {
        range: b.body.clone(),
        text: "a: 1\nk: v\n".into(),
    };
    let got = verify(
        t,
        Some(&b),
        &splice,
        Expect::Added {
            key: "k",
            value: &want,
        },
    );
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_wants_a_first_property_at_the_start_of_the_note() {
    let t = "# Title\n";
    let want = text("v");
    let at = |range| Splice {
        range,
        text: "---\nk: v\n---\n".into(),
    };
    let expect = Expect::Added {
        key: "k",
        value: &want,
    };
    assert_eq!(verify(t, None, &at(0..0), expect), Ok(()));
    assert_eq!(verify(t, None, &at(0..2), expect), Err(EditError::Unsafe));
    let bom = "\u{feff}# Title\n";
    let start = BOM.len();
    assert_eq!(verify(bom, None, &at(start..start), expect), Ok(()));
    assert_eq!(verify(bom, None, &at(0..0), expect), Err(EditError::Unsafe));
}

#[test]
fn the_check_wants_a_removal_to_be_the_whole_entry() {
    let t = "---\na: 1 # gone\nb: 2\n---\n";
    let b = block(t);
    let short = Splice {
        range: 4..8,
        text: String::new(),
    };
    let got = verify(t, Some(&b), &short, Expect::Removed { index: 0 });
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_keeps_a_block_that_still_holds_comments() {
    let t = "---\n# keep\na: 1\n---\nBody\n";
    let b = block(t);
    let splice = Splice {
        range: b.span.clone(),
        text: String::new(),
    };
    let got = verify(t, Some(&b), &splice, Expect::BlockRemoved);
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn the_check_wants_a_block_removal_to_be_the_whole_block() {
    let t = "---\na: 1\n---\nBody\n";
    let b = block(t);
    let splice = Splice {
        range: 0..b.span.end - 1,
        text: "\n".into(),
    };
    let got = verify(t, Some(&b), &splice, Expect::BlockRemoved);
    assert_eq!(got, Err(EditError::Unsafe));
}

#[test]
fn comments_of_a_rewritten_entry_pass_the_check() {
    set(
        "---\nk: # a\n  # b\n  old # c\nz: 1\n---\n",
        "k",
        &NewValue::Empty,
        "---\nk: # a\n  # b\n  # c\nz: 1\n---\n",
    );
    set(
        "---\nk: # a\n  # b\n  - x\nz: 1\n---\n",
        "k",
        &text("v"),
        "---\nk: v # a\n  # b\nz: 1\n---\n",
    );
    renamed("---\na#b: 1 # c\n---\n", "a#b", "z", "---\nz: 1 # c\n---\n");
}

// Indentation, escaped line breaks and quoting of flow items.

#[test]
fn adding_after_an_explicit_key_starts_at_the_maps_indentation() {
    added(
        "---\n? a\n: 1\n---\n",
        "k",
        &text("v"),
        "---\n? a\n: 1\nk: v\n---\n",
    );
    added(
        "---\n  ? a\n  : 1\n---\n",
        "k",
        &text("v"),
        "---\n  ? a\n  : 1\n  k: v\n---\n",
    );
}

#[test]
fn a_value_with_an_escaped_line_break_is_not_edited() {
    for t in [
        "---\nk: \"a\\nb\"\n---\n",
        "---\nk:\n  - \"a\\nb\"\n---\n",
        "---\nk: [\"a\\nb\"]\n---\n",
    ] {
        refused(t, "k", &text("c"), EditError::NotEditable);
        refused(t, "k", &list(&["a\nb", "c"]), EditError::NotEditable);
    }
}

#[test]
fn flow_items_starting_with_a_question_mark_or_colon_are_quoted() {
    set(
        "---\nk: [p]\n---\n",
        "k",
        &list(&["p", "?x", ":x"]),
        "---\nk: [p, \"?x\", \":x\"]\n---\n",
    );
    set(
        "---\nk:\n  - p\n---\n",
        "k",
        &list(&["p", "?x", ":x"]),
        "---\nk:\n  - p\n  - ?x\n  - :x\n---\n",
    );
}

// Every editable property of a table of blocks, against a table of values.

const BLOCKS: &[&str] = &[
    "---\na: 1\nb: two\nc: true\n---\nBody\n",
    "---\n# top\na: old # one\n\n# mid\nb: 'q' # two\n# end\n---\nBody\n",
    "---\r\na: 1\r\nb:\r\n  - x\r\n  - 'y'\r\nc: [p, \"q\"]\r\n---\r\nBody\r\n",
    "---\ra: é\rb:\r  - ü\rc: [日本, b]\r---\rBody\r",
    "\u{feff}---\na: é\nb: [x,y]\n---\nBody\n",
    "---\n  a: 1\n  b:\n    -   x\n    -   y\n    # tail\n  c:\n---\n",
    "---\na:\nb: ~ # none\nc: []\nd: [ x ]\ne:\n- p\n- q\n---\n---\nthematic\n",
    "---\ntags: a, b\naliases: [x]\ndue: 2026-11-14\nat: 2026-11-14T09:30\n---\n",
    "---\nnested:\n  x: 1\nlist:\n  - a\nblock: |\n  text\nz: 1\n---\nBody\n",
    "---\n\"quoted key\": 1\n'single': \"v\"\nnext:\n  value\n---\nBody\n",
];

fn values() -> Vec<NewValue> {
    let mut out = vec![
        NewValue::Empty,
        NewValue::Bool(true),
        NewValue::Bool(false),
        NewValue::Number("42".into()),
        NewValue::Number("-1.5e3".into()),
        list(&[]),
        list(&["one"]),
        list(&["one", "two", "three"]),
        list(&["x", "y"]),
        list(&["y", "x", "new, item", "true", "", " spaced ", "#c", "日本"]),
    ];
    for s in [
        "plain",
        "",
        " ",
        "true",
        "12",
        "~",
        "null",
        "a: b",
        "a # b",
        "---",
        "...",
        "- a",
        "? b",
        "[x]",
        "{y}",
        "*z",
        "&w",
        "!t",
        "|",
        ">",
        "%",
        "@",
        "`",
        "'",
        "\"",
        "\\",
        "a\tb",
        "日本語",
        "2026-11-14",
        "\u{1}",
        "\u{7f}",
        "\u{feff}",
        "a,b",
        "x]",
        ":",
        "-",
        "?",
    ] {
        out.push(text(s));
    }
    out
}

/// What a list or scalar must read back as, checked without the code under
/// test's own comparison.
fn read_back(value: &NewValue) -> Value {
    match value {
        NewValue::Empty => Value::Empty,
        NewValue::Bool(b) => Value::Bool(*b),
        NewValue::Number(n) => Value::Number(n.clone()),
        NewValue::Text(s) => Value::Text(s.clone()),
        NewValue::List(items) if items.is_empty() => Value::Empty,
        NewValue::List(items) => Value::List {
            items: items.clone(),
            style: ListStyle::Block,
        },
    }
}

#[track_caller]
fn same_value(got: &Value, want: &Value, context: &str) {
    match (got, want) {
        (Value::List { items: a, .. }, Value::List { items: b, .. }) => {
            assert_eq!(a, b, "{context}");
        }
        _ => assert_eq!(got, want, "{context}"),
    }
}

/// The invariants of an edit of property `index`, from the outside.
#[track_caller]
fn assert_invariants(before: &str, b: &Block, index: usize, after: &str, want: &Value, why: &str) {
    let a = block(after);
    assert_eq!(&after[a.span.end..], &before[b.span.end..], "{why}");
    assert_eq!(&after[..a.span.start], &before[..b.span.start], "{why}");
    assert_eq!(a.props.len(), b.props.len(), "{why}");
    for (i, (x, y)) in b.props.iter().zip(&a.props).enumerate() {
        assert_eq!(x.key, y.key, "{why}");
        if i == index {
            same_value(&y.value, want, why);
        } else {
            assert_eq!(x.value, y.value, "{why}");
            assert_eq!(
                before[x.entry_span.clone()],
                after[y.entry_span.clone()],
                "{why}"
            );
        }
    }
}

#[test]
fn every_edit_of_every_property_keeps_the_invariants() {
    let values = values();
    for &t in BLOCKS {
        let b = block(t);
        for (i, prop) in b.props.iter().enumerate() {
            if prop.read_only.is_some() {
                continue;
            }
            for value in &values {
                let why = format!("{t:?} [{i}] = {value:?}");
                let Some(splice) = set_value(t, &b, i, value).expect(&why) else {
                    continue;
                };
                let after = apply(t, &splice);
                assert_invariants(t, &b, i, &after, &read_back(value), &why);
            }
        }
    }
}

#[test]
fn every_block_takes_a_new_key_and_loses_each_property() {
    let values = values();
    for &t in BLOCKS {
        let parsed = parse(t);
        let b = block(t);
        for value in &values {
            let why = format!("{t:?} + {value:?}");
            let after = apply(t, &add(t, &parsed, "brand new", value).expect(&why));
            let a = block(&after);
            assert_eq!(a.props.len(), b.props.len() + 1, "{why}");
            let last = a.props.last().unwrap();
            assert_eq!(last.key, "brand new", "{why}");
            same_value(&last.value, &read_back(value), &why);
            assert_eq!(&after[a.span.end..], &t[b.span.end..], "{why}");
            for (x, y) in b.props.iter().zip(&a.props) {
                assert_eq!(
                    t[x.entry_span.clone()],
                    after[y.entry_span.clone()],
                    "{why}"
                );
            }
        }
        for (i, prop) in b.props.iter().enumerate() {
            let why = format!("{t:?} - {}", prop.key);
            let Ok(splice) = remove(t, &b, i) else {
                panic!("{why}");
            };
            let after = apply(t, &splice);
            if b.props.len() > 1 {
                assert_eq!(block(&after).props.len(), b.props.len() - 1, "{why}");
            }
            assert!(after.ends_with(&t[b.span.end..]), "{why}");
        }
    }
}

#[test]
fn single_line_is_every_break_gtk_or_yaml_makes() {
    assert!(is_single_line(""));
    assert!(is_single_line("one line, with a tab\t and \u{a0}"));
    for br in ['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'] {
        assert!(is_line_break(br));
        assert!(!is_single_line(&format!("a{br}b")), "{br:?}");
    }
    assert!(!is_line_break('a'));
    assert!(!is_line_break('\u{b}'));
}

#[test]
fn key_problems_in_the_order_they_are_checked() {
    assert_eq!(key_problem("owner"), None);
    assert_eq!(key_problem("a: b # c"), None);
    assert_eq!(key_problem(""), Some(KeyProblem::Empty));
    assert_eq!(key_problem(" \t"), Some(KeyProblem::Empty));
    for br in ['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'] {
        assert_eq!(key_problem(&format!("a{br}b")), Some(KeyProblem::LineBreak));
    }
    assert_eq!(key_problem("<<"), Some(KeyProblem::Reserved));
    assert_eq!(key_problem("<<<"), None);
    // Characters, not bytes.
    assert_eq!(key_problem(&"\u{e9}".repeat(MAX_KEY_CHARS)), None);
    assert_eq!(
        key_problem(&"x".repeat(MAX_KEY_CHARS + 1)),
        Some(KeyProblem::TooLong)
    );
}

#[test]
fn key_problem_measures_the_quoted_form() {
    // Each `"` is escaped when written, so 600 of them pass 1,024 quoted.
    let key = "\"".repeat(600);
    assert!(key.chars().count() <= MAX_KEY_CHARS);
    assert_eq!(key_problem(&key), Some(KeyProblem::TooLong));
    let t = "---\na: 1\n---\n";
    assert_eq!(
        add(t, &parse(t), &key, &NewValue::Empty),
        Err(EditError::BadInput)
    );
}

#[test]
fn the_edits_refuse_what_key_problem_refuses() {
    let t = "---\na: 1\n---\n";
    for bad in ["", "a\nb", "<<", &"x".repeat(1025)] {
        assert_eq!(
            add(t, &parse(t), bad, &NewValue::Empty),
            Err(EditError::BadInput),
            "{bad:?}"
        );
        assert_eq!(
            rename_key(t, &block(t), 0, bad),
            Err(EditError::BadInput),
            "{bad:?}"
        );
    }
    let at_limit = "x".repeat(1024);
    assert!(add(t, &parse(t), &at_limit, &NewValue::Empty).is_ok());
}
