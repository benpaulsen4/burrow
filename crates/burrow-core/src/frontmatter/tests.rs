use super::*;

/// The block of a note that must have valid front matter.
fn block(text: &str) -> Block {
    match parse(text) {
        Parsed::Block(b) => b,
        other => panic!("expected a block in {text:?}, got {other:?}"),
    }
}

/// A note whose front matter body is `yaml`.
fn note(yaml: &str) -> String {
    format!("---\n{yaml}---\n# Body\n")
}

/// The only property of `yaml`.
fn one(text: &str) -> Prop {
    let mut props = block(text).props;
    assert_eq!(props.len(), 1, "{text:?}");
    props.remove(0)
}

/// Asserts what each span of `p` covers in `text`.
#[track_caller]
fn spans(text: &str, p: &Prop, key: &str, value: &str, entry: &str) {
    assert_eq!(&text[p.key_span.clone()], key, "key span");
    assert_eq!(&text[p.value_span.clone()], value, "value span");
    assert_eq!(&text[p.entry_span.clone()], entry, "entry span");
    assert_eq!(p.raw, value, "raw");
}

fn text(s: &str) -> Value {
    Value::Text(s.into())
}

fn number(s: &str) -> Value {
    Value::Number(s.into())
}

fn list(items: &[&str], style: ListStyle) -> Value {
    Value::List {
        items: items.iter().map(|s| s.to_string()).collect(),
        style,
    }
}

#[track_caller]
fn read_only(yaml: &str, why: ReadOnly, raw: &str) {
    let t = note(yaml);
    let p = &block(&t).props[0];
    assert_eq!(p.read_only, Some(why), "{yaml:?}");
    assert_eq!(p.value, Value::Empty, "{yaml:?}");
    assert_eq!(p.raw, raw, "{yaml:?}");
    assert_eq!(&t[p.value_span.clone()], raw, "{yaml:?}");
}

#[track_caller]
fn invalid(t: &str) {
    assert!(matches!(parse(t), Parsed::Invalid { .. }), "{t:?}");
}

// The block itself.

#[test]
fn block_spans_with_exact_bytes() {
    let t = "---\ntitle: Hello\n---\n# Body\n";
    let b = block(t);
    assert_eq!(b.span, 0..21);
    assert_eq!(b.body, 4..17);
    assert_eq!(b.newline, "\n");
    let p = &b.props[0];
    assert_eq!(p.key, "title");
    assert_eq!(p.key_span, 4..9);
    assert_eq!(p.value_span, 11..16);
    assert_eq!(p.entry_span, 4..17);
    assert_eq!(p.value, text("Hello"));
    assert_eq!(p.read_only, None);
    assert_eq!(p.raw, "Hello");
}

#[test]
fn a_block_at_the_end_of_the_text_has_no_final_newline() {
    let t = "---\na: 1\n---";
    let b = block(t);
    assert_eq!(b.span, 0..t.len());
    assert_eq!(b.body, 4..9);
}

#[test]
fn an_empty_block_is_an_empty_map() {
    let t = "---\n\n---\nBody";
    let b = block(t);
    assert_eq!(b.span, 0..9);
    assert_eq!(b.body, 4..5);
    assert!(b.props.is_empty());
    assert!(block("---\n# only a comment\n---\n").props.is_empty());
}

#[test]
fn no_front_matter() {
    for t in [
        "",
        "# Note\n",
        "---\na: 1\n",
        "\n---\na: 1\n---\n",
        "# Note\n---\na: 1\n---\n",
        "---\n---\n",
        " ---\na: 1\n---\n",
        "---\na: 1\n...\n",
    ] {
        assert_eq!(parse(t), Parsed::None, "{t:?}");
    }
}

#[test]
fn bom_is_outside_the_block() {
    let t = "\u{feff}---\na: 1\n---\nBody";
    let b = block(t);
    assert_eq!(b.span, 3..16);
    assert_eq!(b.body, 7..12);
    assert_eq!(b.props[0].key_span, 7..8);
    assert_eq!(b.props[0].value_span, 10..11);
}

#[test]
fn crlf() {
    let t = "---\r\na: 1 # one\r\nb:\r\n  - x\r\n  - y\r\nc: |\r\n  k\r\nd:\r\n---\r\nBody";
    let b = block(t);
    assert_eq!(b.newline, "\r\n");
    assert_eq!(&t[b.span.clone()], &t[..t.len() - 4]);
    assert_eq!(&t[b.body.clone()], &t[5..t.len() - 9]);
    spans(t, &b.props[0], "a", "1", "a: 1 # one\r\n");
    spans(
        t,
        &b.props[1],
        "b",
        "- x\r\n  - y",
        "b:\r\n  - x\r\n  - y\r\n",
    );
    assert_eq!(b.props[1].value, list(&["x", "y"], ListStyle::Block));
    spans(t, &b.props[2], "c", "|\r\n  k", "c: |\r\n  k\r\n");
    assert_eq!(b.props[2].read_only, Some(ReadOnly::MultiLine));
    spans(t, &b.props[3], "d", "", "d:\r\n");
}

#[test]
fn lone_cr() {
    let t = "---\ra: 1\rb: [x]\rc:\r---\rBody";
    let b = block(t);
    assert_eq!(b.newline, "\r");
    assert_eq!(b.body, 4..19);
    spans(t, &b.props[0], "a", "1", "a: 1\r");
    spans(t, &b.props[1], "b", "[x]", "b: [x]\r");
    spans(t, &b.props[2], "c", "", "c:\r");
}

// Scalars.

#[test]
fn plain_and_quoted_scalars() {
    let t = note("a: plain words\nb: 'it''s'\nc: \"say \\\"hi\\\"\\t\\u00e9\"\nd: ''\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "plain words", "a: plain words\n");
    assert_eq!(b.props[0].value, text("plain words"));
    spans(&t, &b.props[1], "b", "'it''s'", "b: 'it''s'\n");
    assert_eq!(b.props[1].value, text("it's"));
    let c = "\"say \\\"hi\\\"\\t\\u00e9\"";
    spans(&t, &b.props[2], "c", c, &format!("c: {c}\n"));
    assert_eq!(b.props[2].value, text("say \"hi\"\té"));
    spans(&t, &b.props[3], "d", "''", "d: ''\n");
    assert_eq!(b.props[3].value, text(""));
}

#[test]
fn comments_stay_out_of_values() {
    let t = note(
        "# top\na: 1   # one\n# between\nb: 'q'  # two\nc: \"r\" # three\nd: [x, y]   # four\ne: # five\n# end\n",
    );
    let b = block(&t);
    assert_eq!(b.props.len(), 5);
    spans(&t, &b.props[0], "a", "1", "a: 1   # one\n");
    spans(&t, &b.props[1], "b", "'q'", "b: 'q'  # two\n");
    spans(&t, &b.props[2], "c", "\"r\"", "c: \"r\" # three\n");
    spans(&t, &b.props[3], "d", "[x, y]", "d: [x, y]   # four\n");
    spans(&t, &b.props[4], "e", "", "e: # five\n");
    assert_eq!(b.props[4].value, Value::Empty);
}

#[test]
fn an_empty_value_sits_at_the_end_of_the_key() {
    let t = note("a:\nb :\n'c':   \nd:\n");
    let b = block(&t);
    assert_eq!(b.props[0].value_span, 6..6);
    assert_eq!(&t[..6], "---\na:");
    spans(&t, &b.props[1], "b", "", "b :\n");
    assert_eq!(&t[..b.props[1].value_span.start], "---\na:\nb :");
    assert_eq!(&t[..b.props[2].value_span.start], "---\na:\nb :\n'c':");
    assert!(b.props.iter().all(|p| p.value == Value::Empty));
}

#[test]
fn a_scalar_on_the_line_after_its_key() {
    let t = note("a: # why\n  hello\nb: 1\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "hello", "a: # why\n  hello\n");
    assert_eq!(b.props[0].value, text("hello"));
}

#[test]
fn an_empty_value_at_the_end_of_the_text() {
    let t = "---\nkey:\n---";
    let p = one(t);
    assert_eq!(p.value_span, 8..8);
    assert_eq!(p.entry_span, 4..9);
    assert_eq!(p.value, Value::Empty);
}

#[test]
fn null_is_empty_but_keeps_its_span() {
    for v in ["null", "Null", "NULL", "~"] {
        let t = note(&format!("a: {v}\n"));
        let p = one(&t);
        assert_eq!(p.value, Value::Empty, "{v}");
        assert_eq!(&t[p.value_span.clone()], v);
    }
    assert_eq!(one(&note("a: 'null'\n")).value, text("null"));
}

#[test]
fn multi_byte_keys_and_values() {
    let t = note("日本: 語 # ñ\né: [ü, \"ö\"]\n");
    let b = block(&t);
    spans(&t, &b.props[0], "日本", "語", "日本: 語 # ñ\n");
    assert_eq!(b.props[0].key, "日本");
    assert_eq!(b.props[0].key_span, 4..10);
    assert_eq!(b.props[0].value_span, 12..15);
    spans(&t, &b.props[1], "é", "[ü, \"ö\"]", "é: [ü, \"ö\"]\n");
    assert_eq!(b.props[1].value, list(&["ü", "ö"], ListStyle::Flow));
}

#[test]
fn quoted_keys_are_decoded_and_span_their_quotes() {
    let t = note("'it''s': 1\n\"a\\tb\" : 2\nordered parts: 3\n");
    let b = block(&t);
    spans(&t, &b.props[0], "'it''s'", "1", "'it''s': 1\n");
    assert_eq!(b.props[0].key, "it's");
    spans(&t, &b.props[1], "\"a\\tb\"", "2", "\"a\\tb\" : 2\n");
    assert_eq!(b.props[1].key, "a\tb");
    assert_eq!(b.props[2].key, "ordered parts");
}

#[test]
fn yaml_1_2_numbers() {
    for v in [
        "0", "12", "-3", "+4", "1.5", "-0.5", ".5", "5.", "1e3", "1.5E-3", "0x1F", "0o17", ".inf",
        "-.INF", "+.Inf", ".nan", ".NaN", ".NAN",
    ] {
        let p = one(&note(&format!("a: {v}\n")));
        assert_eq!(p.value, number(v), "{v}");
        assert_eq!(infer(&p.value), PropType::Number, "{v}");
    }
    for v in [
        "1_000", "0b11", "017x", "1.2.3", "0xZZ", "0o8", "e3", "+", ".", "inf", "nan", "1e",
    ] {
        let p = one(&note(&format!("a: {v}\n")));
        assert_eq!(p.value, text(v), "{v}");
        assert_eq!(infer(&p.value), PropType::Text, "{v}");
    }
    assert_eq!(one(&note("a: '12'\n")).value, text("12"));
}

#[test]
fn only_yaml_1_2_booleans_are_booleans() {
    for (v, b) in [
        ("true", true),
        ("True", true),
        ("TRUE", true),
        ("false", false),
        ("False", false),
        ("FALSE", false),
    ] {
        let p = one(&note(&format!("a: {v}\n")));
        assert_eq!(p.value, Value::Bool(b), "{v}");
        assert_eq!(infer(&p.value), PropType::Checkbox);
    }
    for v in ["yes", "no", "on", "off", "y", "n", "tRUE"] {
        let p = one(&note(&format!("a: {v}\n")));
        assert_eq!(p.value, text(v), "{v}");
        assert_eq!(infer(&p.value), PropType::Text);
    }
    assert_eq!(one(&note("a: \"true\"\n")).value, text("true"));
}

// Lists.

#[test]
fn flow_lists() {
    let t = note("a: [x, 'y z', \"w\", 1, true] # c\nb: []\nc: [p,\n  q]\nd: 1\n");
    let b = block(&t);
    spans(
        &t,
        &b.props[0],
        "a",
        "[x, 'y z', \"w\", 1, true]",
        "a: [x, 'y z', \"w\", 1, true] # c\n",
    );
    assert_eq!(
        b.props[0].value,
        list(&["x", "y z", "w", "1", "true"], ListStyle::Flow)
    );
    spans(&t, &b.props[1], "b", "[]", "b: []\n");
    assert_eq!(b.props[1].value, list(&[], ListStyle::Flow));
    spans(&t, &b.props[2], "c", "[p,\n  q]", "c: [p,\n  q]\n");
    assert_eq!(b.props[2].value, list(&["p", "q"], ListStyle::Flow));
    assert_eq!(b.props[2].read_only, None);
}

#[test]
fn indented_block_lists() {
    let t = note("a:\n  - x\n  - 'y'\n# own line\nb: 1\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "- x\n  - 'y'", "a:\n  - x\n  - 'y'\n");
    assert_eq!(b.props[0].value, list(&["x", "y"], ListStyle::Block));
    assert_eq!(b.props[1].key, "b");
}

#[test]
fn unindented_block_lists() {
    let t = note("a: # head\n- x\n- y\nb:\n- z\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "- x\n- y", "a: # head\n- x\n- y\n");
    assert_eq!(b.props[0].value, list(&["x", "y"], ListStyle::Block));
    spans(&t, &b.props[1], "b", "- z", "b:\n- z\n");
}

#[test]
fn a_block_list_ending_in_an_empty_item() {
    let t = note("a:\n  - x\n  -\nb: 1\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "- x\n  -", "a:\n  - x\n  -\n");
    assert_eq!(b.props[0].value, list(&["x", ""], ListStyle::Block));
}

// Read-only values (PROP-05, §20).

#[test]
fn multi_line_strings() {
    read_only("a: |\n  x\n  y\nb: 1\n", ReadOnly::MultiLine, "|\n  x\n  y");
    read_only("a: >-\n  x\n  y\n", ReadOnly::MultiLine, ">-\n  x\n  y");
    read_only("a: plain\n  fold\n", ReadOnly::MultiLine, "plain\n  fold");
    read_only(
        "a: 'quoted\n  fold'\n",
        ReadOnly::MultiLine,
        "'quoted\n  fold'",
    );
    read_only(
        "a: \"dq\n  fold\" # c\n",
        ReadOnly::MultiLine,
        "\"dq\n  fold\"",
    );
    read_only("a: |\nb: 1\n", ReadOnly::MultiLine, "|");
    read_only("a:\n  - |\n    x\n", ReadOnly::MultiLine, "- |\n    x");
    read_only("a:\n  - x\n    y\n", ReadOnly::MultiLine, "- x\n    y");
}

#[test]
fn a_block_scalars_entry_stops_before_what_follows_it() {
    let t = note("a: |\n  x\n\n# later\nb: 1\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "|\n  x", "a: |\n  x\n");
    assert_eq!(b.props[1].key, "b");
}

#[test]
fn nested_values() {
    read_only("a:\n  b: 1\n  c: 2\n", ReadOnly::Nested, "b: 1\n  c: 2");
    read_only("a: {b: 1} # c\n", ReadOnly::Nested, "{b: 1}");
    read_only(
        "a:\n  - b: 1\n    c: 2\n  - d\n",
        ReadOnly::Nested,
        "- b: 1\n    c: 2\n  - d",
    );
    read_only("a: [x, [y]]\n", ReadOnly::Nested, "[x, [y]]");
    read_only("a: [x, {y: 1}]\n", ReadOnly::Nested, "[x, {y: 1}]");
    read_only("a: [x: 1, y]\n", ReadOnly::Nested, "[x: 1, y]");
    read_only("a:\n  b:\n# later\nc: 1\n", ReadOnly::Nested, "b:");
}

#[test]
fn a_nested_entry_stops_before_a_following_comment() {
    let t = note("a:\n  b: 1\n# later\nc: 2\n");
    let b = block(&t);
    spans(&t, &b.props[0], "a", "b: 1", "a:\n  b: 1\n");
    assert_eq!(b.props[1].key, "c");
    assert_eq!(b.props[1].value, number("2"));
}

#[test]
fn anchors_aliases_and_tags() {
    let t = note(
        "a: &x 1\nb: *x # c\nc: &y [p]\nd: &z\n  - q\ne: [*x, r]\nf: &w 'q' # c\ng: !!str 5\nh: !t\n  i: 1\n",
    );
    let b = block(&t);
    let raws = [
        "&x 1",
        "*x",
        "&y [p]",
        "&z\n  - q",
        "[*x, r]",
        "&w 'q'",
        "!!str 5",
        "!t\n  i: 1",
    ];
    for (p, raw) in b.props.iter().zip(raws) {
        assert_eq!(p.read_only, Some(ReadOnly::AnchorOrAlias), "{}", p.key);
        assert_eq!(p.value, Value::Empty);
        assert_eq!(p.raw, raw);
    }
    assert_eq!(b.props.len(), raws.len());
}

#[test]
fn a_key_given_twice_makes_both_read_only() {
    let t = note("a: 1\nb: 2\n\"a\": [x]\n");
    let b = block(&t);
    assert_eq!(b.props[0].read_only, Some(ReadOnly::DuplicateKey));
    assert_eq!(b.props[0].value, Value::Empty);
    assert_eq!(b.props[0].raw, "1");
    assert_eq!(b.props[1].read_only, None);
    assert_eq!(b.props[1].value, number("2"));
    assert_eq!(b.props[2].read_only, Some(ReadOnly::DuplicateKey));
    assert_eq!(b.props[2].raw, "[x]");
}

#[test]
fn complex_keys() {
    let t = note("[a, b]: 1\n{c: d}: 2\n? e\n: 3\n? [f]\n: 4\n&g h: 5\n*g : 6\n: 7\n? i\n");
    let b = block(&t);
    let keys = ["[a, b]", "{c: d}", "e", "[f]", "&g h", "*g", "", "i"];
    assert_eq!(b.props.len(), keys.len());
    for (p, key) in b.props.iter().zip(keys) {
        assert_eq!(p.read_only, Some(ReadOnly::ComplexKey), "{key:?}");
        assert_eq!(p.value, Value::Empty);
        assert_eq!(&t[p.key_span.clone()], key);
    }
    assert_eq!(b.props[0].key, "[a, b]");
    assert_eq!(b.props[0].raw, "1");
    assert_eq!(&t[b.props[2].entry_span.clone()], "? e\n: 3\n");
    assert_eq!(b.props[7].raw, "");
}

#[test]
fn a_comment_inside_a_list_makes_it_read_only() {
    for (yaml, raw) in [
        ("t:\n  - x # keep\n  - y\n", "- x # keep\n  - y"),
        ("t:\n  - x\n  # keep\n  - y\n", "- x\n  # keep\n  - y"),
        ("t:\n- x\n# keep\n- y\n", "- x\n# keep\n- y"),
        ("t:\n  - # keep\n    x\n", "- # keep\n    x"),
        ("t:\n  - # keep\n  - y\n", "- # keep\n  - y"),
        ("t: [a, # keep\n  b]\n", "[a, # keep\n  b]"),
        ("t: [ # keep\n  a, b]\n", "[ # keep\n  a, b]"),
        ("t: [a, b # keep\n  ]\n", "[a, b # keep\n  ]"),
        ("t: [ # keep\n  ]\n", "[ # keep\n  ]"),
        ("t:\n  - x\n  - y # keep\n", "- x\n  - y"),
        ("t:\n- y # keep\n", "- y"),
        ("t:\n  - 'y'   # keep\n", "- 'y'"),
        ("t:\n  - x\n  - # keep\n", "- x\n  - # keep"),
    ] {
        read_only(yaml, ReadOnly::CommentInList, raw);
    }
}

#[test]
fn a_comment_outside_a_lists_span_leaves_it_editable() {
    for yaml in [
        "t: # head\n  - x\n  - y\n",
        "t:\n  # head\n  - x\n  - y\n",
        "t:\n  - x\n  - y   \n",
        "t:\n  - x\n  - y\n  # after\n",
        "t: [x, y] # tail\n",
        "t: [x,\n  y] # tail\n",
        "t:\n  [x, y] # tail\n",
        "t: ['#a', \"#b\", c#d]\n",
        "t:\n  - '#a'\n  - c#d\n",
    ] {
        let p = one(&note(yaml));
        assert_eq!(p.read_only, None, "{yaml:?}");
        assert!(matches!(p.value, Value::List { .. }), "{yaml:?}");
    }
}

#[test]
fn a_stronger_reason_wins_over_a_comment_in_a_list() {
    read_only(
        "t: [[a], # keep\n  b]\n",
        ReadOnly::Nested,
        "[[a], # keep\n  b]",
    );
}

#[test]
fn a_paragraph_separator_in_the_block_is_invalid() {
    // GTK and `Src` break lines at U+2029 and YAML doesn't, so an edit could
    // remove the only line break before the closing fence.
    let t = "---\ntitle: Hello\u{2029}---\nBody\n";
    assert_eq!(parse(t), Parsed::Invalid { span: 0..23 });
    invalid("---\u{2029}a: 1\n---\n");
    invalid("---\na: x\u{2029}y\n---\n");
    invalid("---\na: 1 # x\u{2029}y\n---\n");
    invalid("---\na: 1\n---\u{2029}Body\n");
    // After the block it's ordinary text.
    assert_eq!(block("---\na: 1\n---\nBo\u{2029}dy\n").props.len(), 1);
}

#[test]
fn a_document_end_with_no_map_before_it_is_invalid() {
    invalid("---\n...\n---\n");
    invalid("---\n# c\n...\n---\n");
    invalid("---\n... # end\n---\n");
    invalid("---\r\n...\r\n---\r\n");
    invalid("---\r...\r---\r");
    assert!(block("---\n# ...\n---\n").props.is_empty());
    assert!(block("---\n  # ...\n\n---\n").props.is_empty());
}

#[test]
fn entries_that_overlap_or_are_empty_are_invalid() {
    invalid(&note("? a\n:b: 1\n"));
    invalid(&note("?\n+:\n"));
    invalid(&note("\t?\n"));
}

#[test]
fn a_tab_between_the_colon_and_the_value_is_invalid() {
    for yaml in [
        "a:\t\u{e9}\n",
        "a:\t'q'\n",
        "a:\t\"q\"\n",
        "a:\t[x]\n",
        "a:\t~\n",
        "a: \t'q'\n",
        "a:\tword\n",
        "a:\t1\n",
        "a:\ttrue\n",
        "b: 1\na:\t'q'\n",
    ] {
        invalid(&note(yaml));
    }
}

#[test]
fn a_tab_elsewhere_is_fine() {
    let t = note("a: # why\tnot\n  hello\nb: 'x\ty'\nc: 1\t# tail\n");
    let b = block(&t);
    assert_eq!(b.props[0].value, text("hello"));
    assert_eq!(b.props[1].value, text("x\ty"));
    assert_eq!(b.props[2].value, number("1"));
}

// Invalid front matter (PROP-06).

#[test]
fn invalid_yaml() {
    let t = note("a: [unclosed\nb: 'x\n");
    assert_eq!(
        parse(&t),
        Parsed::Invalid {
            span: 0..t.len() - 7
        }
    );
    for yaml in ["a: b: c\n", "a: *nowhere\n", "a: 'x' y\n"] {
        invalid(&note(yaml));
    }
}

#[test]
fn anything_but_a_single_block_map_is_invalid() {
    for yaml in [
        "- a\n- b\n",
        "just text\n",
        "12\n",
        "~\n",
        "[a, b]\n",
        "---\n",
        "a: 1\n--- \nb: 2\n",
    ] {
        invalid(&note(yaml));
    }
}

#[test]
fn maps_burrow_cannot_edit_surgically_are_invalid() {
    invalid(&note("{a: 1, b: 2}\n"));
    invalid(&note("{}\n"));
    invalid(&note("a: 1\n...\n"));
    invalid(&note("a: 1\n...\n# after\n"));
}

#[test]
fn an_explicit_document_start_is_a_map() {
    let t = "---\n--- # doc\na: 1\n---\n";
    assert_eq!(block(t).props[0].key, "a");
}

#[test]
fn size_guard() {
    let at_limit = format!("a: {}\n", "x".repeat(64 * 1024 - 4));
    assert_eq!(block(&note(&at_limit)).props.len(), 1);
    let over = format!("a: {}\n", "x".repeat(64 * 1024 - 3));
    invalid(&note(&over));
}

#[test]
fn depth_guard_never_overflows_the_stack() {
    let run = |t: String| {
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(move || parse(&t))
            .unwrap()
            .join()
            .unwrap()
    };
    let flow = |n: usize| format!("---\na: {}x{}\n---\n", "[".repeat(n), "]".repeat(n));
    // The top-level map is one level.
    assert!(matches!(run(flow(63)), Parsed::Block(_)));
    assert!(matches!(run(flow(64)), Parsed::Invalid { .. }));
    assert!(matches!(run(flow(20_000)), Parsed::Invalid { .. }));
    let block = format!("---\n{}x\n---\n", "- ".repeat(20_000));
    assert!(matches!(run(block), Parsed::Invalid { .. }));
}

// Types.

#[test]
fn prop_type_names() {
    let all = [
        (PropType::Text, "text"),
        (PropType::List, "multitext"),
        (PropType::Number, "number"),
        (PropType::Checkbox, "checkbox"),
        (PropType::Date, "date"),
        (PropType::DateTime, "datetime"),
        (PropType::Tags, "tags"),
        (PropType::Aliases, "aliases"),
    ];
    for (ty, name) in all {
        assert_eq!(ty.as_str(), name);
        assert_eq!(PropType::from_name(name), Some(ty));
    }
    assert_eq!(PropType::from_name("Text"), None);
    assert_eq!(PropType::from_name("list"), None);
}

#[test]
fn special_keys_are_exact() {
    assert_eq!(PropType::special("tags"), Some(PropType::Tags));
    assert_eq!(PropType::special("aliases"), Some(PropType::Aliases));
    for key in ["Tags", "TAGS", "Aliases", "tag", "alias", ""] {
        assert_eq!(PropType::special(key), None, "{key}");
    }
}

#[test]
fn inference() {
    assert_eq!(infer(&Value::Empty), PropType::Text);
    assert_eq!(infer(&Value::Bool(false)), PropType::Checkbox);
    assert_eq!(infer(&number("1")), PropType::Number);
    assert_eq!(infer(&text("words")), PropType::Text);
    assert_eq!(infer(&text("2026-11-18")), PropType::Date);
    assert_eq!(infer(&text("2024-02-29")), PropType::Date);
    assert_eq!(infer(&text("2026-11-18T09:30")), PropType::DateTime);
    assert_eq!(infer(&text("2026-11-18T09:30:59")), PropType::DateTime);
    assert_eq!(infer(&list(&[], ListStyle::Flow)), PropType::List);
    assert_eq!(infer(&list(&["a"], ListStyle::Block)), PropType::List);
}

#[test]
fn a_read_only_value_infers_text() {
    let p = one(&note("a:\n  b: 1\n"));
    assert_eq!(infer(&p.value), PropType::Text);
}

#[test]
fn dates_that_are_not_real_are_text() {
    for v in [
        "2026-02-30",
        "2025-02-29",
        "1900-02-29",
        "2026-13-01",
        "2026-00-10",
        "2026-04-31",
        "2026-01-00",
        "2026-1-01",
        "26-01-01",
        "2026-01-01 ",
        "２０２６-01-01",
        "2026-11-18T24:00",
        "2026-11-18T09:60",
        "2026-11-18T09:30:60",
        "2026-11-18T09",
        "2026-11-18T09:30:",
        "2026-11-18 09:30",
        "2026-02-30T09:30",
    ] {
        let value = text(v);
        assert_eq!(infer(&value), PropType::Text, "{v}");
        assert!(fits(&value, PropType::Text), "{v}");
        assert!(!fits(&value, PropType::Date), "{v}");
        assert!(!fits(&value, PropType::DateTime), "{v}");
    }
    let parsed = one(&note("a: 2026-02-30\n"));
    assert_eq!(parsed.value, text("2026-02-30"));
    assert_eq!(infer(&parsed.value), PropType::Text);
}

#[test]
fn what_fits_each_type() {
    use PropType::*;
    let all = [Text, List, Number, Checkbox, Date, DateTime, Tags, Aliases];
    for ty in all {
        assert!(fits(&Value::Empty, ty), "{ty:?}");
    }
    let fitting =
        |v: &Value| -> Vec<PropType> { all.into_iter().filter(|ty| fits(v, *ty)).collect() };
    assert_eq!(fitting(&Value::Bool(true)), [Text, Checkbox]);
    assert_eq!(fitting(&number("3")), [Text, Number]);
    assert_eq!(fitting(&text("words")), [Text, Tags, Aliases]);
    assert_eq!(fitting(&text("2026-11-18")), [Text, Date, Tags, Aliases]);
    assert_eq!(
        fitting(&text("2026-11-18T09:30")),
        [Text, DateTime, Tags, Aliases]
    );
    assert_eq!(
        fitting(&list(&["a"], ListStyle::Flow)),
        [List, Tags, Aliases]
    );
}

// Robustness.

/// Every span lies on character boundaries, inside the body, in file order.
fn check_invariants(t: &str) {
    let Parsed::Block(b) = parse(t) else { return };
    assert!(
        b.span.start <= b.body.start && b.body.end <= b.span.end,
        "{t:?}"
    );
    let mut last = b.body.start;
    for p in &b.props {
        assert!(last <= p.entry_span.start, "{t:?}");
        assert!(p.entry_span.end <= b.body.end, "{t:?}");
        assert!(p.entry_span.start <= p.key_span.start, "{t:?}");
        assert!(p.key_span.start <= p.key_span.end, "{t:?}");
        assert!(p.key_span.end <= p.value_span.start, "{t:?}");
        assert!(p.value_span.start <= p.value_span.end, "{t:?}");
        assert!(p.value_span.end <= p.entry_span.end, "{t:?}");
        assert_eq!(t[p.value_span.clone()], p.raw, "{t:?}");
        let _ = &t[p.key_span.clone()];
        let _ = &t[p.entry_span.clone()];
        last = p.entry_span.end;
    }
}

const REPRESENTATIVE: &str = "\u{feff}---\r\n# héad\r\ntitle: \"Ünï \\\"q\\\"\" # c\r\n'k''ey': 'v''s'\r\ntags: [a, 'b', \"ç\"]\r\naliases:\r\n  - x\r\n  - 'y' # c\r\nun:\r\n- p\r\n-\r\nn: 1.5e3\r\nb: true\r\nd: 2026-11-18\r\nblank:\r\nlit: |+\r\n  日本\r\n\r\nfold: >-\r\n  a\r\nplain: x\r\n  y\r\nmap:\r\n  in: {f: [1, 2]}\r\na1: &anc 1\r\na2: *anc\r\n? [c, k]\r\n: v\r\ndup: 1\r\ndup: 2\r\nlast:\r\n---\r\n# Body\r\n";

#[test]
fn the_representative_block_parses() {
    let b = block(REPRESENTATIVE);
    assert_eq!(b.props.len(), 19);
    check_invariants(REPRESENTATIVE);
}

#[test]
fn no_truncation_panics_or_breaks_a_span() {
    let lf = REPRESENTATIVE.replace("\r\n", "\n");
    let cr = REPRESENTATIVE.replace("\r\n", "\r");
    for t in [REPRESENTATIVE, &lf, &cr] {
        for (i, _) in t.char_indices() {
            check_invariants(&t[..i]);
            // The prefix as the body of a closed block, too.
            check_invariants(&format!("{}\n---\n", &t[..i]));
        }
    }
}

#[test]
fn odd_characters_never_break_a_span() {
    for yaml in [
        "\u{feff}a: 1\n",
        "a: 1\n\u{feff}b: 2\n",
        "a: x\u{85}y\nb: 2\n",
        "a: x\u{2028}y\nb: 2\n",
        "a: x\u{2029}y\nb: 2\n",
        "a: \u{1}b\n",
        "a:\t1\n",
        "é:\n  - ü\n  -\n",
    ] {
        check_invariants(&note(yaml));
    }
}

#[test]
fn numbers_are_yaml_numbers() {
    for n in [
        "0", "-3", "+4", "1.5", ".5", "1e3", "0x1F", "0o17", ".inf", "-.INF", ".nan",
    ] {
        assert!(is_number(n), "{n}");
    }
    for n in ["", " 1", "1 ", "1,5", "abc", "1e", "-", "0x", "1.2.3", "٣"] {
        assert!(!is_number(n), "{n}");
    }
}

#[test]
fn a_scalar_holding_nul_or_a_line_break_is_read_only() {
    for value in [
        r#""a\0b""#,
        r#""a\nb""#,
        r#""a\rb""#,
        r#""a\x85b""#,
        r#""a\u2028b""#,
        r#""a\u2029b""#,
    ] {
        let text = note(&format!("k: {value}\n"));
        let b = block(&text);
        assert_eq!(b.props[0].read_only, Some(ReadOnly::MultiLine), "{value}");
        assert_eq!(b.props[0].value, Value::Empty, "{value}");
        // The escape as written, which any widget can show.
        assert_eq!(b.props[0].raw, value);
    }
}

#[test]
fn a_list_item_holding_nul_or_a_line_break_makes_the_list_read_only() {
    for yaml in ["k: [a, \"b\\0c\"]\n", "k:\n  - a\n  - \"b\\nc\"\n"] {
        let text = note(yaml);
        assert_eq!(
            block(&text).props[0].read_only,
            Some(ReadOnly::MultiLine),
            "{yaml:?}"
        );
    }
}

#[test]
fn a_key_holding_nul_or_a_line_break_is_complex() {
    for yaml in ["\"a\\0b\": 1\n", "\"a\\nb\": 1\n"] {
        let text = note(yaml);
        assert_eq!(
            block(&text).props[0].read_only,
            Some(ReadOnly::ComplexKey),
            "{yaml:?}"
        );
    }
}

#[test]
fn other_escapes_stay_editable() {
    let text = note("k: \"a\\tb\\\"c\"\n");
    let b = block(&text);
    assert_eq!(b.props[0].read_only, None);
    assert_eq!(b.props[0].value, Value::Text("a\tb\"c".into()));
}

#[test]
fn year_zero_is_not_a_date() {
    for (v, ty) in [
        ("0000-01-01", PropType::Date),
        ("0000-01-01T09:00", PropType::DateTime),
    ] {
        assert!(!fits(&Value::Text(v.into()), ty), "{v}");
    }
    assert!(fits(&Value::Text("0001-01-01".into()), PropType::Date));
}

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

#[test]
fn a_duplicated_key_keeps_each_occurrences_index_value() {
    // The properties block shows both read-only and empty; the index reads
    // the last one (§20, Ben, 2026-12-14).
    let b = block(&note("tags: [a]\ntags: [b]\n"));
    assert!(
        b.props
            .iter()
            .all(|p| p.read_only == Some(ReadOnly::DuplicateKey))
    );
    assert!(b.props.iter().all(|p| p.value == Value::Empty));
    let values: Vec<_> = b.props.iter().map(|p| p.index.clone()).collect();
    assert_eq!(
        values,
        [
            Some((PropType::Tags, list(&["a"], ListStyle::Flow))),
            Some((PropType::Tags, list(&["b"], ListStyle::Flow)))
        ]
    );
}

#[test]
fn the_index_value_reads_scalars_the_way_the_index_always_did() {
    let iv = |yaml: &str| {
        let (key, value) = one(&note(&format!("aliases: {yaml}"))).index.unwrap();
        assert_eq!(key, PropType::Aliases);
        value
    };
    assert_eq!(iv("x y\n"), text("x y"));
    assert_eq!(iv("\"1.5\"\n"), text("1.5"));
    assert_eq!(iv("007\n"), text("7"));
    assert_eq!(iv("1.5\n"), Value::Empty, "a float isn't a string");
    assert_eq!(iv("true\n"), Value::Empty);
    assert_eq!(iv("'  '\n"), Value::Empty, "blank");
    assert_eq!(
        iv("[a, 1, true, '', [b], {c: d}]\n"),
        list(&["a", "1"], ListStyle::Flow)
    );
    assert_eq!(iv("{a: b}\n"), Value::Empty);
    // Read-only for editing, still read by the index.
    assert_eq!(iv("[a, # note\n  b]\n"), list(&["a", "b"], ListStyle::Flow));
    assert_eq!(iv("|\n  x\n  y\n"), text("x\ny\n"));
}

#[test]
fn only_tags_and_aliases_get_an_index_value() {
    let b = block(&note("k: [a]\n'tags': [b]\nAliases: c\n"));
    let keys: Vec<_> = b
        .props
        .iter()
        .map(|p| p.index.as_ref().map(|i| i.0))
        .collect();
    assert_eq!(keys, [None, Some(PropType::Tags), None]);
}

#[test]
fn an_alias_reads_as_the_node_it_names() {
    let b = block(&note("a: &x [p, q]\ntags: *x\n"));
    assert_eq!(
        b.props[1].index,
        Some((PropType::Tags, list(&["p", "q"], ListStyle::Flow)))
    );
}
