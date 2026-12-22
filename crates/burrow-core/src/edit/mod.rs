//! Writing helpers (spec ED-17, §20 "Decided while planning milestone 7"):
//! what Enter does on a list or quote line, list indent and outdent, the
//! formatting keys' markers, and the URL-paste rule. Pure text in, edits
//! out; the editor applies each result as one undo step.
//!
//! Every result is a set of [`Splice`]s: byte ranges of a line and the text
//! that replaces them. Line breaks in inserted text are `"\n"`; the editor
//! converts them to the note's line ending as they go in (FILE-01).

mod enter;
mod format;
mod lists;
mod paste;
mod place;

pub use enter::{EnterEdit, on_enter, on_enter_in};
pub use format::{Marker, Wrapped, wrap};
pub use lists::{ListStart, deleted_starts, indent, outdent, renumber_edited};
pub use paste::{is_url, paste_link};
pub use place::{Placed, place_block};

use std::ops::Range;

/// Replace bytes `range` of some text (a line, an entry's text, a note)
/// with `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    pub range: Range<usize>,
    pub text: String,
}

impl Splice {
    pub fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self {
            range,
            text: text.into(),
        }
    }

    /// Make the change in `text`, which is the text the range was made for.
    pub fn apply(&self, text: &mut String) {
        text.replace_range(self.range.clone(), &self.text);
    }
}

/// A [`Splice`] on line `line` of the lines given to [`indent`] or
/// [`outdent`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineSplice {
    pub line: usize,
    pub range: Range<usize>,
    pub text: String,
}

/// A list item's marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    /// `-`, `*` or `+`.
    Bullet(char),
    /// `1.` or `1)`: the number, how many digits it was written with, and
    /// the delimiter.
    Ordered {
        number: u64,
        digits: usize,
        delim: char,
    },
}

/// A list item at the start of a line (after any quote markers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub kind: ItemKind,
    /// Where the marker starts: `Prefix::quote..marker` is the indentation.
    pub marker: usize,
    /// Just after the marker.
    pub marker_end: usize,
    /// After the whitespace that follows the marker.
    pub after_marker: usize,
    /// Where a task's box (`[ ]`, `[x]` or `[X]`, three bytes) starts.
    pub task: Option<usize>,
    /// Where the item's text starts.
    pub content: usize,
}

impl Item {
    /// Whether the marker is a bullet (`-`, `*`, `+`), not a number.
    pub fn is_bullet(&self) -> bool {
        matches!(self.kind, ItemKind::Bullet(_))
    }

    /// Where a task's marker ends in `line` (the one `prefix` read): after
    /// its box and the one space or tab that follows, if there is one.
    pub fn task_marker_end(&self, line: &str) -> Option<usize> {
        let end = self.task? + 3;
        Some(end + usize::from(line.as_bytes().get(end).is_some_and(|&c| is_blank(c))))
    }
}

/// How a line starts: its quote markers, then a list item's marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefix {
    /// Bytes `..quote` are the line's `>` markers, with the spaces before,
    /// between and after them (`"> > "`). 0 on a line outside a quote.
    pub quote: usize,
    /// How many `>` markers there are.
    pub depth: usize,
    /// The list item the line starts, if any.
    pub item: Option<Item>,
}

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

/// How `line` starts (CommonMark's rules, simplified to one line): up to
/// three spaces then `>` (and one space or tab) for each quote level; then
/// any indentation and a bullet (`-`, `*`, `+`) or an ordered marker (one to
/// nine digits and `.` or `)`), followed by a space, a tab or the line's end;
/// then an optional task box. Whether the line really is a list item (and
/// not, say, a `- - -` rule or a line in a code block) is the parser's
/// call: the editor checks its model too.
pub fn prefix(line: &str) -> Prefix {
    let b = line.as_bytes();
    let (mut quote, mut depth) = (0, 0);
    loop {
        let mut j = quote;
        while j < b.len() && b[j] == b' ' && j - quote < 3 {
            j += 1;
        }
        if j < b.len() && b[j] == b'>' {
            j += 1;
            if j < b.len() && is_blank(b[j]) {
                j += 1;
            }
            quote = j;
            depth += 1;
        } else {
            break;
        }
    }
    let mut marker = quote;
    while marker < b.len() && is_blank(b[marker]) {
        marker += 1;
    }
    let ends_marker = |at: usize| at == b.len() || is_blank(b[at]);
    let kind_end = match b.get(marker) {
        Some(&c @ (b'-' | b'*' | b'+')) if ends_marker(marker + 1) => {
            Some((ItemKind::Bullet(c as char), marker + 1))
        }
        Some(c) if c.is_ascii_digit() => {
            let digits = b[marker..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            let at = marker + digits;
            match b.get(at) {
                Some(&d @ (b'.' | b')')) if digits <= 9 && ends_marker(at + 1) => Some((
                    ItemKind::Ordered {
                        number: line[marker..at].parse().unwrap_or(0),
                        digits,
                        delim: d as char,
                    },
                    at + 1,
                )),
                _ => None,
            }
        }
        _ => None,
    };
    let item = kind_end.map(|(kind, marker_end)| {
        let skip = |mut at: usize| {
            while at < b.len() && is_blank(b[at]) {
                at += 1;
            }
            at
        };
        let after_marker = skip(marker_end);
        let rest = &b[after_marker..];
        let task = (rest.len() >= 3
            && rest[0] == b'['
            && matches!(rest[1], b' ' | b'x' | b'X')
            && rest[2] == b']'
            && (rest.len() == 3 || is_blank(rest[3])))
        .then_some(after_marker);
        let content = task.map_or(after_marker, |t| skip(t + 3));
        Item {
            kind,
            marker,
            marker_end,
            after_marker,
            task,
            content,
        }
    });
    Prefix { quote, depth, item }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn apply(lines: &[&str], splices: &[LineSplice]) -> Vec<String> {
        let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        for s in splices.iter().rev() {
            out[s.line].replace_range(s.range.clone(), &s.text);
        }
        out
    }

    #[test]
    fn prefix_reads_bullets_numbers_tasks_and_quotes() {
        let p = prefix("  - [x] done");
        let it = p.item.unwrap();
        assert_eq!((p.quote, p.depth), (0, 0));
        assert_eq!(it.kind, ItemKind::Bullet('-'));
        assert_eq!((it.marker, it.marker_end, it.after_marker), (2, 3, 4));
        assert_eq!(it.task, Some(4));
        assert_eq!(it.content, 8);
        let p = prefix("> > 12) x");
        assert_eq!((p.quote, p.depth), (4, 2));
        assert_eq!(
            p.item.unwrap().kind,
            ItemKind::Ordered {
                number: 12,
                digits: 2,
                delim: ')'
            }
        );
        assert_eq!(prefix("-").item.unwrap().content, 1);
        assert!(prefix("-x").item.is_none());
        assert!(prefix("**bold**").item.is_none());
        assert!(prefix("1234567890. x").item.is_none());
        assert!(prefix("2020 was").item.is_none());
        assert!(prefix("- [ ]x").item.unwrap().task.is_none());
        assert_eq!(prefix(">quote").quote, 1);
        assert_eq!(prefix("    > deep").depth, 0);
    }

    /// The one list and task marker rule (CommonMark's, on one line): a
    /// bullet or one to nine digits and `.`/`)`, then a space, a tab or the
    /// line's end. Each row: the line, then `(marker_end, after_marker,
    /// task, content)` of the item, or `None`.
    #[test]
    fn prefix_marker_table() {
        type Row = Option<(usize, usize, Option<usize>, usize)>;
        let table: [(&str, Row); 18] = [
            ("- x", Some((1, 2, None, 2))),
            ("* x", Some((1, 2, None, 2))),
            ("+ x", Some((1, 2, None, 2))),
            ("1. x", Some((2, 3, None, 3))),
            ("1) x", Some((2, 3, None, 3))),
            ("123456789. x", Some((10, 11, None, 11))),
            ("1234567890. x", None),
            ("-\tx", Some((1, 2, None, 2))),
            ("1.\tx", Some((2, 3, None, 3))),
            ("- [ ] x", Some((1, 2, Some(2), 6))),
            ("- [x] x", Some((1, 2, Some(2), 6))),
            ("- [X]\tx", Some((1, 2, Some(2), 6))),
            ("- [ ]x", Some((1, 2, None, 2))),
            ("-x", None),
            ("-", Some((1, 1, None, 1))),
            ("1.", Some((2, 2, None, 2))),
            ("", None),
            ("[ ] x", None),
        ];
        for (line, want) in table {
            let got = prefix(line)
                .item
                .map(|i| (i.marker_end, i.after_marker, i.task, i.content));
            assert_eq!(got, want, "{line:?}");
        }
        // Indentation moves the marker; a quote is not part of the item.
        let it = prefix("  - x").item.unwrap();
        assert_eq!((it.marker, it.marker_end), (2, 3));
        let p = prefix("> - x");
        assert_eq!((p.depth, p.item.unwrap().marker), (1, 2));
    }

    #[test]
    fn item_helpers_say_bullet_and_where_a_task_marker_ends() {
        assert!(prefix("- x").item.unwrap().is_bullet());
        assert!(!prefix("1. x").item.unwrap().is_bullet());
        // The box and the one blank after it; none after a box at the end.
        for (line, end) in [
            ("- [ ] x", Some(6)),
            ("1.  [x]\tx", Some(8)),
            ("- [X]", Some(5)),
        ] {
            assert_eq!(prefix(line).item.unwrap().task_marker_end(line), end);
        }
        assert_eq!(prefix("- x").item.unwrap().task_marker_end("- x"), None);
    }
}
