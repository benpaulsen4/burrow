//! The two front matter keys the index reads (PROP-01, LINK-04, LINK-01):
//! `aliases` and `tags`, taken from the properties `frontmatter::parse`
//! reads.

use crate::frontmatter::{self, Block, Parsed, PropType, Value};
use crate::tags::front_matter_tags;

/// What the index reads from a note's front matter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Front {
    pub aliases: Vec<String>,
    /// As written, without a leading `#`; purely numeric names are dropped
    /// (the inline tag grammar's rule).
    pub tags: Vec<String>,
}

/// One property of a note, as the index keeps it for the vault's property
/// names and values (PROP-04).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropUse {
    pub key: String,
    /// The type this note's value votes for. `None` for an empty or
    /// read-only value, which doesn't vote.
    pub vote: Option<PropType>,
    /// The distinct non-empty values as text, in file order (list items one
    /// by one). Empty for an empty or read-only value.
    pub values: Vec<String>,
}

/// The properties a note's front matter uses, one entry per distinct key
/// (a key given twice is read-only and so votes and offers nothing). A note
/// with no front matter, or front matter `frontmatter::parse` calls invalid,
/// yields nothing. `tags` and `aliases` vote for their special types.
pub fn properties(text: &str) -> Vec<PropUse> {
    properties_parsed(frontmatter::parse(text))
}

/// [`properties`] for front matter already parsed.
pub fn properties_parsed(parsed: Parsed) -> Vec<PropUse> {
    let Parsed::Block(block) = parsed else {
        return Vec::new();
    };
    let mut out: Vec<PropUse> = Vec::new();
    for prop in block.props {
        if out.iter().any(|u| u.key == prop.key) {
            continue;
        }
        let mut values: Vec<String> = Vec::new();
        let mut add = |s: &str| {
            if !s.is_empty() && !values.iter().any(|v| v == s) {
                values.push(s.to_string());
            }
        };
        let vote = if prop.read_only.is_some() {
            None
        } else {
            match &prop.value {
                Value::Empty => None,
                Value::Bool(b) => {
                    add(if *b { "true" } else { "false" });
                    Some(frontmatter::infer(&prop.value))
                }
                Value::Number(s) | Value::Text(s) => {
                    add(s);
                    Some(frontmatter::infer(&prop.value))
                }
                Value::List { items, .. } => {
                    items.iter().for_each(|i| add(i));
                    Some(frontmatter::infer(&prop.value))
                }
            }
        };
        let vote = vote.map(|v| PropType::special(&prop.key).unwrap_or(v));
        out.push(PropUse {
            key: prop.key,
            vote,
            values,
        });
    }
    out
}

/// Reads `aliases` and `tags`. A note with no front matter, or front matter
/// `frontmatter::parse` calls invalid (not a YAML map, invalid YAML, over
/// 64 KB or nested over 64 levels deep), yields nothing. A key given twice
/// keeps its last value, though the properties block shows it read-only.
///
/// - `aliases`: a list, or a single string (kept whole: an alias may hold
///   spaces).
/// - `tags`: a list, or a single string split on commas and whitespace (as
///   Obsidian reads `tags: a, b`), through `tags::front_matter_tags`.
pub fn read(text: &str) -> Front {
    read_parsed(&frontmatter::parse(text))
}

/// [`read`] for front matter already parsed.
pub fn read_parsed(parsed: &Parsed) -> Front {
    let Parsed::Block(block) = parsed else {
        return Front::default();
    };
    Front {
        aliases: match last_value(block, PropType::Aliases) {
            Some(Value::Text(s)) => vec![s.clone()],
            Some(Value::List { items, .. }) => items.clone(),
            _ => Vec::new(),
        },
        tags: last_value(block, PropType::Tags).map_or_else(Vec::new, front_matter_tags),
    }
}

/// What the index reads of `key`'s last occurrence.
fn last_value(block: &Block, key: PropType) -> Option<&Value> {
    block.props.iter().rev().find_map(|p| match &p.index {
        Some((k, value)) if *k == key => Some(value),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fm(body: &str) -> String {
        format!("---\n{body}\n---\n# Note\n")
    }

    fn uses(body: &str) -> Vec<(String, Option<PropType>, Vec<String>)> {
        properties(&fm(body))
            .into_iter()
            .map(|u| (u.key, u.vote, u.values))
            .collect()
    }

    #[test]
    fn properties_vote_and_list_values() {
        let u = uses("a: 1\nb: [x, y, x]\nc:\nd: true\ne: 2026-11-14\ntags: [t]\nf: hi");
        let keys: Vec<_> = u.iter().map(|u| u.0.as_str()).collect();
        assert_eq!(keys, ["a", "b", "c", "d", "e", "tags", "f"]);
        assert_eq!(u[0].1, Some(PropType::Number));
        assert_eq!(u[1].2, ["x", "y"], "distinct, in order");
        assert_eq!(u[2], ("c".into(), None, vec![]));
        assert_eq!(u[3].2, ["true"]);
        assert_eq!(u[4].1, Some(PropType::Date));
        assert_eq!(u[5].1, Some(PropType::Tags));
    }

    #[test]
    fn properties_read_only_and_duplicates_name_only() {
        let u = uses("k: 1\nn:\n  x: 1\nk: 2");
        assert_eq!(u[0], ("k".into(), None, vec![]));
        assert_eq!(u[1], ("n".into(), None, vec![]));
        assert_eq!(u.len(), 2, "a repeated key is one use");
    }

    #[test]
    fn properties_of_missing_or_invalid_front_matter_are_none() {
        assert!(properties("# Note\n").is_empty());
        assert!(properties(&fm("a: [unclosed\n  : : {")).is_empty());
        assert!(properties(&fm("- a\n- b")).is_empty());
    }

    #[test]
    fn lists_and_strings() {
        let f = read(&fm("aliases: [Foo, Bar baz]\ntags:\n  - a\n  - '#b/c'"));
        assert_eq!(f.aliases, ["Foo", "Bar baz"]);
        assert_eq!(f.tags, ["a", "b/c"]);
    }

    #[test]
    fn single_strings() {
        let f = read(&fm("aliases: Solo name\ntags: x, y z"));
        assert_eq!(f.aliases, ["Solo name"]);
        assert_eq!(f.tags, ["x", "y", "z"]);
    }

    #[test]
    fn numeric_and_blank_values() {
        let f = read(&fm("aliases: [2024, '', '  ']\ntags: [2024, v2, '#']"));
        assert_eq!(f.aliases, ["2024"]);
        assert_eq!(f.tags, ["v2"]);
    }

    #[test]
    fn other_keys_and_types_are_ignored() {
        let f = read(&fm("status: In progress\naliases: {a: b}\ntags: null"));
        assert_eq!(f, Front::default());
    }

    #[test]
    fn invalid_or_missing_front_matter_gives_nothing() {
        assert_eq!(read("# Just a note\n"), Front::default());
        assert_eq!(read(&fm("aliases: [unclosed\n  : : {")), Front::default());
        assert_eq!(read(&fm("- a\n- b")), Front::default());
        assert_eq!(
            read("---\naliases: [A]\n"),
            Front::default(),
            "never closed"
        );
        assert_eq!(read(""), Front::default());
    }

    #[test]
    fn deep_nesting_is_refused_without_overflowing_the_stack() {
        // `frontmatter::parse` walks the YAML recursively: on a 2 MiB stack
        // this aborts the process unless the nesting is refused first.
        let text = format!("---\n{}x\n---\n", "- ".repeat(20_000));
        let f = std::thread::Builder::new()
            .stack_size(2 << 20)
            .spawn(move || read(&text))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(f, Front::default());
        let flow = format!(
            "---\ntags: {}x{}\n---\n",
            "[".repeat(5000),
            "]".repeat(5000)
        );
        assert_eq!(read(&flow), Front::default());
        // Moderate nesting is fine.
        let ok = format!(
            "---\nx: {}1{}\naliases: [A]\n---\n",
            "[".repeat(30),
            "]".repeat(30)
        );
        assert_eq!(read(&ok).aliases, ["A"]);
    }

    #[test]
    fn oversized_front_matter_is_skipped() {
        let big = format!("---\naliases: [A]\nnotes: {}\n---\n", "x".repeat(70_000));
        assert_eq!(read(&big), Front::default());
    }

    #[test]
    fn duplicate_keys_keep_the_last() {
        let f = read(&fm("aliases: [A]\ntags: [one]\naliases: [B]"));
        assert_eq!(f.aliases, ["B"]);
        assert_eq!(f.tags, ["one"]);
    }

    #[test]
    fn bom_and_crlf() {
        let f = read("\u{feff}---\r\naliases: [A]\r\ntags: [t]\r\n---\r\nbody");
        assert_eq!(f.aliases, ["A"]);
        assert_eq!(f.tags, ["t"]);
    }

    #[test]
    fn a_duplicated_key_reads_as_its_last_occurrence_for_the_index() {
        // The properties block shows both occurrences read-only; the index
        // keeps reading the last (§20, Ben, 2026-12-14).
        let f = read(&fm("tags: [a]\ntags: [b]\naliases: [X]\naliases: [Y]"));
        assert_eq!(f.tags, ["b"]);
        assert_eq!(f.aliases, ["Y"]);
        let text = fm("tags: [a]\ntags: [b]");
        let Parsed::Block(block) = frontmatter::parse(&text) else {
            panic!("a block");
        };
        assert!(block.props.iter().all(|p| p.value == Value::Empty));
        // An empty last occurrence is the last occurrence.
        assert!(read(&fm("tags: [a]\ntags:")).tags.is_empty());
    }

    #[test]
    fn a_value_the_properties_block_cannot_edit_is_still_indexed() {
        let f = read(&fm("tags: [a, # why\n  b]\naliases: |\n  Long name\n"));
        assert_eq!(f.tags, ["a", "b"]);
        assert_eq!(f.aliases, ["Long name\n"]);
        let f = read(&fm("base: &t [x, y]\ntags: *t"));
        assert_eq!(f.tags, ["x", "y"]);
    }

    #[test]
    fn plain_scalars_read_as_yaml_core_schema_types() {
        let f = read(&fm(
            "aliases: [a, 1.5, true, null, 0x1F, 0o17, +5, 007, '1.5']",
        ));
        assert_eq!(f.aliases, ["a", "31", "15", "5", "7", "1.5"]);
    }

    #[test]
    fn a_str_tag_keeps_a_scalar_a_string() {
        assert_eq!(read(&fm("tags: !!str true")).tags, ["true"]);
        let f = read(&fm("aliases: [!!str true, !!str 1.5, !!str null]"));
        assert_eq!(f.aliases, ["true", "1.5", "null"]);
    }

    #[test]
    fn a_kept_newline_block_scalar_ends_as_the_old_reader_ended_it() {
        // The old reader parsed the lines without the block's final line
        // break, so a `+` scalar at the very end keeps one newline fewer
        // than the text as written holds (LINK-04). Anywhere but the end it
        // keeps all of them.
        assert_eq!(read(&fm("aliases: >+\n  Long\n\n")).aliases, ["Long\n\n"]);
        assert_eq!(read(&fm("aliases: |+\n  Long\n\n")).aliases, ["Long\n\n"]);
        assert_eq!(
            read(&fm("aliases:\n  - >+\n    Long\n\n")).aliases,
            ["Long\n\n"]
        );
        assert_eq!(
            read(&fm("aliases: >+\n  Long\n\nx: 1")).aliases,
            ["Long\n\n"]
        );
        assert_eq!(
            read("---\r\naliases: >+\r\n  Long\r\n\r\n\r\n---\r\n").aliases,
            ["Long\n\n"]
        );
        // Indicators in either order; a comment or a key can't fool the header.
        for body in [
            "aliases: >2+\n  Long\n\n",
            "aliases: |+2\n  Long\n\n",
            "\"a>+\": x\naliases: >+ # >-\n  Long\n\n",
        ] {
            assert_eq!(read(&fm(body)).aliases, ["Long\n\n"], "{body:?}");
        }
        assert_eq!(read(&fm("aliases: > # >+\n  Long\n\n")).aliases, ["Long\n"]);
        assert_eq!(
            read(&fm("\"a>+\": >-\naliases: >-\n  Long\n\n")).aliases,
            ["Long"]
        );
        // Other chomping is the same either way.
        assert_eq!(read(&fm("aliases: >\n  Long\n\n")).aliases, ["Long\n"]);
        assert_eq!(read(&fm("aliases: |-\n  Long\n\n")).aliases, ["Long"]);
    }

    #[test]
    fn core_schema_tags_read_as_their_type() {
        // `!!int` reads a decimal only; `!!float`, `!!bool` and `!!null`
        // aren't strings; a value its tag can't read is nothing.
        let f = read(&fm(
            "aliases: [!!float 5, !!int 0x1F, !!bool foo, !!int +5, !!null x]",
        ));
        assert_eq!(f.aliases, ["5"]);
    }

    #[test]
    fn a_custom_tag_gives_nothing() {
        assert_eq!(read(&fm("tags: !custom [a, b]")).tags, Vec::<String>::new());
        assert_eq!(
            read(&fm("aliases: !custom A")).aliases,
            Vec::<String>::new()
        );
        let f = read(&fm("aliases: [A, !custom B, !custom [C]]
!custom tags: [t]"));
        assert_eq!(f.aliases, ["A"]);
        assert!(f.tags.is_empty(), "a key with a custom tag isn't `tags`");
    }

    #[test]
    fn an_integer_too_big_stays_a_string() {
        // A decimal too big reads as a float, which isn't a string.
        let f = read(&fm("aliases: [0xFFFFFFFFFFFFFFFFFF, 99999999999999999999]"));
        assert_eq!(f.aliases, ["0xFFFFFFFFFFFFFFFFFF"]);
    }

    #[test]
    fn plain_scalars_read_as_saphyr_read_them() {
        let f = read(&fm(
            "aliases: [-0x1F, 0x-1, +0x1, 1_000, 0b101, inf, .inf, 1e3, '', ~, Null, TRUE, -7]",
        ));
        assert_eq!(
            f.aliases,
            ["-0x1F", "0x-1", "+0x1", "1_000", "0b101", "inf", "-7"]
        );
        assert_eq!(read(&fm("!!str tags: [a]")).tags, ["a"]);
    }

    #[test]
    fn an_alias_key_names_the_key_it_resolves_to() {
        let f = read(&fm("k: &t tags
*t : [a]"));
        assert_eq!(f.tags, ["a"]);
    }

    #[test]
    fn alias_expansion_past_the_budget_gives_nothing() {
        // As saphyr's loader did: past 100,000 alias-made nodes it gave up.
        let items = vec!["x"; 10_000].join(",");
        let aliases = vec!["*a"; 10_000].join(",");
        let text = fm(&format!(
            "a: &a [{items}]
tags: [A]
b: [{aliases}]"
        ));
        assert!(text.len() < 64 * 1024);
        assert_eq!(read(&text), Front::default());
        // Under the budget, aliases expand.
        let text = fm(&format!(
            "a: &a [{items}]
b: [{}]
tags: [A]",
            ["*a"; 9].join(",")
        ));
        assert_eq!(read(&text).tags, ["A"]);
        let text = fm("a: &a [x, y]
tags: [*a, *a]
aliases: *a");
        assert_eq!(read(&text).aliases, ["x", "y"]);
        assert!(read(&text).tags.is_empty(), "a list in a list is not a tag");
    }

    #[test]
    fn index_values_past_a_mebibyte_give_nothing() {
        let aliases = vec!["*a"; 1000].join(",");
        let text = fm(&format!(
            "a: &a {}
aliases: [{aliases}]",
            "x".repeat(2000)
        ));
        assert_eq!(read(&text), Front::default());
        let aliases = vec!["*a"; 100].join(",");
        let text = fm(&format!(
            "a: &a {}
aliases: [{aliases}]",
            "x".repeat(2000)
        ));
        assert_eq!(read(&text).aliases.len(), 100);
    }

    #[test]
    fn front_matter_the_block_reader_refuses_is_not_indexed() {
        // Valid YAML that `frontmatter::parse` refuses (PROP-05/06): the one
        // reader reads no tags or aliases from it, as the properties block
        // shows it as unreadable.
        for body in ["{tags: [a]}", "tags: [a]\n...", "tags:\t[a]"] {
            assert_eq!(read(&fm(body)), Front::default(), "{body:?}");
        }
    }
}
