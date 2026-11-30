//! Tables (spec ED-14, board B6): the cells of a GFM table's rows, moving
//! between them, adding a row or a column, re-aligning the columns, and the
//! table the insert menu puts in. Pure text in, edits out; the editor
//! applies each result as one undo step.
//!
//! A table is given as its lines, header first, the delimiter row second
//! (`|---|:--:|`), without line breaks, and `first_col`, the byte column
//! its first line starts at (the model's: after a list item's marker,
//! `- | a | b |`, or a quote's `>`). The other rows start after their quote
//! markers and indentation (`> | a | b |`, `  | 1 | 2 |`). Every edit keeps
//! what comes before a row.
//!
//! **Pipes** divide cells as GFM (and comrak, which draws the grid, ED-12)
//! divides them: at every `|` that isn't escaped with `\`, inline code
//! included. A pipe inside code in a cell is written `\|`, as in GFM
//! (§20).
//!
//! **Widths** are counted in columns of a monospace font, the font a revealed
//! table shows in (ED-12): one per grapheme cluster (a letter with its
//! combining accents is one), and two for a cluster whose first character is
//! East Asian wide or fullwidth (CJK, Hangul, fullwidth forms) or an emoji
//! shown as emoji by default (🚀, ✅, ⚡). A symbol made emoji by U+FE0F
//! (❤️) counts one, so a column holding one can show a column out.

use crate::edit::{LineSplice, prefix};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// The narrowest a column is made: room for `:-:`.
const MIN_WIDTH: usize = 3;

/// The space a new column's cells take (`|     |`, `|-----|`); re-aligning
/// fits it to its text when the cursor leaves the table.
const NEW_COLUMN_SLOT: usize = 5;

/// One cell of a row, as byte ranges of the row's line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Between the pipes on either side of it (or the row's start or end,
    /// where there is no pipe).
    pub slot: Range<usize>,
    /// The cell's text: the slot without the spaces and tabs around it. An
    /// empty cell's is empty, at the slot's start.
    pub text: Range<usize>,
}

impl Cell {
    /// What moving into the cell selects: its text, or for an empty cell a
    /// cursor one space in (`| | ` → `| |` with the cursor after the space),
    /// so typing lands between the pipes with a space before it.
    pub fn target(&self) -> Range<usize> {
        if self.text.is_empty() {
            let at = (self.slot.start + 1).min(self.slot.end);
            at..at
        } else {
            self.text.clone()
        }
    }
}

/// A column's alignment, from its cell in the delimiter row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// `---`
    None,
    /// `:--`
    Left,
    /// `:-:`
    Center,
    /// `--:`
    Right,
}

/// Where a row's cells start: after the line's quote markers and the
/// spaces and tabs after them.
pub fn row_start(line: &str) -> usize {
    let q = prefix(line).quote;
    q + line[q..]
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count()
}

/// The pipes of `line` from byte `from` that divide cells: those not
/// escaped with `\` (GFM: inline code doesn't protect a pipe).
fn pipes(line: &str, from: usize) -> Vec<usize> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = from;
    while i < b.len() {
        match b[i] {
            // Whatever follows is escaped. Skipping one byte of a longer
            // character is harmless: its other bytes are never ASCII.
            b'\\' => i += 2,
            b'|' => {
                out.push(i);
                i += 1;
            }
            _ => i += 1,
        }
    }
    out
}

/// The cells of a table row other than a table's first (always at least
/// one).
pub fn cells(line: &str) -> Vec<Cell> {
    cells_from(line, row_start(line))
}

/// The cells of a row whose cells start at byte `start`.
pub fn cells_from(line: &str, start: usize) -> Vec<Cell> {
    let ps = pipes(line, start);
    let lead = ps.first() == Some(&start);
    let inner = if lead { &ps[1..] } else { &ps[..] };
    // A last pipe with only spaces after it closes the row.
    let (inner, end) = match inner.split_last() {
        Some((&p, rest)) if line[p + 1..].trim().is_empty() => (rest, p),
        _ => (inner, line.len()),
    };
    let mut from = if lead { start + 1 } else { start };
    let mut out = Vec::with_capacity(inner.len() + 1);
    for &to in inner.iter().chain([&end]) {
        out.push(cell(line, from..to));
        from = to + 1;
    }
    out
}

fn cell(line: &str, slot: Range<usize>) -> Cell {
    let s = &line[slot.clone()];
    let blank = |c: char| c == ' ' || c == '\t';
    let lead = s.len() - s.trim_start_matches(blank).len();
    let t = s.trim_matches(blank);
    let start = slot.start + if t.is_empty() { 0 } else { lead };
    Cell {
        text: start..start + t.len(),
        slot,
    }
}

/// Where each row of `lines` starts: the first at `first_col` (or after its
/// quote markers, if later), then past spaces and tabs; the others at
/// [`row_start`].
fn starts(lines: &[&str], first_col: usize) -> Vec<usize> {
    lines
        .iter()
        .enumerate()
        .map(|(r, l)| {
            if r > 0 {
                return row_start(l);
            }
            let lead = row_start(l);
            let mut at = first_col.min(l.len()).max(lead);
            while !l.is_char_boundary(at) {
                at -= 1;
            }
            // Never past the row's first pipe (a column counted with a tab
            // expanded would be).
            if let Some(p) = l[lead..at].find('|') {
                at = lead + p;
            }
            at + l[at..]
                .bytes()
                .take_while(|b| *b == b' ' || *b == b'\t')
                .count()
        })
        .collect()
}

fn rows_of(lines: &[&str], starts: &[usize]) -> Vec<Vec<Cell>> {
    lines
        .iter()
        .zip(starts)
        .map(|(l, s)| cells_from(l, *s))
        .collect()
}

/// The cell holding byte `col`: the first whose slot ends at or after it,
/// so a cursor just before a pipe is in the cell the pipe ends.
pub fn cell_at(cells: &[Cell], col: usize) -> usize {
    cells
        .iter()
        .position(|c| col <= c.slot.end)
        .unwrap_or(cells.len().saturating_sub(1))
}

/// How many monospace columns `s` takes (the module's notes say how wide
/// characters count).
pub fn width(s: &str) -> usize {
    s.graphemes(true)
        .map(|g| {
            if g.chars().next().is_some_and(wide) {
                2
            } else {
                1
            }
        })
        .sum()
}

/// East Asian wide and fullwidth characters, and emoji shown as emoji by
/// default (Unicode's Emoji_Presentation, as terminals count them).
fn wide(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x115F
            | 0x231A..=0x231B
            | 0x23E9..=0x23EC
            | 0x23F0
            | 0x23F3
            | 0x25FD..=0x25FE
            | 0x2614..=0x2615
            | 0x2648..=0x2653
            | 0x267F
            | 0x2693
            | 0x26A1
            | 0x26AA..=0x26AB
            | 0x26BD..=0x26BE
            | 0x26C4..=0x26C5
            | 0x26CE
            | 0x26D4
            | 0x26EA
            | 0x26F2..=0x26F3
            | 0x26F5
            | 0x26FA
            | 0x26FD
            | 0x2705
            | 0x270A..=0x270B
            | 0x2728
            | 0x274C
            | 0x274E
            | 0x2753..=0x2755
            | 0x2757
            | 0x2795..=0x2797
            | 0x27B0
            | 0x27BF
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F004
            | 0x1F0CF
            | 0x1F18E
            | 0x1F191..=0x1F19A
            | 0x1F200..=0x1F2FF
            | 0x1F300..=0x1F64F
            | 0x1F680..=0x1F6FF
            | 0x1F900..=0x1F9FF
            | 0x1FA70..=0x1FAFF
            | 0x20000..=0x3FFFD
    )
}

/// A delimiter cell's alignment.
fn align_of(text: &str) -> Align {
    match (text.starts_with(':'), text.len() > 1 && text.ends_with(':')) {
        (true, true) => Align::Center,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        (false, false) => Align::None,
    }
}

/// `text` padded with spaces to `w` columns, as `a` places it.
fn pad(text: &str, w: usize, a: Align) -> String {
    let room = w.saturating_sub(width(text));
    let (before, after) = match a {
        Align::Right => (room, 0),
        Align::Center => (room / 2, room - room / 2),
        Align::None | Align::Left => (0, room),
    };
    format!("{}{text}{}", " ".repeat(before), " ".repeat(after))
}

/// A delimiter cell for a column `w` wide, the colons kept.
fn delim(w: usize, a: Align) -> String {
    let n = w + 2;
    match a {
        Align::None => "-".repeat(n),
        Align::Left => format!(":{}", "-".repeat(n - 1)),
        Align::Right => format!("{}:", "-".repeat(n - 1)),
        Align::Center => format!(":{}:", "-".repeat(n - 2)),
    }
}

/// Re-align a table (ED-14): every row becomes `| a   | b |` with each
/// column as wide as its widest cell (at least 3), padded as the delimiter
/// row's colons say (left, centred or right), and the delimiter row becomes
/// dashes across each column with its colons kept (`|:----|`). A row with
/// fewer cells than the header gets empty ones; one with more keeps them,
/// each as wide as its text. Each row's quote markers and indentation stay.
/// Only lines that change get a splice, so an aligned table gives none.
/// What comes before each row (a list marker, quote markers, indentation)
/// is never touched.
pub fn align(lines: &[&str], first_col: usize) -> Vec<LineSplice> {
    if lines.len() < 2 {
        return Vec::new();
    }
    let st = starts(lines, first_col);
    let rows = rows_of(lines, &st);
    let n = rows[0].len();
    let aligns: Vec<Align> = (0..n)
        .map(|c| {
            rows[1]
                .get(c)
                .map_or(Align::None, |cell| align_of(&lines[1][cell.text.clone()]))
        })
        .collect();
    let mut w = vec![MIN_WIDTH; n];
    for (r, row) in rows.iter().enumerate().filter(|(r, _)| *r != 1) {
        for (c, cell) in row.iter().enumerate().take(n) {
            w[c] = w[c].max(width(&lines[r][cell.text.clone()]));
        }
    }
    let mut out = Vec::new();
    for (r, line) in lines.iter().enumerate() {
        let mut s = String::from("|");
        if r == 1 {
            for c in 0..n {
                s.push_str(&delim(w[c], aligns[c]));
                s.push('|');
            }
        } else {
            for c in 0..n.max(rows[r].len()) {
                let t = rows[r].get(c).map_or("", |cell| &line[cell.text.clone()]);
                let (cw, a) = if c < n {
                    (w[c], aligns[c])
                } else {
                    (width(t), Align::None)
                };
                s.push(' ');
                s.push_str(&pad(t, cw, a));
                s.push_str(" |");
            }
        }
        let start = st[r];
        if line[start..] != s {
            out.push(LineSplice {
                line: r,
                range: start..line.len(),
                text: s,
            });
        }
    }
    out
}

/// A table key (ED-14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Tab: the next cell, or a new row after the last cell.
    Next,
    /// Shift+Tab: the previous cell.
    Previous,
    /// Enter: the same cell in the next row, or a new row after the last.
    Down,
    /// Ctrl+Shift+Enter: a new column after the cursor's.
    AddColumn,
}

/// What a table key does: `splices` (lines counted from the table's first;
/// a new row is inserted with a `"\n"`, which the editor converts to the
/// note's line ending), then the selection `select` on line `line`, in the
/// text after the splices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub splices: Vec<LineSplice>,
    pub line: usize,
    pub select: Range<usize>,
}

/// What `key` does with the cursor at byte `col` of line `line` of the
/// table `lines` (its first line starting at `first_col`). Moving selects the cell's text (an empty cell gets a
/// cursor one space in) and changes nothing (FILE-03). The delimiter row
/// counts as the header for moving. `None`: nothing to do (Shift+Tab in
/// the first cell); the key is still the table's.
pub fn step(lines: &[&str], first_col: usize, line: usize, col: usize, key: Key) -> Option<Step> {
    if lines.len() < 2 || line >= lines.len() {
        return None;
    }
    let st = starts(lines, first_col);
    let rows = rows_of(lines, &st);
    let c = cell_at(&rows[line], col);
    let row = if line == 1 { 0 } else { line };
    let last = lines.len() - 1;
    let next_row = match row {
        0 if last >= 2 => Some(2),
        0 => None,
        r if r < last => Some(r + 1),
        _ => None,
    };
    let at = |r: usize, c: usize| Step {
        splices: Vec::new(),
        line: r,
        select: rows[r][c.min(rows[r].len() - 1)].target(),
    };
    match key {
        Key::Next if c + 1 < rows[row].len() => Some(at(row, c + 1)),
        Key::Next => Some(next_row.map_or_else(|| add_row(lines, &rows, 0), |r| at(r, 0))),
        Key::Previous if c > 0 => Some(at(row, c.min(rows[row].len()) - 1)),
        Key::Previous => match row {
            0 => None,
            2 => Some(at(0, usize::MAX)),
            r => Some(at(r - 1, usize::MAX)),
        },
        Key::Down => Some(next_row.map_or_else(|| add_row(lines, &rows, c), |r| at(r, c))),
        Key::AddColumn => Some(add_column(&rows, line, c)),
    }
}

/// A new empty row after the last, with as many cells as the header, each
/// as wide as its column's delimiter cell, and what comes before the last
/// row; the cursor goes in cell `c`.
fn add_row(lines: &[&str], rows: &[Vec<Cell>], c: usize) -> Step {
    let last = lines.len() - 1;
    let tail = lines[last];
    let lead = row_start(tail);
    let mut row = tail[..lead].to_string();
    row.push('|');
    for col in 0..rows[0].len() {
        let w = rows[1]
            .get(col)
            .map_or(MIN_WIDTH, |cell| width(&lines[1][cell.slot.clone()]))
            .max(MIN_WIDTH);
        row.push_str(&" ".repeat(w));
        row.push('|');
    }
    let new = cells_from(&row, lead);
    let select = new[c.min(new.len() - 1)].target();
    Step {
        splices: vec![LineSplice {
            line: last,
            range: tail.len()..tail.len(),
            text: format!("\n{row}"),
        }],
        line: last + 1,
        select,
    }
}

/// A new empty column after column `c`: an empty cell after cell `c` of
/// every row that has one (a shorter row's missing cells are empty
/// already), dashes in the delimiter row. The cursor goes in the new cell on
/// its line (the header's, from the delimiter row).
fn add_column(rows: &[Vec<Cell>], line: usize, c: usize) -> Step {
    let mut splices = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let Some(cell) = row.get(c) else { continue };
        let fill = if r == 1 { "-" } else { " " };
        splices.push(LineSplice {
            line: r,
            range: cell.slot.end..cell.slot.end,
            text: format!("|{}", fill.repeat(NEW_COLUMN_SLOT)),
        });
    }
    let line = if line == 1 { 0 } else { line };
    let at = rows[line][c].slot.end + 1;
    let new = Cell {
        slot: at..at + NEW_COLUMN_SLOT,
        text: at..at,
    };
    Step {
        splices,
        line,
        select: new.target(),
    }
}

/// The table the insert menu puts in (ED-14, B6): a header row with
/// `headers`, the delimiter row and one empty row, aligned, joined with
/// `"\n"` and with no line break after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTable {
    pub text: String,
    /// The first header's text, which is selected: bytes of the first line.
    pub select: Range<usize>,
}

/// A new table with these header texts (Burrow's are "Column 1" to
/// "Column 3", translated).
pub fn new_table(headers: &[&str]) -> NewTable {
    let w: Vec<usize> = headers.iter().map(|h| width(h).max(MIN_WIDTH)).collect();
    let mut head = String::from("|");
    let mut rule = String::from("|");
    let mut body = String::from("|");
    for (h, &w) in headers.iter().zip(&w) {
        head.push_str(&format!(" {} |", pad(h, w, Align::None)));
        rule.push_str(&delim(w, Align::None));
        rule.push('|');
        body.push_str(&" ".repeat(w + 2));
        body.push('|');
    }
    let first = headers.first().map_or(0, |h| h.len());
    NewTable {
        text: format!("{head}\n{rule}\n{body}"),
        select: 2..2 + first,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines after applying `splices` (a `"\n"` in one splits a line).
    fn apply(lines: &[&str], splices: &[LineSplice]) -> Vec<String> {
        let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        for sp in splices.iter().rev() {
            out[sp.line].replace_range(sp.range.clone(), &sp.text);
        }
        out.join("\n").split('\n').map(str::to_string).collect()
    }

    fn texts(line: &str) -> Vec<&str> {
        cells(line).iter().map(|c| &line[c.text.clone()]).collect()
    }

    #[test]
    fn cells_split_on_pipes_with_or_without_the_outer_ones() {
        assert_eq!(texts("| a | b |"), ["a", "b"]);
        assert_eq!(texts("a | b"), ["a", "b"]);
        assert_eq!(texts("| a | b"), ["a", "b"]);
        assert_eq!(texts("a | b |  "), ["a", "b"]);
        assert_eq!(texts("|  | b |"), ["", "b"]);
        let c = cells("| a | b |");
        assert_eq!((c[0].slot.clone(), c[0].text.clone()), (1..4, 2..3));
        assert_eq!((c[1].slot.clone(), c[1].text.clone()), (5..8, 6..7));
    }

    #[test]
    fn escaped_pipes_stay_in_their_cell_and_pipes_in_code_divide() {
        assert_eq!(texts(r"| a \| b | c |"), [r"a \| b", "c"]);
        // GFM: inline code doesn't protect a pipe; `\|` does.
        assert_eq!(texts("| `a|b` | c |"), ["`a", "b`", "c"]);
        assert_eq!(texts("| ``a`|`b`` | c |"), ["``a`", "`b``", "c"]);
        assert_eq!(texts(r"| `a\|b` | c |"), [r"`a\|b`", "c"]);
        assert_eq!(texts(r"| a\\| b |"), [r"a\\", "b"]);
    }

    #[test]
    fn a_row_in_a_quote_starts_after_its_markers() {
        assert_eq!(row_start("> | a |"), 2);
        assert_eq!(row_start(">   | a |"), 4);
        assert_eq!(row_start("  | a |"), 2);
        assert_eq!(texts("> > | a | b |"), ["a", "b"]);
    }

    #[test]
    fn cell_at_counts_a_cursor_before_a_pipe_in_the_cell_it_ends() {
        let c = cells("| ab | cd |");
        assert_eq!(cell_at(&c, 0), 0);
        assert_eq!(cell_at(&c, 4), 0);
        assert_eq!(cell_at(&c, 5), 0);
        assert_eq!(cell_at(&c, 6), 1);
        assert_eq!(cell_at(&c, 11), 1);
    }

    #[test]
    fn width_counts_clusters_and_wide_characters_twice() {
        assert_eq!(width("abc"), 3);
        assert_eq!(width("e\u{301}"), 1);
        assert_eq!(width("日本"), 4);
        assert_eq!(width("한"), 2);
        assert_eq!(width("🙂"), 2);
        assert_eq!(width("ｶ"), 1);
        assert_eq!(width("🚀✅"), 4);
        assert_eq!(width("⚡☕❌"), 6);
        assert_eq!(width("✓☐"), 2);
    }

    #[test]
    fn new_table_is_aligned_with_the_first_header_selected() {
        let t = new_table(&["Column 1", "Column 2", "Column 3"]);
        assert_eq!(
            t.text,
            "| Column 1 | Column 2 | Column 3 |\n\
             |----------|----------|----------|\n\
             |          |          |          |"
        );
        assert_eq!(&t.text[t.select.clone()], "Column 1");
        let lines: Vec<&str> = t.text.lines().collect();
        assert!(align(&lines, 0).is_empty(), "already aligned");
    }

    #[test]
    fn align_pads_columns_and_keeps_colons() {
        let lines = [
            "| a | Long header | c |",
            "|:-|:-:|--:|",
            "| wide cell | x | 1 |",
        ];
        assert_eq!(
            apply(&lines, &align(&lines, 0)),
            [
                "| a         | Long header |   c |",
                "|:----------|:-----------:|----:|",
                "| wide cell |      x      |   1 |",
            ]
        );
    }

    #[test]
    fn align_keeps_quote_markers_code_and_escapes() {
        let lines = ["> | a | `x\\|y` |", "> |---|---|", "> | b \\| c | d |"];
        assert_eq!(
            apply(&lines, &align(&lines, 2)),
            [
                "> | a      | `x\\|y` |",
                "> |--------|--------|",
                "> | b \\| c | d      |",
            ]
        );
    }

    #[test]
    fn align_fills_short_rows_and_keeps_extra_cells() {
        let lines = ["a | b", "--|--", "1", "1 | 2 | 3"];
        assert_eq!(
            apply(&lines, &align(&lines, 0)),
            [
                "| a   | b   |",
                "|-----|-----|",
                "| 1   |     |",
                "| 1   | 2   | 3 |",
            ]
        );
    }

    #[test]
    fn align_counts_wide_characters() {
        let lines = ["| 日本 | b |", "|---|---|", "| abcde | c |"];
        assert_eq!(
            apply(&lines, &align(&lines, 0)),
            ["| 日本  | b   |", "|-------|-----|", "| abcde | c   |"]
        );
    }

    #[test]
    fn align_leaves_an_aligned_table_alone() {
        let lines = ["| a   |  b  |", "|-----|:---:|", "| 1   |  2  |"];
        assert!(align(&lines, 0).is_empty());
    }

    const T: [&str; 4] = [
        "| Name | Port |",
        "|------|------|",
        "| web  | 80   |",
        "| db   |      |",
    ];

    fn sel(s: &Step) -> (usize, Range<usize>) {
        (s.line, s.select.clone())
    }

    #[test]
    fn tab_selects_the_next_cell_and_moves_nothing() {
        let s = step(&T, 0, 0, 3, Key::Next).unwrap();
        assert!(s.splices.is_empty());
        assert_eq!(sel(&s), (0, 9..13));
        // From the last cell of a row to the next row's first.
        assert_eq!(sel(&step(&T, 0, 0, 12, Key::Next).unwrap()), (2, 2..5));
        // The delimiter row counts as the header.
        assert_eq!(sel(&step(&T, 0, 1, 2, Key::Next).unwrap()), (0, 9..13));
        // An empty cell gets a cursor one space in.
        assert_eq!(sel(&step(&T, 0, 3, 2, Key::Next).unwrap()), (3, 9..9));
    }

    #[test]
    fn tab_on_the_last_cell_adds_a_row() {
        let s = step(&T, 0, 3, 10, Key::Next).unwrap();
        assert_eq!(apply(&T, &s.splices)[4..], ["|      |      |".to_string()]);
        assert_eq!(sel(&s), (4, 2..2));
    }

    #[test]
    fn shift_tab_goes_back_and_stops_at_the_first_cell() {
        assert_eq!(sel(&step(&T, 0, 2, 10, Key::Previous).unwrap()), (2, 2..5));
        assert_eq!(sel(&step(&T, 0, 2, 2, Key::Previous).unwrap()), (0, 9..13));
        assert_eq!(sel(&step(&T, 0, 3, 2, Key::Previous).unwrap()), (2, 9..11));
        assert_eq!(step(&T, 0, 0, 3, Key::Previous), None);
        assert_eq!(step(&T, 0, 1, 2, Key::Previous), None);
    }

    #[test]
    fn enter_moves_down_a_column_and_adds_a_row_at_the_end() {
        assert_eq!(sel(&step(&T, 0, 0, 10, Key::Down).unwrap()), (2, 9..11));
        assert_eq!(sel(&step(&T, 0, 2, 3, Key::Down).unwrap()), (3, 2..4));
        let s = step(&T, 0, 3, 10, Key::Down).unwrap();
        assert_eq!(apply(&T, &s.splices).len(), 5);
        assert_eq!(sel(&s), (4, 9..9));
    }

    #[test]
    fn a_new_row_keeps_the_quote_and_the_delimiter_widths() {
        let t = ["> | a | b |", "> | --- | :-: |", "> | 1 | 2 |"];
        let s = step(&t, 0, 2, 8, Key::Next).unwrap();
        assert_eq!(apply(&t, &s.splices)[3], "> |     |     |");
        assert_eq!(sel(&s), (3, 4..4));
    }

    #[test]
    fn ctrl_shift_enter_adds_a_column_after_the_cursors() {
        let s = step(&T, 0, 2, 3, Key::AddColumn).unwrap();
        assert_eq!(
            apply(&T, &s.splices),
            [
                "| Name |     | Port |",
                "|------|-----|------|",
                "| web  |     | 80   |",
                "| db   |     |      |",
            ]
        );
        assert_eq!(sel(&s), (2, 9..9));
        // After the last column, from the delimiter row: the header's cell.
        let s = step(&T, 0, 1, 12, Key::AddColumn).unwrap();
        assert_eq!(apply(&T, &s.splices)[0], "| Name | Port |     |");
        assert_eq!(sel(&s), (0, 16..16));
    }

    /// A table in a list item: `- | a | b |`, its other rows indented.
    const L: [&str; 3] = ["- | a | b |", "  |---|---|", "  | 1 | 2 |"];

    #[test]
    fn a_table_in_a_list_item_keeps_the_marker() {
        // The cells start at the model's column, after `- `.
        assert_eq!(sel(&step(&L, 2, 0, 4, Key::Next).unwrap()), (0, 8..9));
        assert_eq!(sel(&step(&L, 2, 0, 4, Key::Down).unwrap()), (2, 4..5));
        assert_eq!(step(&L, 2, 0, 4, Key::Previous), None);
        let s = step(&L, 2, 2, 8, Key::Next).unwrap();
        assert_eq!(apply(&L, &s.splices)[3], "  |   |   |");
        let lines = ["- | name | b |", "  |---|---|", "  | 1 | 2 |"];
        assert_eq!(
            apply(&lines, &align(&lines, 2)),
            ["- | name | b   |", "  |------|-----|", "  | 1    | 2   |"]
        );
        // Without the model's column the marker would be read as a cell.
        assert_eq!(cells_from(L[0], 0).len(), 3);
        // In a quote, and in a list in a quote.
        let q = ["> - | a | b |", ">   |---|---|"];
        assert_eq!(sel(&step(&q, 4, 0, 6, Key::Next).unwrap()), (0, 10..11));
        assert!(align(&["> | a   | b   |", "> |-----|-----|"], 2).is_empty());
        // A tab after the marker: a column past the pipe comes back to it.
        let t = ["-\t| a | b |", "\t|---|---|"];
        assert_eq!(sel(&step(&t, 5, 0, 4, Key::Next).unwrap()), (0, 8..9));
        assert!(align(&["-\t| a   | b   |", "\t|-----|-----|"], 5).is_empty());
    }
}
