//! Where a note uses a tag (NAV-06, LINK-04): the lines behind the tag
//! filter. Which notes carry a tag is `Index::notes_with_tag`; this finds
//! the uses inside one note's text.

use crate::edit::{Prefix, prefix};
use crate::frontmatter::Value;
use crate::index::{SNIPPET_CONTEXT, SNIPPET_MAX, front};
use crate::markdown::{self, Src};
use crate::title::fold;
use std::ops::Range;

/// Where a note uses a tag (NAV-06, C3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagLine {
    /// 0-based line in the note's text.
    pub line: i32,
    /// The tag's byte range in that line (with its `#` for a body tag; the
    /// item for a front-matter `tags` entry).
    pub range: Range<usize>,
    /// The line as plain text for the filter's snippet: trimmed, list and
    /// task markers and heading `#`s dropped, every tag occurrence of the
    /// filtered tag removed, runs of spaces collapsed; cut like
    /// `index::Backlink` snippets. Empty for a front-matter `tags` entry.
    pub snippet: String,
    /// True for a front-matter `tags` entry.
    pub in_front_matter: bool,
}

/// What two spellings of a tag share when they are the same tag (LINK-04):
/// without its `#` and a trailing `/`, case-folded and in NFC, as the index
/// compares them.
pub fn tag_key(tag: &str) -> String {
    fold(tag.trim_start_matches('#').trim_end_matches('/'))
}

/// The tag names a front-matter `tags` value holds (LINK-04, PROP-01): every
/// item and a scalar split on commas and whitespace, a leading `#` stripped,
/// empty and all-digit names dropped. The index and the properties block's
/// chips both read a `tags` value through this.
pub fn front_matter_tags(value: &Value) -> Vec<String> {
    match value {
        Value::Text(s) => tag_names([s.as_str()]),
        Value::Number(n) if n.parse::<i64>().is_ok() => tag_names([n.as_str()]),
        Value::List { items, .. } => tag_names(items.iter().map(String::as_str)),
        _ => Vec::new(),
    }
}

/// The items a front-matter `tags` value is written as once its shown names
/// become `names` (a chip added or removed). An item that loses no name is
/// kept exactly as written. An item that loses a name is rewritten without
/// that word and the separator beside it, keeping its other words (and
/// separators) as written, and is dropped only if no word is left. Of a
/// repeated name only as many items lose it as chips were removed. Names that
/// no item holds are appended as new items. Items that name no tag (such as
/// `2024`) stay.
pub fn written_after_edit(value: &Value, names: &[String]) -> Vec<String> {
    let items: Vec<String> = match value {
        Value::Text(s) => vec![s.clone()],
        Value::Number(n) => vec![n.clone()],
        Value::List { items, .. } => items.clone(),
        _ => Vec::new(),
    };
    // Which shown names the new list still has (one for one), and so which
    // went and which are new.
    let mut gone: Vec<String> = tag_names(items.iter().map(String::as_str));
    let mut added = Vec::new();
    for n in names {
        match gone.iter().position(|g| g == n) {
            Some(at) => {
                gone.remove(at);
            }
            None => added.push(n.clone()),
        }
    }
    let mut out = Vec::new();
    for item in &items {
        if gone.is_empty() || tag_names([item.as_str()]).is_empty() {
            out.push(item.clone());
            continue;
        }
        let edited = without_names(item, &mut gone);
        if !edited.trim().is_empty() {
            out.push(edited);
        }
    }
    out.extend(added);
    out
}

/// `item` without the words that name a tag in `gone` (each entry used once,
/// and taken out of `gone`), with the separator beside each removed word.
fn without_names(item: &str, gone: &mut Vec<String>) -> String {
    let is_sep = |c: char| c == ',' || c.is_whitespace();
    let mut words: Vec<&str> = Vec::new();
    let mut seps: Vec<&str> = Vec::new();
    let lead = item.len() - item.trim_start_matches(is_sep).len();
    let mut rest = &item[lead..];
    while !rest.is_empty() {
        let end = rest.find(is_sep).unwrap_or(rest.len());
        words.push(&rest[..end]);
        rest = &rest[end..];
        let sep_end = rest.len() - rest.trim_start_matches(is_sep).len();
        seps.push(&rest[..sep_end]);
        rest = &rest[sep_end..];
    }
    // `seps[k]` follows `words[k]`; the last is the trailing one.
    let mut k = 0;
    while k < words.len() {
        let name = words[k].trim_start_matches('#');
        let at = (!name.is_empty())
            .then(|| gone.iter().position(|g| g == name))
            .flatten();
        let Some(at) = at else {
            k += 1;
            continue;
        };
        gone.remove(at);
        words.remove(k);
        if k == words.len() && k > 0 {
            // The last word went: its predecessor's separator goes with it,
            // and the trailing one stays.
            let trailing = seps.remove(k);
            seps[k - 1] = trailing;
        } else {
            seps.remove(k);
        }
    }
    let mut out = item[..lead].to_string();
    for (w, sep) in words.iter().zip(&seps) {
        out.push_str(w);
        out.push_str(sep);
    }
    out
}

/// [`front_matter_tags`] for items already read out of the YAML.
pub fn tag_names<'a>(items: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    items
        .into_iter()
        .flat_map(|s| s.split(|c: char| c == ',' || c.is_whitespace()))
        .map(|t| t.trim_start_matches('#'))
        .filter(|t| !t.is_empty() && !t.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_string)
        .collect()
}

/// Whether `name` is the already folded `wanted` or nested under it.
pub(crate) fn tag_is_under(name: &str, wanted: &str) -> bool {
    let name = fold(name.trim_end_matches('/'));
    !wanted.is_empty()
        && (name == wanted
            || name
                .strip_prefix(wanted)
                .is_some_and(|rest| rest.starts_with('/')))
}

/// Every use of `tag` (or a tag nested under it) in `text`, in line order:
/// front-matter `tags` items first, then body tags as the parser finds them
/// (`markdown::parse(text).tags`, so code, links and the like never count).
pub fn tag_lines(text: &str, tag: &str) -> Vec<TagLine> {
    let wanted = fold(tag.trim_start_matches('#').trim_end_matches('/'));
    if wanted.is_empty() {
        return Vec::new();
    }
    let model = markdown::parse(text);
    let src = Src::new(text);
    let mut out = front_matter_uses(&src, &model, text, &wanted);

    for t in model.tags.iter().filter(|t| tag_is_under(&t.name, &wanted)) {
        let line = t.range.start.line;
        let range = t.range.start.col.max(0) as usize..t.range.end.col.max(0) as usize;
        let same_line: Vec<Range<usize>> = model
            .tags
            .iter()
            .filter(|o| o.range.start.line == line && tag_is_under(&o.name, &wanted))
            .map(|o| o.range.start.col.max(0) as usize..o.range.end.col.max(0) as usize)
            .collect();
        out.push(TagLine {
            line,
            range,
            snippet: snippet(src.line(line), &same_line),
            in_front_matter: false,
        });
    }
    out
}

/// The matching items of the front matter's `tags` property, read as the
/// index reads them, each found on its line.
fn front_matter_uses(src: &Src, model: &markdown::Model, text: &str, wanted: &str) -> Vec<TagLine> {
    let Some(block) = model.front_matter else {
        return Vec::new();
    };
    let items = front::read(text).tags;
    let last = block.end.line.min(src.line_count());
    let mut out = Vec::new();
    // Items sit after the `tags` key, in order: search forward from there.
    let mut line = (1..last)
        .find(|&l| src.line(l).trim_start().starts_with("tags"))
        .unwrap_or(1);
    // Past the key itself, so an item named `a` isn't found inside `tags`.
    let mut col = src.line(line).find(':').map_or(0, |c| c + 1);
    for item in items.iter().filter(|i| tag_is_under(i, wanted)) {
        let found = loop {
            if line >= last {
                break None;
            }
            match find_item(src.line(line), col, item) {
                Some(at) => break Some(at),
                None => {
                    line += 1;
                    col = 0;
                }
            }
        };
        let Some(start) = found else { break };
        col = start + item.len();
        out.push(TagLine {
            line,
            range: start..col,
            snippet: String::new(),
            in_front_matter: true,
        });
    }
    out
}

/// `item` in `line` at or after `from`, as a whole word: `a` isn't found in
/// `ab` or `b/a`.
fn find_item(line: &str, from: usize, item: &str) -> Option<usize> {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/');
    let mut at = from;
    while let Some(i) = line[at..].find(item) {
        let start = at + i;
        let end = start + item.len();
        let before = line[..start].chars().next_back();
        let after = line[end..].chars().next();
        if !before.is_some_and(word) && !after.is_some_and(word) {
            return Some(start);
        }
        at = start + line[start..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// The line without its list, task and heading markers, with `remove` (byte
/// ranges in `line`) taken out, spaces collapsed, cut around the first
/// removal.
fn snippet(line: &str, remove: &[Range<usize>]) -> String {
    let mut start = line.len() - line.trim_start().len();
    loop {
        let rest = &line[start..];
        let skip = match prefix(rest) {
            Prefix {
                quote: 0,
                item: Some(item),
                ..
            } => item.content,
            _ => heading_len(rest),
        };
        if skip == 0 {
            break;
        }
        start += skip;
        start += line[start..].len() - line[start..].trim_start().len();
    }
    let end = line.trim_end().len().max(start);

    let mut out = String::new();
    let mut anchor = None;
    let push = |out: &mut String, s: &str| {
        for c in s.chars() {
            if c.is_whitespace() {
                if !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
            } else {
                out.push(c);
            }
        }
    };
    let mut at = start;
    let mut removals: Vec<&Range<usize>> = remove.iter().filter(|r| r.start >= start).collect();
    removals.sort_by_key(|r| r.start);
    for r in removals {
        if r.start < at {
            continue;
        }
        push(&mut out, &line[at..r.start.min(end)]);
        anchor.get_or_insert(out.len());
        at = r.end;
    }
    if at < end {
        push(&mut out, &line[at..end]);
    }
    let text = out.trim_end();
    let anchor = anchor.unwrap_or(0).min(text.len());
    if text.len() <= SNIPPET_MAX {
        return text.to_string();
    }
    let mut from = anchor.saturating_sub(SNIPPET_CONTEXT);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let mut to = (anchor + SNIPPET_CONTEXT).min(text.len());
    while !text.is_char_boundary(to) {
        to -= 1;
    }
    let lead = if from > 0 { "…" } else { "" };
    let trail = if to < text.len() { "…" } else { "" };
    format!("{lead}{}{trail}", &text[from..to])
}

/// The length of a heading's `#`s at the start of `s` (0 when there is
/// none), not counting the space after them. List and task markers are
/// `edit::prefix`'s.
fn heading_len(s: &str) -> usize {
    let b = s.as_bytes();
    let hashes = b.iter().take_while(|&&c| c == b'#').count();
    if (1..=6).contains(&hashes) && b.get(hashes) == Some(&b' ') {
        hashes
    } else {
        0
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_tag_key_ignores_case_hash_trailing_slash_and_normal_form() {
        assert_eq!(tag_key("#Homelab/"), tag_key("homelab"));
        // "café" typed decomposed (NFD) is the composed tag.
        assert_eq!(tag_key("cafe\u{301}"), tag_key("Café"));
        assert_ne!(tag_key("a/b"), tag_key("a"));
    }

    use super::*;
    use crate::frontmatter::{Parsed, parse};

    #[test]
    fn a_front_matter_tags_value_splits_one_way_for_chips_and_index() {
        let text = "---\ntags: [a b, \"#c\", 2024]\n---\n";
        let Parsed::Block(block) = parse(text) else {
            panic!("a block");
        };
        let from_value = front_matter_tags(&block.props[0].value);
        assert_eq!(from_value, ["a", "b", "c"]);
        assert_eq!(front::read(text).tags, from_value);
        // A scalar splits on commas and whitespace too.
        let text = "---\ntags: \"x, #y z\"\n---\n";
        let Parsed::Block(block) = parse(text) else {
            panic!("a block");
        };
        assert_eq!(front_matter_tags(&block.props[0].value), ["x", "y", "z"]);
        assert_eq!(front::read(text).tags, ["x", "y", "z"]);
    }

    fn written(yaml_value: &str) -> Value {
        let text = format!("---\ntags: {yaml_value}\n---\n");
        let Parsed::Block(block) = parse(&text) else {
            panic!("a block");
        };
        block.props[0].value.clone()
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn adding_a_tag_leaves_the_written_items_alone() {
        let v = written("[a, \"#b\", 2024, \"[[My note]]\"]");
        let shown = front_matter_tags(&v);
        assert_eq!(shown, ["a", "b", "[[My", "note]]"]);
        let mut after = shown.clone();
        after.push("new".into());
        assert_eq!(
            written_after_edit(&v, &after),
            ["a", "#b", "2024", "[[My note]]", "new"]
        );
    }

    #[test]
    fn removing_a_tag_touches_only_its_item() {
        let v = written("[a b, c]");
        assert_eq!(written_after_edit(&v, &names(&["a", "c"])), ["a", "c"]);
        // A whole-item tag removes just that item.
        let v = written("[a, \"#b\", 2024, c]");
        assert_eq!(
            written_after_edit(&v, &names(&["a", "c"])),
            ["a", "2024", "c"]
        );
        // Several names in one item keep their other words as written.
        let v = written("\"x, #y z\"");
        assert_eq!(written_after_edit(&v, &names(&["x", "z"])), ["x, z"]);
        // Nothing changed: nothing rewritten.
        let v = written("[\"#a\", 7]");
        assert_eq!(written_after_edit(&v, &names(&["a"])), ["#a", "7"]);
    }

    #[test]
    fn removing_a_name_keeps_the_items_other_words_and_separators() {
        // Non-name words stay; an item with nothing left goes.
        let v = written("[\"2024 b\", c]");
        assert_eq!(written_after_edit(&v, &names(&["c"])), ["2024", "c"]);
        let v = written("[\"#b\", c]");
        assert_eq!(written_after_edit(&v, &names(&["c"])), ["c"]);
        // The item's own separators stay.
        let v = written("\"a, b, c\"");
        assert_eq!(written_after_edit(&v, &names(&["a", "c"])), ["a, c"]);
        assert_eq!(written_after_edit(&v, &names(&["b", "c"])), ["b, c"]);
        assert_eq!(written_after_edit(&v, &names(&["a", "b"])), ["a, b"]);
        let v = written("\"a  b\"");
        assert_eq!(written_after_edit(&v, &names(&["a"])), ["a"]);
        // One chip removed of a repeated name takes one item.
        let v = written("[a, a]");
        assert_eq!(written_after_edit(&v, &names(&["a"])), ["a"]);
        let v = written("[a, \"#a\", b]");
        assert_eq!(written_after_edit(&v, &names(&["a", "b"])), ["#a", "b"]);
    }

    fn lines(text: &str, tag: &str) -> Vec<(i32, String, bool)> {
        tag_lines(text, tag)
            .into_iter()
            .map(|t| (t.line, t.snippet, t.in_front_matter))
            .collect()
    }

    #[test]
    fn nesting_case_and_leading_hash() {
        let text = "#a one\n#a/b two\n#ab three\n#A four\n";
        let got: Vec<i32> = tag_lines(text, "a").iter().map(|t| t.line).collect();
        assert_eq!(got, [0, 1, 3]);
        assert_eq!(tag_lines(text, "#A"), tag_lines(text, "a"));
        let nested: Vec<i32> = tag_lines(text, "a/b").iter().map(|t| t.line).collect();
        assert_eq!(nested, [1]);
        assert!(tag_lines(text, "").is_empty());
        assert!(tag_lines(text, "#").is_empty());
    }

    #[test]
    fn range_covers_the_tag_with_its_hash() {
        let t = &tag_lines("see #proj/x now", "proj")[0];
        assert_eq!((t.line, t.range.clone()), (0, 4..11));
        assert!(!t.in_front_matter);
    }

    #[test]
    fn front_matter_only() {
        let text = "---\ntags:\n  - work\n  - Home\n---\nbody\n";
        let got = tag_lines(text, "home");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].line, 3);
        assert_eq!(&"  - Home"[got[0].range.clone()], "Home");
        assert_eq!(got[0].snippet, "");
        assert!(got[0].in_front_matter);
    }

    #[test]
    fn front_matter_single_string_and_flow_list() {
        let text = "---\ntags: a, b/c d\n---\n";
        let got = tag_lines(text, "b");
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].line, got[0].range.clone()), (1, 9..12));
        let text = "---\ntags: [x, a, a/z]\n---\n";
        let got: Vec<_> = tag_lines(text, "a")
            .iter()
            .map(|t| t.range.clone())
            .collect();
        assert_eq!(got, [10..11, 13..16]);
        let text = "---\ntags: [ab, a]\n---\n";
        assert_eq!(tag_lines(text, "a")[0].range, 11..12);
    }

    #[test]
    fn both_places_front_matter_first() {
        let text = "---\ntags: [a]\n---\nlater #a here\n";
        assert_eq!(
            lines(text, "a"),
            [(1, String::new(), true), (3, "later here".into(), false)]
        );
    }

    #[test]
    fn code_and_links_do_not_count() {
        let text = "`#a` and\n\n```\n#a\n```\n\n[x](#a)\n";
        assert!(tag_lines(text, "a").is_empty());
    }

    #[test]
    fn several_on_one_line_each_get_a_line_and_the_snippet_drops_them_all() {
        let got = tag_lines("buy #a milk #a/b and #c eggs", "a");
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].range, 4..6);
        assert_eq!(got[1].range, 12..16);
        for t in &got {
            assert_eq!(t.snippet, "buy milk and #c eggs");
        }
    }

    #[test]
    fn markers_are_stripped() {
        for (line, want) in [
            ("- item #a here", "item here"),
            ("  * item #a", "item"),
            ("12. item #a", "item"),
            ("- [ ] todo #a", "todo"),
            ("- [x] done #a", "done"),
            ("## Heading #a", "Heading"),
            ("#a starts the line", "starts the line"),
            ("   padded   #a   text   ", "padded text"),
            // The editor's list rule: a tab after the marker, an empty
            // item's box; but an over-long number or a bare box is text.
            ("-\titem #a", "item"),
            ("1.\titem #a", "item"),
            ("-  item #a", "item"),
            ("1234567890. item #a", "1234567890. item"),
            ("[ ] item #a", "[ ] item"),
        ] {
            assert_eq!(lines(line, "a"), [(0, want.to_string(), false)], "{line}");
        }
    }

    #[test]
    fn a_long_line_is_cut_around_the_tag() {
        let text = format!("{} #a {}", "x".repeat(400), "y".repeat(400));
        let s = &tag_lines(&text, "a")[0].snippet;
        assert!(s.starts_with('…') && s.ends_with('…'));
        assert!(s.contains("x x") || s.contains("x y") || s.contains("x"));
        assert!(s.len() < SNIPPET_MAX);
        let short = format!("{} #a", "é".repeat(350));
        let s = &tag_lines(&short, "a")[0].snippet;
        assert!(s.starts_with('…') && !s.ends_with('…'));
    }
}
