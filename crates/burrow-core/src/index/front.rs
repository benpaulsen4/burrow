//! The two front matter keys the index reads (PROP-01, LINK-04, LINK-01):
//! `aliases` and `tags`.
//!
//! The YAML reader is `saphyr`: a maintained pure-Rust YAML 1.2 parser
//! (the successor to `yaml-rust2`, same author). It returns errors instead
//! of panicking, and its parser exposes source positions (markers), which
//! milestone 5's surgical property edits will need. A serde crate would hide
//! both.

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
