//! Tab and Shift+Tab inside a fenced code block (Ben, 2026-12-01: B3).
//! Tab indents by four spaces, never a tab character; Shift+Tab takes up
//! to four leading spaces (or one leading tab) off each line. Pure text in,
//! [`LineSplice`]s out; the editor applies them as one undo step.

use crate::edit::LineSplice;

/// The indent one Tab adds in code.
pub const CODE_INDENT: &str = "    ";

/// Tab over lines `first..=last` (a selection over several lines): four
/// spaces at the start of each line that isn't blank.
pub fn indent(lines: &[&str], first: usize, last: usize) -> Vec<LineSplice> {
    span(lines, first, last)
        .filter(|&k| !lines[k].trim().is_empty())
        .map(|k| LineSplice {
            line: k,
            range: 0..0,
            text: CODE_INDENT.into(),
        })
        .collect()
}

/// Shift+Tab over lines `first..=last`: each line loses one leading tab, or
/// up to four leading spaces. Empty when no line has any.
pub fn outdent(lines: &[&str], first: usize, last: usize) -> Vec<LineSplice> {
    span(lines, first, last)
        .filter_map(|k| {
            let l = lines[k];
            let n = if l.starts_with('\t') {
                1
            } else {
                l.bytes()
                    .take(CODE_INDENT.len())
                    .take_while(|&b| b == b' ')
                    .count()
            };
            (n > 0).then(|| LineSplice {
                line: k,
                range: 0..n,
                text: String::new(),
            })
        })
        .collect()
}

/// Lines `first..=last`, clamped to `lines`.
fn span(lines: &[&str], first: usize, last: usize) -> std::ops::RangeInclusive<usize> {
    let end = last.min(lines.len().saturating_sub(1));
    if lines.is_empty() || first > end {
        // An empty range.
        #[allow(clippy::reversed_empty_ranges)]
        return 1..=0;
    }
    first..=end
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

    #[test]
    fn tab_indents_each_line_by_four_spaces() {
        let lines = ["fn f() {", "x();", "", "}"];
        assert_eq!(
            apply(&lines, &indent(&lines, 0, 3)),
            ["    fn f() {", "    x();", "", "    }"]
        );
        assert_eq!(
            apply(&lines, &indent(&lines, 1, 1)),
            ["fn f() {", "    x();", "", "}"]
        );
    }

    #[test]
    fn shift_tab_takes_up_to_four_spaces_or_one_tab() {
        let lines = ["      six", "  two", "\ttab", "none", "\t  mixed"];
        assert_eq!(
            apply(&lines, &outdent(&lines, 0, 4)),
            ["  six", "two", "tab", "none", "  mixed"]
        );
        assert!(outdent(&["none", ""], 0, 1).is_empty());
    }

    #[test]
    fn ranges_out_of_bounds_are_clamped() {
        let lines = ["  a"];
        assert_eq!(apply(&lines, &outdent(&lines, 0, 9)), ["a"]);
        assert_eq!(apply(&lines, &indent(&lines, 0, 9)), ["      a"]);
    }
}
