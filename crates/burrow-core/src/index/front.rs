//! The two front matter keys the index reads (PROP-01, LINK-04, LINK-01):
//! `aliases` and `tags`.
//!
//! The YAML reader is `saphyr`: a maintained pure-Rust YAML 1.2 parser
//! (the successor to `yaml-rust2`, same author). It returns errors instead
//! of panicking, and its parser exposes source positions (markers), which
//! milestone 5's surgical property edits will need. A serde crate would hide
//! both.

use crate::frontmatter::{self, Parsed, PropType, Value};
use crate::markdown::{Src, front_matter_close};
use saphyr::{Yaml, YamlLoader};
use saphyr_parser::{Event, Parser};

/// Front matter bigger than this reads as none.
const MAX_FRONT_BYTES: usize = 64 * 1024;
/// Deeper nesting than this reads as none: saphyr's loader recurses once per
/// level, so a hostile note could overflow a worker's stack.
const MAX_DEPTH: usize = 64;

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
    let Parsed::Block(block) = frontmatter::parse(text) else {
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

/// Reads `aliases` and `tags`. A note with no front matter, front matter that
/// isn't a YAML map, invalid YAML, over 64 KB or nested over 64 levels deep,
/// yields nothing. A key given twice keeps its last value.
///
/// - `aliases`: a list, or a single string (kept whole: an alias may hold
///   spaces).
/// - `tags`: a list, or a single string split on commas and whitespace (as
///   Obsidian reads `tags: a, b`).
pub fn read(text: &str) -> Front {
    let src = Src::new(text);
    let Some(close) = front_matter_close(&src) else {
        return Front::default();
    };
    let yaml = (1..close)
        .map(|l| src.line(l))
        .collect::<Vec<_>>()
        .join("\n");
    if yaml.len() > MAX_FRONT_BYTES || too_deep(&yaml) {
        return Front::default();
    }
    let mut loader = YamlLoader::<Yaml>::default();
    loader.allow_duplicate_keys(true);
    if Parser::new_from_str(&yaml).load(&mut loader, true).is_err() || loader.error().is_some() {
        return Front::default();
    }
    let docs = loader.into_documents();
    let Some(doc) = docs.first() else {
        return Front::default();
    };
    if !doc.is_mapping() {
        return Front::default();
    }
    let aliases = doc
        .as_mapping_get("aliases")
        .map(|v| strings(v, false))
        .unwrap_or_default();
    let tags = doc
        .as_mapping_get("tags")
        .map(|v| strings(v, true))
        .unwrap_or_default()
        .into_iter()
        .map(|t| t.trim_start_matches('#').to_string())
        .filter(|t| !t.is_empty() && !t.chars().all(|c| c.is_ascii_digit()))
        .collect();
    Front { aliases, tags }
}

/// Whether the YAML nests deeper than `MAX_DEPTH` (or fails to parse), found
/// from the parser's events, which don't recurse.
fn too_deep(yaml: &str) -> bool {
    let mut depth = 0usize;
    for event in Parser::new_from_str(yaml) {
        match event {
            Ok((Event::SequenceStart(..) | Event::MappingStart(..), _)) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return true;
                }
            }
            Ok((Event::SequenceEnd | Event::MappingEnd, _)) => depth = depth.saturating_sub(1),
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

/// A scalar or a list of scalars, as strings. `split` splits each scalar on
/// commas and whitespace.
fn strings(v: &Yaml, split: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |item: &Yaml| {
        let Some(s) = scalar(item) else { return };
        if split {
            out.extend(
                s.split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|p| !p.is_empty())
                    .map(str::to_string),
            );
        } else if !s.trim().is_empty() {
            out.push(s);
        }
    };
    match v.as_sequence() {
        Some(items) => items.iter().for_each(&mut add),
        None => add(v),
    }
    out
}

fn scalar(v: &Yaml) -> Option<String> {
    if let Some(s) = v.as_str() {
        Some(s.to_string())
    } else {
        v.as_integer().map(|i| i.to_string())
    }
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
        // saphyr's loader recurses: on a 2 MiB stack this aborts the process
        // unless `read` refuses the nesting first.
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
}
