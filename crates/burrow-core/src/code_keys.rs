//! Tab and Shift+Tab inside a fenced code block (Ben, 2026-12-01: B3).
//! Tab indents by four spaces, never a tab character; Shift+Tab takes up
//! to four leading spaces (or one leading tab) off each line. Pure text in,
//! [`LineSplice`]s out; the editor applies them as one undo step.
//!
//! A block inside a list item or a quote has a container prefix on every
//! line (the item's indentation, the `> ` markers): the code starts after
//! it. Indenting and outdenting happen after that prefix and never touch
//! it, so the block stays in its container ([`prefix_len`]).

use crate::edit::LineSplice;

/// The indent one Tab adds in code.
pub const CODE_INDENT: &str = "    ";

/// The byte column where the fence's characters start on its line: the
/// container prefix before it (`- `, `  `, `> `), if any.
pub fn fence_col(fence_line: &str) -> usize {
    match (fence_line.find("```"), fence_line.find("~~~")) {
        (Some(b), Some(t)) => b.min(t),
        (b, t) => b.or(t).unwrap_or(0),
    }
}

/// The container prefix of a code line in the block opened by
/// `fence_line`, in bytes: the run of spaces, tabs and `>` at its start,
/// up to the fence's own column. A list item's code lines are indented to
/// the fence's column; a quote's lines repeat its `>` markers.
pub fn prefix_len(fence_line: &str, line: &str) -> usize {
    let run = line
        .bytes()
        .take_while(|b| matches!(b, b' ' | b'\t' | b'>'))
        .count();
    run.min(fence_col(fence_line))
}

/// Tab over code lines (a selection over several): four spaces after each
/// line's container prefix (`prefixes[k]` bytes), on each line with code.
pub fn indent(lines: &[&str], prefixes: &[usize]) -> Vec<LineSplice> {
    lines
        .iter()
        .enumerate()
        .filter_map(|(k, l)| {
            let p = prefix_of(l, prefixes, k);
            (!l[p..].trim().is_empty()).then(|| LineSplice {
                line: k,
                range: p..p,
                text: CODE_INDENT.into(),
            })
        })
        .collect()
}

/// Shift+Tab over code lines: each line loses, after its container prefix,
/// one tab or up to four spaces. Empty when no line has any.
pub fn outdent(lines: &[&str], prefixes: &[usize]) -> Vec<LineSplice> {
    lines
        .iter()
        .enumerate()
        .filter_map(|(k, l)| {
            let p = prefix_of(l, prefixes, k);
            let rest = &l[p..];
            let n = if rest.starts_with('\t') {
                1
            } else {
                rest.bytes()
                    .take(CODE_INDENT.len())
                    .take_while(|&b| b == b' ')
                    .count()
            };
            (n > 0).then(|| LineSplice {
                line: k,
                range: p..p + n,
                text: String::new(),
            })
        })
        .collect()
}

/// Line `k`'s prefix, clamped to the line and to a character boundary.
fn prefix_of(line: &str, prefixes: &[usize], k: usize) -> usize {
    let mut p = prefixes.get(k).copied().unwrap_or(0).min(line.len());
    while !line.is_char_boundary(p) {
        p -= 1;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(lines: &[&str], splices: &[LineSplice]) -> Vec<String> {
        let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        for s in splices.iter().rev() {
            out[s.line].replace_range(s.range.clone(), &s.text);
        }
        out
    }

    fn prefixes(fence: &str, lines: &[&str]) -> Vec<usize> {
        lines.iter().map(|l| prefix_len(fence, l)).collect()
    }

    #[test]
    fn tab_indents_each_line_by_four_spaces() {
        let lines = ["fn f() {", "x();", "", "}"];
        assert_eq!(
            apply(&lines, &indent(&lines, &[0; 4])),
            ["    fn f() {", "    x();", "", "    }"]
        );
    }

    #[test]
    fn shift_tab_takes_up_to_four_spaces_or_one_tab() {
        let lines = ["      six", "  two", "\ttab", "none", "\t  mixed"];
        assert_eq!(
            apply(&lines, &outdent(&lines, &[0; 5])),
            ["  six", "two", "tab", "none", "  mixed"]
        );
        assert!(outdent(&["none", ""], &[0, 0]).is_empty());
    }

    #[test]
    fn the_prefix_is_the_fence_column_or_less() {
        assert_eq!(fence_col("```js"), 0);
        assert_eq!(fence_col("  ```"), 2);
        assert_eq!(fence_col("- ~~~py"), 2);
        assert_eq!(fence_col("> > ```"), 4);
        assert_eq!(prefix_len("  ```", "      a"), 2);
        assert_eq!(prefix_len("  ```", "a"), 0);
        assert_eq!(prefix_len("> ```", ">     b"), 2);
        assert_eq!(prefix_len("> ```", ">a"), 1);
        assert_eq!(prefix_len("```", "    a"), 0);
    }

    /// Review I1: Shift+Tab on `  a` in `- x\n\n  ```\n  a\n  ```` must not
    /// take the list item's indentation, or the block leaves the list (and
    /// its closing fence opens a new one).
    #[test]
    fn a_list_items_indentation_is_kept() {
        let lines = ["  a", "      b"];
        let p = prefixes("  ```", &lines);
        assert_eq!(apply(&lines, &outdent(&lines, &p)), ["  a", "  b"]);
        // A selection over both lines, in the list.
        assert_eq!(
            apply(&lines, &indent(&lines, &p)),
            ["      a", "          b"]
        );
    }

    /// Review I1: Tab over `> a` / `> b` in a quoted block must indent after
    /// the `> `, or the lines stop being quoted.
    #[test]
    fn a_quotes_markers_are_kept() {
        let lines = ["> a", ">     b", "> "];
        let p = prefixes("> ```", &lines);
        assert_eq!(
            apply(&lines, &indent(&lines, &p)),
            [
                format!("> {CODE_INDENT}a"),
                format!("> {CODE_INDENT}    b"),
                "> ".to_string()
            ]
        );
        assert_eq!(apply(&lines, &outdent(&lines, &p)), ["> a", "> b", "> "]);
        // A quote in a list item.
        let lines = ["  >     x"];
        let p = prefixes("- > ```", &lines);
        assert_eq!(apply(&lines, &outdent(&lines, &p)), ["  > x"]);
    }

    #[test]
    fn text_after_the_prefix_may_be_multibyte() {
        let lines = ["    é = 1", "  ж"];
        assert_eq!(apply(&lines, &outdent(&lines, &[0, 0])), ["é = 1", "ж"]);
        assert_eq!(
            apply(&lines, &indent(&lines, &[0, 9])),
            ["        é = 1", "  ж"]
        );
    }
}
