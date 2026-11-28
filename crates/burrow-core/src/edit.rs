//! Writing helpers (spec ED-17, §20 "Decided while planning milestone 7"):
//! what Enter does on a list or quote line, list indent and outdent, the
//! formatting keys' markers, and the URL-paste rule. Pure text in, edits
//! out; the editor applies each result as one undo step.
//!
//! Every result is a set of [`Splice`]s: byte ranges of a line and the text
//! that replaces them. Line breaks in inserted text are `"\n"`; the editor
//! converts them to the note's line ending as they go in (FILE-01).

use std::ops::Range;

/// Replace bytes `range` of a line with `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    pub range: Range<usize>,
    pub text: String,
}

impl Splice {
    fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self {
            range,
            text: text.into(),
        }
    }
}

/// What Enter does instead of a plain line break: replace `range` of the
/// cursor's line with `text`, and put the cursor after `text`.
pub type EnterEdit = Splice;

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

/// The marker of the item after one of `kind`: the same bullet, or the
/// next number with the same delimiter (`9.` → `10.`, `1)` → `2)`). A
/// number written with leading zeros keeps its width (`07.` → `08.`).
fn next_marker(kind: ItemKind) -> String {
    match kind {
        ItemKind::Bullet(c) => c.to_string(),
        ItemKind::Ordered {
            number,
            digits,
            delim,
        } => {
            let next = number.saturating_add(1);
            let width = if digits > 1 && next.to_string().len() < digits {
                digits
            } else {
                0
            };
            format!("{next:0width$}{delim}")
        }
    }
}

/// What Enter does at byte `cursor_col` of `line` (ED-17, §20), or `None`
/// for a plain line break.
///
/// - **A list item with text** continues: a new line with the same quote
///   markers and indentation, the same bullet or the next number, the same
///   spacing, and `[ ] ` for a task (a done task continues as an open one).
///   Text after the cursor moves to the new item, without the spaces in
///   front of it.
/// - **An empty item** (nothing after its marker or box) ends the list: its
///   marker and indentation go, and no line is added. In a quote the line
///   keeps its `>` markers, so the next Enter ends the quote.
/// - **A quote or callout line with text** continues with the same `>`
///   markers, nesting kept. **An empty `>` line** ends the quote: the line
///   is left empty.
/// - With the cursor in the markers or the indentation, Enter is plain.
pub fn on_enter(line: &str, cursor_col: usize) -> Option<EnterEdit> {
    let col = cursor_col.min(line.len());
    let p = prefix(line);
    let rest_start = |from: usize| from + line[from..].bytes().take_while(|c| is_blank(*c)).count();
    if let Some(it) = p.item {
        if line[it.content..].trim().is_empty() {
            return (col >= it.marker_end).then(|| Splice::new(p.quote..line.len(), ""));
        }
        if col < it.content {
            return None;
        }
        let task = it.task.map_or(String::new(), |t| {
            format!("[ ]{}", &line[t + 3..it.content])
        });
        let text = format!(
            "\n{}{}{}{}",
            &line[..it.marker],
            next_marker(it.kind),
            &line[it.marker_end..it.after_marker],
            task
        );
        return Some(Splice::new(col..rest_start(col), text));
    }
    if p.depth == 0 {
        return None;
    }
    if line[p.quote..].trim().is_empty() {
        return Some(Splice::new(0..line.len(), ""));
    }
    if col < p.quote {
        return None;
    }
    Some(Splice::new(
        col..rest_start(col),
        format!("\n{}", &line[..p.quote]),
    ))
}

/// Columns of leading whitespace in `ws` (a tab moves to the next multiple
/// of four).
fn columns(ws: &str) -> usize {
    ws.chars().fold(0, |col, c| match c {
        '\t' => col + 4 - col % 4,
        _ => col + 1,
    })
}

/// A line's quote prefix, the end of its indentation, and that
/// indentation's width in columns.
struct Lead {
    quote: usize,
    depth: usize,
    ws_end: usize,
    cols: usize,
    blank: bool,
    item: Option<Item>,
}

fn lead(line: &str) -> Lead {
    let p = prefix(line);
    let ws = line[p.quote..].bytes().take_while(|c| is_blank(*c)).count();
    Lead {
        quote: p.quote,
        depth: p.depth,
        ws_end: p.quote + ws,
        cols: columns(&line[p.quote..p.quote + ws]),
        blank: line[p.quote..].trim().is_empty(),
        item: p.item,
    }
}

/// The lines indent and outdent move: `first..=last`, then the lines below
/// that are deeper than the shallowest of them (the last item's sub-items
/// and continuation lines, blank lines between them included). Returns the
/// shallowest indentation and the block's last line.
fn block(lines: &[&str], leads: &[Lead], first: usize, last: usize) -> (usize, usize) {
    let depth = leads[first].depth;
    let base = (first..=last)
        .filter(|&k| !leads[k].blank)
        .map(|k| leads[k].cols)
        .min()
        .unwrap_or(0);
    let mut end = last;
    for (k, l) in leads.iter().enumerate().take(lines.len()).skip(last + 1) {
        if l.blank {
            continue;
        }
        if l.depth != depth || l.cols <= base {
            break;
        }
        end = k;
    }
    (base, end)
}

/// The item above `first` that it would nest under (`deeper == false`:
/// the nearest item at the same indentation), or that is its parent
/// (`deeper == true`: the nearest item less indented). Stops at a line
/// less indented than `first` that isn't an item (the paragraph before the
/// list), or at another quote level. Also reports whether any item line
/// passed on the way is indented with a tab.
fn above(leads: &[Lead], first: usize, parent: bool) -> (Option<usize>, bool) {
    let me = &leads[first];
    let mut tabbed = false;
    for k in (0..first).rev() {
        let l = &leads[k];
        if l.blank {
            continue;
        }
        if l.depth != me.depth {
            break;
        }
        if l.item.is_none() && l.cols < me.cols {
            break;
        }
        if l.item.is_some() {
            tabbed |= l.cols > 0 && l.ws_end > l.quote && l.cols != l.ws_end - l.quote;
            let found = if parent {
                l.cols < me.cols
            } else {
                l.cols == me.cols
            };
            if found {
                return (Some(k), tabbed);
            }
            if l.cols < me.cols {
                break;
            }
        }
    }
    (None, tabbed)
}

/// Tab on a list item (ED-17): lines `first..=last` of `lines` (the
/// cursor's line, or the selection's), with the sub-items below the last,
/// move one level in. `None` when `first` isn't a list item (the key isn't
/// the list's).
///
/// The indent unit follows the list: a tab when its items are indented with
/// tabs, else the width of the item above's marker and the space after it
/// (`- ` is two columns, `1. ` three, `10. ` four), which is what nests the
/// item under it in CommonMark. The first item of a list has none above:
/// it moves by its own marker's width. Blank lines are left alone.
pub fn indent(lines: &[&str], first: usize, last: usize) -> Option<Vec<LineSplice>> {
    let leads: Vec<Lead> = lines.iter().map(|l| lead(l)).collect();
    let me = leads.get(first)?;
    let it = me.item?;
    let last = last.clamp(first, lines.len() - 1);
    let (sibling, tabbed) = above(&leads, first, false);
    let own_tab = lines[first][me.quote..me.ws_end].contains('\t');
    let unit = if own_tab || tabbed {
        "\t".to_string()
    } else {
        let width = match sibling.and_then(|k| leads[k].item) {
            Some(s) => s.after_marker - s.marker,
            None => it.after_marker - it.marker,
        };
        " ".repeat(width.max(1))
    };
    let (_, end) = block(lines, &leads, first, last);
    Some(
        (first..=end)
            .filter(|&k| !leads[k].blank && leads[k].depth == me.depth)
            .map(|k| LineSplice {
                line: k,
                range: leads[k].quote..leads[k].quote,
                text: unit.clone(),
            })
            .collect(),
    )
}

/// Shift+Tab on a list item (ED-17): lines `first..=last`, with the
/// sub-items below the last, move one level out, to the indentation of the
/// item they are nested under (or to none, without one). `None` when
/// `first` isn't a list item; an empty list when there is nothing to
/// outdent (the key is still the list's).
pub fn outdent(lines: &[&str], first: usize, last: usize) -> Option<Vec<LineSplice>> {
    let leads: Vec<Lead> = lines.iter().map(|l| lead(l)).collect();
    let me = leads.get(first)?;
    me.item?;
    let last = last.clamp(first, lines.len() - 1);
    let (base, end) = block(lines, &leads, first, last);
    if base == 0 || me.cols == 0 {
        return Some(Vec::new());
    }
    let target = above(&leads, first, true).0.map_or(0, |k| leads[k].cols);
    let delta = me.cols.saturating_sub(target).min(base);
    Some(
        (first..=end)
            .filter(|&k| !leads[k].blank && leads[k].depth == me.depth)
            .map(|k| {
                let l = &leads[k];
                let ws = &lines[k][l.quote..l.ws_end];
                let (mut cols, mut bytes) = (0, 0);
                for c in ws.chars() {
                    if cols >= delta {
                        break;
                    }
                    cols = columns(&ws[..bytes + 1]);
                    bytes += c.len_utf8();
                }
                LineSplice {
                    line: k,
                    range: l.quote..l.quote + bytes,
                    text: String::new(),
                }
            })
            .collect(),
    )
}

/// A formatting key's markers (ED-17, §14).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    /// Ctrl+B: `**`.
    Bold,
    /// Ctrl+I: `*`.
    Italic,
    /// Ctrl+Shift+X: `~~`.
    Strike,
    /// Ctrl+Shift+H: `==`.
    Highlight,
    /// Ctrl+E: backticks.
    Code,
    /// Ctrl+K: `[text]()` (§20).
    Link,
}

/// What a formatting key does: the edits, and the selection afterwards (in
/// the edited line's bytes; empty for a cursor).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrapped {
    pub splices: Vec<Splice>,
    pub selection: Range<usize>,
}

/// How many `c` end `s`.
fn run_before(s: &str, c: u8) -> usize {
    s.bytes().rev().take_while(|b| *b == c).count()
}

/// How many `c` start `s`.
fn run_after(s: &str, c: u8) -> usize {
    s.bytes().take_while(|b| *b == c).count()
}

/// Whether runs of `l` and `r` emphasis characters hold italic (`n == 1`:
/// an odd run, `*x*` or `***x***`) or bold (`n == 2`: two or more).
fn emphasis(l: usize, r: usize, n: usize) -> bool {
    if n == 1 {
        l % 2 == 1 && r % 2 == 1
    } else {
        l >= 2 && r >= 2
    }
}

/// Undo a marker already around bytes `a..b` of `line`, if there is one:
/// either just outside the selection (`**|text|**`, what selecting rendered
/// text gives) or as its first and last characters (`|**text**|`). With an
/// empty selection, an empty pair around the cursor (`**|**`, the key
/// pressed twice) is taken out.
fn unwrap(line: &str, a: usize, b: usize, marker: Marker) -> Option<Wrapped> {
    let (before, sel, after) = (&line[..a], &line[a..b], &line[b..]);
    let outside = |n: usize, m: usize| Wrapped {
        splices: vec![Splice::new(a - n..a, ""), Splice::new(b..b + m, "")],
        selection: a - n..b - n,
    };
    let inside = |n: usize, m: usize| Wrapped {
        splices: vec![Splice::new(a..a + n, ""), Splice::new(b - m..b, "")],
        selection: a..b - n - m,
    };
    match marker {
        Marker::Bold | Marker::Italic => {
            let n = if marker == Marker::Bold { 2 } else { 1 };
            for c in *b"*_" {
                let (l, r) = (run_before(before, c), run_after(after, c));
                if emphasis(l, r, n) {
                    return Some(outside(n, n));
                }
                let (l, r) = (run_after(sel, c), run_before(sel, c));
                if l < sel.len() && emphasis(l, r, n) {
                    return Some(inside(n, n));
                }
            }
            None
        }
        Marker::Strike | Marker::Highlight => {
            let d = if marker == Marker::Strike { "~~" } else { "==" };
            if before.ends_with(d) && after.starts_with(d) {
                Some(outside(2, 2))
            } else if sel.len() > 4 && sel.starts_with(d) && sel.ends_with(d) {
                Some(inside(2, 2))
            } else {
                None
            }
        }
        Marker::Code => {
            let (l, r) = (run_before(before, b'`'), run_after(after, b'`'));
            if l > 0 && l == r {
                return Some(outside(l, r));
            }
            let (l, r) = (run_after(sel, b'`'), run_before(sel, b'`'));
            if l > 0 && l == r && sel.len() > 2 * l {
                // `` `` a`b `` ``: the padding spaces go with the fence.
                let inner = &sel[l..sel.len() - r];
                let pad = usize::from(
                    inner.len() >= 2
                        && inner.starts_with(' ')
                        && inner.ends_with(' ')
                        && inner.trim().len() + 2 == inner.len()
                        && (inner.trim().starts_with('`') || inner.trim().ends_with('`')),
                );
                return Some(inside(l + pad, r + pad));
            }
            None
        }
        Marker::Link => None,
    }
}

/// A formatting key on bytes `sel` of `line` (ED-17, §20).
///
/// - **With a selection** the key wraps it: `**text**`, `*text*`,
///   `~~text~~`, `==text==`, `` `text` `` (a longer fence, padded, when the
///   text has backticks of its own), and `[text]()` with the cursor between
///   the parentheses (Ctrl+K, §20). Spaces at the selection's ends stay
///   outside the markers (`** text**` isn't bold). The text stays selected.
/// - **Without one** it inserts the markers with the cursor between them;
///   Ctrl+K inserts `[]()` with the cursor between the brackets.
/// - **Toggling:** when the text is already wrapped in that marker (just
///   outside the selection, or as its first and last characters), the key
///   takes the markers off instead, so pressing it twice gives back the
///   original text. Bold and italic tell `**` from `*` by the length of the
///   run (`***x***` is both). Ctrl+K never unwraps.
pub fn wrap(line: &str, sel: Range<usize>, marker: Marker) -> Wrapped {
    let end = sel.end.min(line.len());
    let start = sel.start.min(end);
    let s = &line[start..end];
    let (a, b) = if s.trim().is_empty() {
        (end, end)
    } else {
        (
            start + s.len() - s.trim_start().len(),
            end - (s.len() - s.trim_end().len()),
        )
    };
    if let Some(done) = unwrap(line, a, b, marker) {
        return done;
    }
    let text = &line[a..b];
    let (open, close) = match marker {
        Marker::Bold => ("**".to_string(), "**".to_string()),
        Marker::Italic => ("*".to_string(), "*".to_string()),
        Marker::Strike => ("~~".to_string(), "~~".to_string()),
        Marker::Highlight => ("==".to_string(), "==".to_string()),
        Marker::Code => {
            let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            let fence = "`".repeat(longest + 1);
            let pad = if text.starts_with('`') || text.ends_with('`') {
                " "
            } else {
                ""
            };
            (format!("{fence}{pad}"), format!("{pad}{fence}"))
        }
        Marker::Link => {
            return if a == b {
                Wrapped {
                    splices: vec![Splice::new(a..a, "[]()")],
                    selection: a + 1..a + 1,
                }
            } else {
                Wrapped {
                    splices: vec![Splice::new(a..a, "["), Splice::new(b..b, "]()")],
                    selection: b + 3..b + 3,
                }
            };
        }
    };
    let shift = open.len();
    if a == b {
        return Wrapped {
            splices: vec![Splice::new(a..a, format!("{open}{close}"))],
            selection: a + shift..a + shift,
        };
    }
    Wrapped {
        splices: vec![Splice::new(a..a, open), Splice::new(b..b, close)],
        selection: a + shift..b + shift,
    }
}

/// Whether `text` is a URL for ED-17's paste rule: one word (no spaces or
/// control characters, no `<` or `>`) starting with `http://`, `https://`
/// or `ftp://` and something after it, or `mailto:` and an address.
/// Letter case in the scheme doesn't matter.
pub fn is_url(text: &str) -> bool {
    if text.is_empty()
        || text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '<' || c == '>')
    {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    ["http://", "https://", "ftp://"]
        .iter()
        .any(|s| lower.starts_with(s) && lower.len() > s.len())
        || lower
            .strip_prefix("mailto:")
            .is_some_and(|rest| rest.contains('@') && !rest.starts_with('@'))
}

/// The Markdown a paste of `pasted` over the selected text `selected`
/// makes, when it is a link (ED-17): `[selected](url)`, when `pasted`
/// (spaces around it ignored) is a URL and `selected` is text on one line
/// that isn't a URL itself. Spaces at the selection's ends stay outside the
/// brackets. A URL with unbalanced parentheses goes in angle brackets, so
/// the link still ends where it should. `None`: paste the text as it is.
pub fn paste_link(selected: &str, pasted: &str) -> Option<String> {
    let url = pasted.trim();
    let text = selected.trim();
    if text.is_empty()
        || selected.contains(['\n', '\r', '\u{2029}'])
        || is_url(text)
        || !is_url(url)
    {
        return None;
    }
    let mut depth = 0i32;
    let balanced = url.chars().all(|c| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        depth >= 0
    }) && depth == 0;
    let dest = if balanced {
        url.to_string()
    } else {
        format!("<{url}>")
    };
    let lead = &selected[..selected.len() - selected.trim_start().len()];
    let trail = &selected[selected.trim_end().len()..];
    Some(format!("{lead}[{text}]({dest}){trail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line after applying `e`, and where the cursor ends up.
    fn enter(line: &str, col: usize) -> Option<(String, usize)> {
        on_enter(line, col).map(|e| {
            let mut s = line.to_string();
            s.replace_range(e.range.clone(), &e.text);
            (s, e.range.start + e.text.len())
        })
    }

    fn enter_end(line: &str) -> Option<String> {
        enter(line, line.len()).map(|(s, _)| s)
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

    #[test]
    fn enter_continues_every_list_form() {
        assert_eq!(enter_end("- a").as_deref(), Some("- a\n- "));
        assert_eq!(enter_end("* a").as_deref(), Some("* a\n* "));
        assert_eq!(enter_end("+ a").as_deref(), Some("+ a\n+ "));
        assert_eq!(enter_end("1. a").as_deref(), Some("1. a\n2. "));
        assert_eq!(enter_end("9. a").as_deref(), Some("9. a\n10. "));
        assert_eq!(enter_end("1) a").as_deref(), Some("1) a\n2) "));
        assert_eq!(enter_end("07. a").as_deref(), Some("07. a\n08. "));
        assert_eq!(enter_end("09. a").as_deref(), Some("09. a\n10. "));
        assert_eq!(enter_end("-   wide").as_deref(), Some("-   wide\n-   "));
        assert_eq!(enter_end("-\ttab").as_deref(), Some("-\ttab\n-\t"));
    }

    #[test]
    fn enter_continues_tasks_open() {
        assert_eq!(enter_end("- [ ] a").as_deref(), Some("- [ ] a\n- [ ] "));
        assert_eq!(enter_end("- [x] a").as_deref(), Some("- [x] a\n- [ ] "));
        assert_eq!(enter_end("- [X] a").as_deref(), Some("- [X] a\n- [ ] "));
        assert_eq!(enter_end("3. [x] a").as_deref(), Some("3. [x] a\n4. [ ] "));
    }

    #[test]
    fn enter_keeps_nesting() {
        assert_eq!(enter_end("  - a").as_deref(), Some("  - a\n  - "));
        assert_eq!(enter_end("\t\t1. a").as_deref(), Some("\t\t1. a\n\t\t2. "));
        assert_eq!(enter_end("> - a").as_deref(), Some("> - a\n> - "));
        assert_eq!(
            enter_end("> >   - [x] a").as_deref(),
            Some("> >   - [x] a\n> >   - [ ] ")
        );
    }

    #[test]
    fn enter_on_an_empty_item_ends_the_list() {
        assert_eq!(enter("- ", 2), Some((String::new(), 0)));
        assert_eq!(enter("-", 1), Some((String::new(), 0)));
        assert_eq!(enter("  - ", 4), Some((String::new(), 0)));
        assert_eq!(enter("10. ", 4), Some((String::new(), 0)));
        assert_eq!(enter("- [ ] ", 6), Some((String::new(), 0)));
        assert_eq!(enter("- [x]", 5), Some((String::new(), 0)));
        assert_eq!(enter("> - ", 4), Some(("> ".to_string(), 2)));
        assert_eq!(enter("> > 1. ", 7), Some(("> > ".to_string(), 4)));
        // In the indentation: a plain line break.
        assert_eq!(enter("  - ", 1), None);
    }

    #[test]
    fn enter_splits_an_item_at_the_cursor() {
        assert_eq!(enter("- foobar", 5), Some(("- foo\n- bar".to_string(), 8)));
        assert_eq!(enter("- foo bar", 5), Some(("- foo\n- bar".to_string(), 8)));
        assert_eq!(
            enter("- [ ] a b", 7),
            Some(("- [ ] a\n- [ ] b".to_string(), 14))
        );
        // At the text's start: an empty item above.
        assert_eq!(enter("- foo", 2), Some(("- \n- foo".to_string(), 5)));
        // In the marker or before it: plain.
        assert_eq!(enter("- foo", 1), None);
        assert_eq!(enter("  - foo", 0), None);
        assert_eq!(enter("- [ ] foo", 4), None);
    }

    #[test]
    fn enter_continues_quotes_and_callouts() {
        assert_eq!(enter_end("> a").as_deref(), Some("> a\n> "));
        assert_eq!(enter_end("> > a").as_deref(), Some("> > a\n> > "));
        assert_eq!(enter_end(">a").as_deref(), Some(">a\n>"));
        assert_eq!(
            enter_end("> [!note] Title").as_deref(),
            Some("> [!note] Title\n> ")
        );
        assert_eq!(enter("> ab", 3), Some(("> a\n> b".to_string(), 6)));
        assert_eq!(enter("> ab", 1), None);
    }

    #[test]
    fn enter_on_an_empty_quote_line_ends_the_quote() {
        assert_eq!(enter("> ", 2), Some((String::new(), 0)));
        assert_eq!(enter(">", 1), Some((String::new(), 0)));
        assert_eq!(enter("> > ", 4), Some((String::new(), 0)));
        assert_eq!(enter("> ", 0), Some((String::new(), 0)));
    }

    #[test]
    fn enter_on_other_lines_is_plain() {
        assert_eq!(on_enter("plain text", 5), None);
        assert_eq!(on_enter("", 0), None);
        assert_eq!(on_enter("# Heading", 9), None);
        assert_eq!(on_enter("    code", 8), None);
        assert_eq!(on_enter("-x", 2), None);
    }

    fn apply(lines: &[&str], splices: &[LineSplice]) -> Vec<String> {
        let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        for s in splices.iter().rev() {
            out[s.line].replace_range(s.range.clone(), &s.text);
        }
        out
    }

    #[test]
    fn indent_nests_under_the_item_above() {
        let l = ["- a", "- b"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["- a", "  - b"]);
        let l = ["1. a", "2. b"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["1. a", "   2. b"]);
        let l = ["10. a", "11. b"];
        assert_eq!(
            apply(&l, &indent(&l, 1, 1).unwrap()),
            ["10. a", "    11. b"]
        );
        let l = ["- a", "  - b", "  - c"];
        assert_eq!(
            apply(&l, &indent(&l, 2, 2).unwrap()),
            ["- a", "  - b", "    - c"]
        );
        // A deeper line between: the sibling is still found.
        let l = ["- a", "  - x", "- b"];
        assert_eq!(
            apply(&l, &indent(&l, 2, 2).unwrap()),
            ["- a", "  - x", "  - b"]
        );
    }

    #[test]
    fn indent_follows_tabs_and_falls_back_to_the_marker() {
        let l = ["- a", "\t- b", "- c"];
        assert_eq!(
            apply(&l, &indent(&l, 2, 2).unwrap()),
            ["- a", "\t- b", "\t- c"]
        );
        let l = ["\t- b"];
        assert_eq!(apply(&l, &indent(&l, 0, 0).unwrap()), ["\t\t- b"]);
        // The first item: its own marker's width.
        let l = ["Intro", "1. a"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["Intro", "   1. a"]);
    }

    #[test]
    fn indent_takes_sub_items_and_continuations_along() {
        let l = ["- a", "- b", "  - c", "", "    more", "- d"];
        assert_eq!(
            apply(&l, &indent(&l, 1, 1).unwrap()),
            ["- a", "  - b", "    - c", "", "      more", "- d"]
        );
        // A selection over two items, then the last one's sub-item.
        let l = ["- a", "- b", "- c", "  - d", "e"];
        assert_eq!(
            apply(&l, &indent(&l, 1, 2).unwrap()),
            ["- a", "  - b", "  - c", "    - d", "e"]
        );
    }

    #[test]
    fn indent_in_a_quote_goes_after_the_markers() {
        let l = ["> - a", "> - b"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["> - a", ">   - b"]);
    }

    #[test]
    fn indent_and_outdent_leave_other_lines_to_gtk() {
        let l = ["plain", "- a"];
        assert_eq!(indent(&l, 0, 0), None);
        assert_eq!(outdent(&l, 0, 0), None);
    }

    #[test]
    fn outdent_moves_to_the_parent_level() {
        let l = ["- a", "  - b"];
        assert_eq!(apply(&l, &outdent(&l, 1, 1).unwrap()), ["- a", "- b"]);
        let l = ["1. a", "   - b", "     - c"];
        assert_eq!(
            apply(&l, &outdent(&l, 2, 2).unwrap()),
            ["1. a", "   - b", "   - c"]
        );
        let l = ["- a", "\t- b", "\t\t- c"];
        assert_eq!(
            apply(&l, &outdent(&l, 1, 1).unwrap()),
            ["- a", "- b", "\t- c"]
        );
        // No parent above: all the way out.
        let l = ["   - a"];
        assert_eq!(apply(&l, &outdent(&l, 0, 0).unwrap()), ["- a"]);
    }

    #[test]
    fn outdent_at_the_top_level_changes_nothing() {
        let l = ["- a", "- b"];
        assert_eq!(outdent(&l, 1, 1), Some(Vec::new()));
    }

    #[test]
    fn outdent_takes_sub_items_along() {
        let l = ["- a", "  - b", "    - c", "  - d"];
        assert_eq!(
            apply(&l, &outdent(&l, 1, 1).unwrap()),
            ["- a", "- b", "  - c", "  - d"]
        );
        let l = ["> - a", ">   - b"];
        assert_eq!(apply(&l, &outdent(&l, 1, 1).unwrap()), ["> - a", "> - b"]);
    }

    /// The line after `wrap`, and its selection as text with `|` marks.
    fn fmt(line: &str, sel: Range<usize>, m: Marker) -> String {
        let w = wrap(line, sel, m);
        let mut s = line.to_string();
        for sp in w.splices.iter().rev() {
            s.replace_range(sp.range.clone(), &sp.text);
        }
        let (a, b) = (w.selection.start, w.selection.end);
        if a == b {
            format!("{}|{}", &s[..a], &s[a..])
        } else {
            format!("{}|{}|{}", &s[..a], &s[a..b], &s[b..])
        }
    }

    #[test]
    fn wrap_wraps_a_selection_and_keeps_it_selected() {
        assert_eq!(fmt("a word b", 2..6, Marker::Bold), "a **|word|** b");
        assert_eq!(fmt("a word b", 2..6, Marker::Italic), "a *|word|* b");
        assert_eq!(fmt("a word b", 2..6, Marker::Strike), "a ~~|word|~~ b");
        assert_eq!(fmt("a word b", 2..6, Marker::Highlight), "a ==|word|== b");
        assert_eq!(fmt("a word b", 2..6, Marker::Code), "a `|word|` b");
    }

    #[test]
    fn wrap_inserts_markers_around_the_cursor() {
        assert_eq!(fmt("ab", 1..1, Marker::Bold), "a**|**b");
        assert_eq!(fmt("ab", 1..1, Marker::Italic), "a*|*b");
        assert_eq!(fmt("ab", 1..1, Marker::Strike), "a~~|~~b");
        assert_eq!(fmt("ab", 1..1, Marker::Highlight), "a==|==b");
        assert_eq!(fmt("ab", 1..1, Marker::Code), "a`|`b");
        assert_eq!(fmt("", 0..0, Marker::Bold), "**|**");
    }

    #[test]
    fn ctrl_k_makes_a_markdown_link() {
        assert_eq!(fmt("see docs now", 4..8, Marker::Link), "see [docs](|) now");
        assert_eq!(fmt("see ", 4..4, Marker::Link), "see [|]()");
        // Never unwraps.
        assert_eq!(fmt("[docs]()", 1..5, Marker::Link), "[[docs](|)]()");
    }

    #[test]
    fn wrap_keeps_spaces_outside_the_markers() {
        assert_eq!(fmt("a word b", 1..7, Marker::Bold), "a **|word|** b");
        // Only spaces selected: the markers go at its end.
        assert_eq!(fmt("a  b", 1..3, Marker::Bold), "a  **|**b");
        assert_eq!(fmt("a word b", 1..7, Marker::Link), "a [word](|) b");
    }

    #[test]
    fn wrap_toggles_markers_off() {
        // Just outside the selection (selecting rendered text).
        assert_eq!(fmt("a **word** b", 4..8, Marker::Bold), "a |word| b");
        assert_eq!(fmt("a *word* b", 3..7, Marker::Italic), "a |word| b");
        assert_eq!(fmt("a ~~word~~ b", 4..8, Marker::Strike), "a |word| b");
        assert_eq!(fmt("a ==word== b", 4..8, Marker::Highlight), "a |word| b");
        assert_eq!(fmt("a `word` b", 3..7, Marker::Code), "a |word| b");
        assert_eq!(fmt("a __word__ b", 4..8, Marker::Bold), "a |word| b");
        assert_eq!(fmt("a _word_ b", 3..7, Marker::Italic), "a |word| b");
        // The markers selected too.
        assert_eq!(fmt("a **word** b", 2..10, Marker::Bold), "a |word| b");
        assert_eq!(fmt("a ==word== b", 2..10, Marker::Highlight), "a |word| b");
        assert_eq!(fmt("a `word` b", 2..8, Marker::Code), "a |word| b");
        // An empty pair around the cursor: the key pressed twice.
        assert_eq!(fmt("a****b", 3..3, Marker::Bold), "a|b");
        assert_eq!(fmt("a**b", 2..2, Marker::Italic), "a|b");
        assert_eq!(fmt("a``b", 2..2, Marker::Code), "a|b");
        assert_eq!(fmt("a~~~~b", 3..3, Marker::Strike), "a|b");
    }

    #[test]
    fn wrap_tells_bold_from_italic() {
        // Italic inside bold, bold inside italic, and both at once.
        assert_eq!(fmt("**word**", 2..6, Marker::Italic), "***|word|***");
        assert_eq!(fmt("*word*", 1..5, Marker::Bold), "***|word|***");
        assert_eq!(fmt("***word***", 3..7, Marker::Bold), "*|word|*");
        assert_eq!(fmt("***word***", 3..7, Marker::Italic), "**|word|**");
        assert_eq!(fmt("**word**", 0..8, Marker::Italic), "*|**word**|*");
    }

    #[test]
    fn wrap_code_uses_a_longer_fence_around_backticks() {
        assert_eq!(fmt("a`b", 0..3, Marker::Code), "``|a`b|``");
        assert_eq!(fmt("`x`", 0..3, Marker::Code), "|x|");
        assert_eq!(fmt("x `a` y", 2..5, Marker::Code), "x |a| y");
        assert_eq!(fmt("``a``", 0..5, Marker::Code), "|a|");
        assert_eq!(fmt("`` `a ``", 0..8, Marker::Code), "|`a|");
        let w = wrap("`a", 0..2, Marker::Code);
        assert_eq!(w.splices[0].text, "`` ");
        assert_eq!(w.splices[1].text, " ``");
    }

    #[test]
    fn wrap_works_on_multibyte_text() {
        assert_eq!(fmt("é café ü", 3..8, Marker::Bold), "é **|café|** ü");
    }

    #[test]
    fn urls() {
        for u in [
            "https://example.com",
            "http://x.org/a?b=c#d",
            "HTTPS://EXAMPLE.COM",
            "ftp://files.example.com/a",
            "mailto:ben@example.com",
            "https://en.wikipedia.org/wiki/Rust_(programming_language)",
        ] {
            assert!(is_url(u), "{u}");
        }
        for u in [
            "",
            "https://",
            "example.com",
            "www.example.com",
            "https://a b",
            "see https://x.org",
            "mailto:",
            "mailto:@x",
            "javascript:alert(1)",
            "https://x.org/<b>",
            "file:///etc/passwd",
        ] {
            assert!(!is_url(u), "{u}");
        }
    }

    #[test]
    fn a_url_pasted_over_text_makes_a_link() {
        assert_eq!(
            paste_link("docs", "https://example.com").as_deref(),
            Some("[docs](https://example.com)")
        );
        assert_eq!(
            paste_link("docs", "  https://example.com\n").as_deref(),
            Some("[docs](https://example.com)")
        );
        assert_eq!(
            paste_link(" docs ", "https://x.org").as_deref(),
            Some(" [docs](https://x.org) ")
        );
        assert_eq!(
            paste_link("Rust", "https://en.wikipedia.org/wiki/Rust_(lang)").as_deref(),
            Some("[Rust](https://en.wikipedia.org/wiki/Rust_(lang))")
        );
        assert_eq!(
            paste_link("odd", "https://x.org/a)b").as_deref(),
            Some("[odd](<https://x.org/a)b>)")
        );
    }

    #[test]
    fn other_pastes_are_verbatim() {
        assert_eq!(paste_link("", "https://x.org"), None);
        assert_eq!(paste_link("   ", "https://x.org"), None);
        assert_eq!(paste_link("docs", "plain words"), None);
        assert_eq!(paste_link("two\nlines", "https://x.org"), None);
        assert_eq!(paste_link("https://old.org", "https://x.org"), None);
        assert_eq!(paste_link("docs", "https://x.org and more"), None);
    }
}
