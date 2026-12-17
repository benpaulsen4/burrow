//! Moving find matches along with an edit (ED-21), until they are found
//! again.

use crate::markdown::{self, Pos, Range};

/// What an edit did to the text, for moving the matches along until they
/// are found again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Text inserted at `at`: `lines` line breaks, and `tail` bytes after
    /// the last one (all of it, without a break).
    Insert { at: Pos, lines: i32, tail: i32 },
    /// The text from `from` to `to` deleted.
    Delete { from: Pos, to: Pos },
}

impl Edit {
    pub fn insert(at: Pos, text: &str) -> Edit {
        // The last line's length is the tail; every earlier one ends in a break.
        let mut lines = markdown::line_breaks(text).map(|r| r.len());
        let mut tail = lines.next().unwrap_or(0);
        let mut count = 0;
        for len in lines {
            count += 1;
            tail = len;
        }
        Edit::Insert {
            at,
            lines: count,
            tail: tail as i32,
        }
    }

    /// Where `p` is after the edit, or `None` if the edit took it.
    fn map(self, p: Pos) -> Option<Pos> {
        match self {
            Edit::Insert { at, lines, tail } => Some(if p < at {
                p
            } else if p.line == at.line {
                if lines == 0 {
                    Pos::new(p.line, p.col + tail)
                } else {
                    Pos::new(p.line + lines, p.col - at.col + tail)
                }
            } else {
                Pos::new(p.line + lines, p.col)
            }),
            Edit::Delete { from, to } => {
                if p <= from {
                    Some(p)
                } else if p < to {
                    None
                } else if p.line == to.line {
                    Some(Pos::new(from.line, from.col + p.col - to.col))
                } else {
                    Some(Pos::new(p.line - (to.line - from.line), p.col))
                }
            }
        }
    }

    /// `r` after the edit, or `None` if the edit was inside it (matching
    /// again finds what is there now).
    pub fn shift(self, r: Range) -> Option<Range> {
        let (a, b) = match self {
            Edit::Insert { at, .. } => (at, at),
            Edit::Delete { from, to } => (from, to),
        };
        if r.end <= a {
            Some(r)
        } else if r.start >= b {
            Some(Range::new(self.map(r.start)?, self.map(r.end)?))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l1: i32, c1: i32, l2: i32, c2: i32) -> Range {
        Range::new(Pos::new(l1, c1), Pos::new(l2, c2))
    }

    #[test]
    fn an_insert_counts_its_line_breaks_and_tail() {
        let at = Pos::new(2, 3);
        assert_eq!(
            Edit::insert(at, "ab"),
            Edit::Insert {
                at,
                lines: 0,
                tail: 2
            }
        );
        assert_eq!(
            Edit::insert(at, "a\nbc\r\nd\re\u{2029}fgh"),
            Edit::Insert {
                at,
                lines: 4,
                tail: 3
            }
        );
        assert_eq!(
            Edit::insert(at, "é\n"),
            Edit::Insert {
                at,
                lines: 1,
                tail: 0
            }
        );
    }

    #[test]
    fn matches_move_with_an_insert() {
        let e = Edit::insert(Pos::new(1, 4), "xy");
        // Before it, on its line and after, or on a later line.
        assert_eq!(e.shift(r(1, 0, 1, 4)), Some(r(1, 0, 1, 4)));
        assert_eq!(e.shift(r(1, 4, 1, 7)), Some(r(1, 6, 1, 9)));
        assert_eq!(e.shift(r(2, 1, 2, 3)), Some(r(2, 1, 2, 3)));
        assert_eq!(e.shift(r(0, 1, 0, 3)), Some(r(0, 1, 0, 3)));
        // Inside it: found again by the context.
        assert_eq!(e.shift(r(1, 2, 1, 6)), None);
        let e = Edit::insert(Pos::new(1, 4), "a\nbc");
        assert_eq!(e.shift(r(1, 5, 1, 8)), Some(r(2, 3, 2, 6)));
        assert_eq!(e.shift(r(3, 0, 3, 2)), Some(r(4, 0, 4, 2)));
    }

    #[test]
    fn matches_move_with_a_delete() {
        let e = Edit::Delete {
            from: Pos::new(1, 2),
            to: Pos::new(3, 5),
        };
        assert_eq!(e.shift(r(1, 0, 1, 2)), Some(r(1, 0, 1, 2)));
        assert_eq!(e.shift(r(3, 5, 3, 9)), Some(r(1, 2, 1, 6)));
        assert_eq!(e.shift(r(4, 1, 4, 3)), Some(r(2, 1, 2, 3)));
        assert_eq!(e.shift(r(2, 0, 2, 4)), None);
        assert_eq!(e.shift(r(1, 1, 1, 4)), None);
        let e = Edit::Delete {
            from: Pos::new(0, 1),
            to: Pos::new(0, 3),
        };
        assert_eq!(e.shift(r(0, 4, 0, 6)), Some(r(0, 2, 0, 4)));
        assert_eq!(e.shift(r(1, 4, 1, 6)), Some(r(1, 4, 1, 6)));
    }
}
