//! Writing helpers (spec ED-17, §20 "Decided while planning milestone 7"):
//! what Enter does on a list or quote line, list indent and outdent, the
//! formatting keys' markers, and the URL-paste rule. Pure text in, edits
//! out; the editor applies each result as one undo step.
//!
//! Every result is a set of [`Splice`]s: byte ranges of a line and the text
//! that replaces them. Line breaks in inserted text are `"\n"`; the editor
//! converts them to the note's line ending as they go in (FILE-01).

use crate::markdown::columns;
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
///
/// This is the line on its own; [`on_enter_in`] adds the nesting rules
/// (an empty nested item outdents first), which need the lines above.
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

/// Byte where the first `depth` quote markers of `line` (with the spaces
/// around them) end.
fn quote_end(line: &str, depth: usize) -> usize {
    if depth == 0 {
        return 0;
    }
    let b = line.as_bytes();
    let (mut at, mut seen) = (0, 0);
    while at < b.len() && seen < depth {
        if b[at] == b'>' {
            seen += 1;
            at += 1;
            if at < b.len() && is_blank(b[at]) {
                at += 1;
            }
        } else {
            at += 1;
        }
    }
    at
}

/// Enter at byte `cursor_col` of line `line` of `lines` (ED-17, §20, Ben's
/// ruling of 2026-11-29), as line splices; the cursor ends after the text
/// they insert (or where they deleted). `None`: a plain line break.
///
/// As [`on_enter`], except for nesting: **an empty nested item outdents one
/// level** (as Shift+Tab, [`outdent`]), and only an empty top-level item
/// ends the list. Likewise **an empty `>` line in a nested quote** drops one
/// `>` (`> > ` → `> `), and only an empty `>` line at the first level ends
/// the quote. Only the nested-item case reads the lines above (for the
/// item's parent); otherwise `lines` may hold just the cursor's line.
pub fn on_enter_in(lines: &[&str], line: usize, cursor_col: usize) -> Option<Vec<LineSplice>> {
    let text = *lines.get(line)?;
    let e = on_enter(text, cursor_col)?;
    let p = prefix(text);
    let one = |range: Range<usize>, t: String| {
        Some(vec![LineSplice {
            line,
            range,
            text: t,
        }])
    };
    match p.item {
        // Nested means under a parent item, not merely indented: ` - `
        // after ` - a` is top-level and ends the list.
        Some(it)
            if text[it.content..].trim().is_empty()
                && it.marker > p.quote
                && above(
                    &lines.iter().map(|l| lead(l)).collect::<Vec<_>>(),
                    line,
                    true,
                )
                .0
                .is_some() =>
        {
            outdent(lines, line, line)
        }
        None if p.depth > 1 && text[p.quote..].trim().is_empty() => one(
            0..text.len(),
            text[..quote_end(text, p.depth - 1)].to_string(),
        ),
        _ => {
            // A continued ordered item: the list's later items follow it.
            let touched = if e.text.contains('\n') && p.item.is_some() {
                vec![line + 1]
            } else {
                Vec::new()
            };
            let primary = vec![LineSplice {
                line,
                range: e.range,
                text: e.text,
            }];
            Some(finish(lines, primary, &touched, &[]))
        }
    }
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

fn ordered_delim(leads: &[Lead], k: usize) -> Option<char> {
    match leads.get(k).and_then(|l| l.item) {
        Some(Item {
            kind: ItemKind::Ordered { delim, .. },
            ..
        }) => Some(delim),
        _ => None,
    }
}

/// The ordered list line `t` is an item of, as its items' lines in order
/// (the items at one indentation, one delimiter, under one parent, in one
/// quote level). Empty when `t` isn't an ordered item. Linear in the lines
/// it passes: callers skip lines already found in a list (PERF-01).
fn list_of(leads: &[Lead], t: usize) -> Vec<usize> {
    let Some(delim) = ordered_delim(leads, t) else {
        return Vec::new();
    };
    let (c, d) = (leads[t].cols, leads[t].depth);
    // Some(true): a member of the list, Some(false): inside it (blank,
    // deeper, or another list's), None: the list ended.
    let step = |j: usize| {
        let l = &leads[j];
        if l.blank {
            Some(false)
        } else if l.depth != d {
            None
        } else if l.item.is_some() && l.cols == c {
            (ordered_delim(leads, j) == Some(delim)).then_some(true)
        } else {
            (l.cols > c).then_some(false)
        }
    };
    let mut group = Vec::new();
    for j in (0..t).rev() {
        match step(j) {
            Some(true) => group.push(j),
            Some(false) => {}
            None => break,
        }
    }
    group.reverse();
    group.push(t);
    for j in t + 1..leads.len() {
        match step(j) {
            Some(true) => group.push(j),
            Some(false) => {}
            None => break,
        }
    }
    group
}

/// How an ordered list started before an edit deleted its first item(s):
/// the list keeps it ([`deleted_starts`], [`renumber_edited`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListStart {
    /// Where the list's first item that the deletion leaves has its marker
    /// (row, byte column). [`deleted_starts`] gives it in the text before
    /// the deletion; the caller moves it to the text after (the row only
    /// changes), and [`renumber_edited`] gives the start to the list whose
    /// first item is on that row.
    pub row: usize,
    pub col: usize,
    /// The items' indentation in columns, and quote depth.
    cols: usize,
    depth: usize,
    delim: char,
    /// The first item's number, and its width when written with leading
    /// zeros (0 otherwise).
    number: u64,
    width: usize,
}

/// Before a deletion from `from` to `to` (row and byte column) of
/// `lines`: the starts of the ordered lists whose first item(s) it deletes
/// and that keep an item after it, for [`renumber_edited`] afterwards. A
/// list it deletes whole gives its start to nothing. `real(row)` says
/// whether a row may count as a list item at all (the editor: not code,
/// front matter or a table); it is asked only about item rows.
pub fn deleted_starts(
    lines: &[&str],
    from: (usize, usize),
    to: (usize, usize),
    real: impl Fn(usize) -> bool,
) -> Vec<ListStart> {
    if lines.is_empty() {
        return Vec::new();
    }
    let leads: Vec<Lead> = lines.iter().map(|l| lead(l)).collect();
    let last = to.0.min(lines.len() - 1);
    let gone = |r: usize, it: &Item| {
        (r > from.0 || from.1 <= it.marker) && (r < to.0 || to.1 >= it.marker_end)
    };
    let mut seen = vec![false; lines.len()];
    let mut out = Vec::new();
    for r in from.0..=last {
        if seen[r] || ordered_delim(&leads, r).is_none() {
            continue;
        }
        let Some(it) = leads[r].item else { continue };
        if !gone(r, &it) {
            continue;
        }
        let group = list_of(&leads, r);
        for &m in &group {
            seen[m] = true;
        }
        // Its first item must be the one deleted, and one must survive.
        if group.first() != Some(&r) || !real(r) {
            continue;
        }
        let survivor = group.iter().copied().find(|&m| {
            leads[m]
                .item
                .is_some_and(|mi| m > to.0 || (m == to.0 && mi.marker >= to.1))
        });
        let Some(m) = survivor.filter(|&m| real(m)) else {
            continue;
        };
        let ItemKind::Ordered {
            number,
            digits,
            delim,
        } = it.kind
        else {
            continue;
        };
        let padded = digits > 1 && lines[r][it.marker..it.marker_end].starts_with('0');
        out.push(ListStart {
            row: m,
            col: leads[m].item.map_or(0, |mi| mi.marker),
            cols: leads[r].cols,
            depth: leads[r].depth,
            delim,
            number,
            width: if padded { digits } else { 0 },
        });
    }
    out
}

/// Renumber the ordered lists `touched` lines of `lines` are in (ED-17, §20):
/// each list (the items at one indentation, one delimiter,
/// under one parent) counts up from its first item's number, keeping the
/// delimiter and, when the first item is written with leading zeros, the
/// width (`08.` → `09.`). A list whose first item is in `reset` starts at 1
/// instead: CommonMark only lets an ordered list start inside an item's
/// text at 1 (`1. a` / `   2. b` is `a 2. b`). A list whose first item is
/// on a `keep` start's row, at its indentation, depth and delimiter, takes
/// that start instead. Splices are on `lines` as given, then the lines of
/// the lists that took a kept start. Each list is worked out once, however
/// many of its lines are touched (PERF-01).
fn renumber(
    lines: &[String],
    touched: &[usize],
    reset: &[usize],
    keep: &[ListStart],
) -> (Vec<LineSplice>, Vec<usize>) {
    let leads: Vec<Lead> = lines.iter().map(|l| lead(l)).collect();
    let mut seen = vec![false; lines.len()];
    let mut out = Vec::new();
    let mut kept_lines = Vec::new();
    for &t in touched {
        if t >= lines.len() || seen[t] {
            continue;
        }
        let group = list_of(&leads, t);
        for &m in &group {
            seen[m] = true;
        }
        let Some(&g0) = group.first() else { continue };
        let Some(Item {
            kind:
                ItemKind::Ordered {
                    number,
                    digits,
                    delim,
                },
            marker,
            marker_end,
            ..
        }) = leads[g0].item
        else {
            continue;
        };
        let kept = keep.iter().find(|s| {
            s.row == g0
                && s.cols == leads[g0].cols
                && s.depth == leads[g0].depth
                && s.delim == delim
        });
        let (start, width) = if let Some(k) = kept {
            kept_lines.extend(&group);
            (k.number, k.width)
        } else {
            let padded = digits > 1 && lines[g0][marker..marker_end].starts_with('0');
            let start = if reset.contains(&g0) { 1 } else { number };
            (start, if padded { digits } else { 0 })
        };
        for (i, &m) in group.iter().enumerate() {
            let it = leads[m].item.expect("a member is an item");
            let want = format!("{:0width$}", start.saturating_add(i as u64));
            if lines[m][it.marker..it.marker_end - 1] != want {
                out.push(LineSplice {
                    line: m,
                    range: it.marker..it.marker_end - 1,
                    text: want,
                });
            }
        }
    }
    (out, kept_lines)
}

/// Renumber after a plain text edit that added or removed a line break
/// (ED-17, §20 "Ordered lists are renumbered"): rows `first..=last` of
/// `lines` are what the edit left changed (the joined line of a deletion,
/// or the lines an insertion made), and the ordered lists they and the
/// lines just above and below are in count up from
/// their first item's number, as [`renumber`] does for Enter. A list whose
/// first item(s) the edit deleted keeps its start: `starts`
/// ([`deleted_starts`], rows moved to the text after the edit) give it to
/// the list whose first item is on the start's row. Lists the edit didn't
/// reach keep their numbers. Splices are on `lines`, one per changed number
/// (none: nothing to change), then the lines of the lists that took a kept
/// start: a sub-list's new first item that doesn't start at 1 reads as text
/// until it does, so the editor may renumber those lines where the parser
/// sees an item's lazy text.
pub fn renumber_edited(
    lines: &[&str],
    first: usize,
    last: usize,
    starts: &[ListStart],
) -> (Vec<LineSplice>, Vec<usize>) {
    if lines.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let last = last.min(lines.len() - 1);
    let first = first.min(last);
    let below = (last + 1).min(lines.len() - 1);
    let mut touched: Vec<usize> = (first.saturating_sub(1)..=below).collect();
    touched.extend(starts.iter().map(|s| s.row));
    let owned: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let (mut out, kept) = renumber(&owned, &touched, &[], starts);
    out.sort_by_key(|s| (s.line, s.range.start));
    (out, kept)
}

/// `primary` (splices on `lines`) plus the renumbering of the lists the
/// edited text has at `touched` (line numbers after `primary` is applied;
/// an Enter adds a line), with `reset` lines starting their list at 1. The
/// renumbering's splices are put back into `lines`' coordinates, or into
/// the text `primary` inserts for a new line. Sorted by position, ready to
/// apply last to first.
fn finish(
    lines: &[&str],
    mut primary: Vec<LineSplice>,
    touched: &[usize],
    reset: &[usize],
) -> Vec<LineSplice> {
    primary.sort_by_key(|s| (s.line, s.range.start));
    // The edited lines, and which of `lines` (and which piece of its
    // result, an inserted line break splits it) each came from.
    let mut new: Vec<String> = Vec::new();
    let mut origin: Vec<(usize, usize)> = Vec::new();
    for (k, l) in lines.iter().enumerate() {
        let mut s = l.to_string();
        for sp in primary.iter().filter(|p| p.line == k).rev() {
            s.replace_range(sp.range.clone(), &sp.text);
        }
        for (i, piece) in s.split('\n').enumerate() {
            new.push(piece.to_string());
            origin.push((k, i));
        }
    }
    let mut extra = Vec::new();
    for n in renumber(&new, touched, reset, &[]).0 {
        let Some(&(k, piece)) = origin.get(n.line) else {
            continue;
        };
        let mine: Vec<usize> = (0..primary.len())
            .filter(|&i| primary[i].line == k)
            .collect();
        match mine[..] {
            [] => extra.push(LineSplice { line: k, ..n }),
            [i] => {
                let sp = &mut primary[i];
                let pieces = sp.text.matches('\n').count();
                if pieces == 0 {
                    if n.range.end <= sp.range.start {
                        extra.push(LineSplice { line: k, ..n });
                    } else if n.range.start >= sp.range.start + sp.text.len() {
                        let back = sp.range.end + n.range.start - (sp.range.start + sp.text.len());
                        let len = n.range.len();
                        extra.push(LineSplice {
                            line: k,
                            range: back..back + len,
                            text: n.text,
                        });
                    }
                } else if piece == 0 && n.range.end <= sp.range.start {
                    extra.push(LineSplice { line: k, ..n });
                } else {
                    // A number in the text the splice inserts: change it there.
                    let at = if piece == 0 {
                        n.range.start.checked_sub(sp.range.start)
                    } else {
                        sp.text
                            .match_indices('\n')
                            .nth(piece - 1)
                            .map(|(p, _)| p + 1 + n.range.start)
                    };
                    if let Some(at) = at
                        && at + n.range.len() <= sp.text.len()
                    {
                        sp.text.replace_range(at..at + n.range.len(), &n.text);
                    }
                }
            }
            // More than one primary splice on a line: no caller makes
            // that (Enter has one, indent one per line), so a number
            // there isn't mapped back.
            _ => debug_assert!(false, "renumbering on a line with several splices"),
        }
    }
    primary.extend(extra);
    primary.sort_by_key(|s| (s.line, s.range.start));
    primary
}

/// Tab on a list item (ED-17): lines `first..=last` of `lines` (the
/// cursor's line, or the selection's), with the sub-items below the last,
/// move one level in. `None` when `first` isn't a list item (the key isn't
/// the list's).
///
/// The indent unit follows the list: a tab when its items are indented with
/// tabs, else the width of the item above's marker and the space after it
/// (`- ` is two columns, `1. ` three, `10. ` four), which is what nests the
/// item under it in CommonMark. The first item of a list has nothing above
/// to nest under: the key is taken and nothing changes (an empty list), as
/// Shift+Tab at the top level. An ordered item that becomes the first item
/// at its new level is renumbered to 1 ([`renumber`]). Blank lines
/// are left alone.
pub fn indent(lines: &[&str], first: usize, last: usize) -> Option<Vec<LineSplice>> {
    let leads: Vec<Lead> = lines.iter().map(|l| lead(l)).collect();
    let me = leads.get(first)?;
    me.item?;
    let last = last.clamp(first, lines.len() - 1);
    let (sibling, tabbed) = above(&leads, first, false);
    let (Some(_), Some(s)) = (sibling, sibling.and_then(|k| leads[k].item)) else {
        return Some(Vec::new());
    };
    let own_tab = lines[first][me.quote..me.ws_end].contains('\t');
    let unit = if own_tab || tabbed {
        "\t".to_string()
    } else {
        " ".repeat((s.after_marker - s.marker).max(1))
    };
    let (_, end) = block(lines, &leads, first, last);
    let mut out = Vec::new();
    for k in (first..=end).filter(|&k| !leads[k].blank && leads[k].depth == me.depth) {
        out.push(LineSplice {
            line: k,
            range: leads[k].quote..leads[k].quote,
            text: unit.clone(),
        });
    }
    // The moved items' new list, and the old one they left.
    let mut touched: Vec<usize> = (first..=end).collect();
    touched.extend((end + 1..lines.len()).find(|&k| !leads[k].blank));
    Some(finish(lines, out, &touched, &[first]))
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
    let out: Vec<LineSplice> = (first..=end)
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
        .collect();
    // The old sibling below now follows the moved item, deeper than it: it
    // becomes its first sub-item when the moved item had none (sub-items
    // below the selection, moved along, come first instead).
    let next = (end + 1..lines.len()).find(|&k| !leads[k].blank);
    let had_items = (last + 1..=end).any(|k| leads[k].item.is_some());
    let reset: Vec<usize> = next
        .filter(|&k| !had_items && leads[k].depth == me.depth && leads[k].cols > target)
        .into_iter()
        .collect();
    let mut touched: Vec<usize> = (first..=end).collect();
    touched.extend(next);
    Some(finish(lines, out, &touched, &reset))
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

/// The lengths of the runs of `c` in `s`, in order.
fn runs(s: &str, c: u8) -> Vec<usize> {
    let mut out = Vec::new();
    let mut n = 0;
    for b in s.bytes() {
        if b == c {
            n += 1;
        } else if n > 0 {
            out.push(n);
            n = 0;
        }
    }
    if n > 0 {
        out.push(n);
    }
    out
}

/// Whether `c` is a letter or digit (`_` emphasis can't open or close
/// inside a word: `my_var_name`).
fn wordy(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// Undo a marker already around bytes `a..b` of `line`, if there is one:
/// either just outside the selection (`**|text|**`, what selecting rendered
/// text gives) or as its first and last characters (`|**text**|`). With an
/// empty selection, an empty pair around the cursor (`**|**`, the key
/// pressed twice) is taken out.
///
/// The markers must open a span: the runs of that marker before them on the
/// line pair up (so `` `a`|`b` `` and `` `a`b`c` `` don't count). The text
/// between them must not hold the marker itself (a selection from one span
/// into the next), and `_` must not sit inside a word.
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
    // Runs are counted after the line's list or quote prefix: a `*` bullet
    // isn't an emphasis marker.
    let skip = {
        let p = prefix(line);
        p.item.map_or(p.quote, |it| it.content).min(a)
    };
    let even = |upto: usize, c: u8| runs(&line[skip.min(upto)..upto], c).len().is_multiple_of(2);
    match marker {
        Marker::Bold | Marker::Italic => {
            let n = if marker == Marker::Bold { 2 } else { 1 };
            let holds = |inner: &str, c: u8| runs(inner, c).iter().any(|&k| emphasis(k, k, n));
            for c in *b"*_" {
                let flanked = |pre: &str, post: &str| {
                    c != b'_' || !(wordy(pre.chars().next_back()) || wordy(post.chars().next()))
                };
                let (l, r) = (run_before(before, c), run_after(after, c));
                if emphasis(l, r, n)
                    && even(a - l, c)
                    && !holds(sel, c)
                    && flanked(&before[..a - l], &after[r..])
                {
                    return Some(outside(n, n));
                }
                let (l, r) = (run_after(sel, c), run_before(sel, c));
                if l < sel.len()
                    && emphasis(l, r, n)
                    && even(a, c)
                    && !holds(&sel[l..sel.len() - r], c)
                    && flanked(before, after)
                {
                    return Some(inside(n, n));
                }
            }
            None
        }
        Marker::Strike | Marker::Highlight => {
            let d = if marker == Marker::Strike { "~~" } else { "==" };
            let pairs = |s: &str| s.matches(d).count().is_multiple_of(2);
            if before.ends_with(d)
                && after.starts_with(d)
                && pairs(&before[..a - 2])
                && !sel.contains(d)
            {
                Some(outside(2, 2))
            } else if sel.len() > 4
                && sel.starts_with(d)
                && sel.ends_with(d)
                && pairs(before)
                && !sel[2..sel.len() - 2].contains(d)
            {
                Some(inside(2, 2))
            } else {
                None
            }
        }
        Marker::Code => {
            let holds = |inner: &str, k: usize| runs(inner, b'`').contains(&k);
            let (l, r) = (run_before(before, b'`'), run_after(after, b'`'));
            if l > 0 && l == r && even(a - l, b'`') && !holds(sel, l) {
                return Some(outside(l, r));
            }
            let (l, r) = (run_after(sel, b'`'), run_before(sel, b'`'));
            if l > 0
                && l == r
                && sel.len() > 2 * l
                && even(a, b'`')
                && !holds(&sel[l..sel.len() - r], l)
            {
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
///   Ctrl+K inserts `[]()` with the cursor between the brackets. The open
///   and close markers are always separate splices (in order; at a cursor,
///   both at the same place), so each key is its own undo step.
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
                // Two inserts, not one: GTK's undo history merges a single
                // insert with the word typed just before it.
                Wrapped {
                    splices: vec![Splice::new(a..a, "["), Splice::new(a..a, "]()")],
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
    // At a cursor the open and close markers are two splices at the same
    // place (applied back to front, close first): GTK's undo history merges
    // a single insert with the word typed just before it, so one insert
    // would undo together with that word.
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

/// Whether every `[` in `text` is closed by a `]` after it (escaped ones
/// don't count): link text can hold balanced brackets only.
fn brackets_balance(text: &str) -> bool {
    let mut depth = 0i32;
    let mut escaped = false;
    for c in text.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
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
        || !brackets_balance(text)
        || text.ends_with('\\')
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

/// Where an inserted block goes (ED-13): `splice` on the cursor's line, with
/// the block starting `block_at` bytes into `splice.text`, at the start of a
/// line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub splice: Splice,
    pub block_at: usize,
}

/// Put `block` (lines joined with `"\n"`) at the cursor's line `line`, with
/// `prev` and `next` the lines around it (`None` at the note's start or
/// end). On a blank line the block replaces it; on a line with text it goes
/// on a new line after it. Either way a blank line separates it from text
/// before and after it (ED-13: `---` under a paragraph would be a heading
/// underline, and a table straight after a paragraph line would be read
/// into it). At the very top of the note, a block whose first line is a
/// dash rule (`---`, a divider) gets a blank line before it too, or it
/// would open front matter; other blocks (a table, a callout) can start the
/// note. Line breaks are `"\n"`; the editor converts them (FILE-01).
pub fn place_block(prev: Option<&str>, line: &str, next: Option<&str>, block: &str) -> Placed {
    let text = |s: Option<&str>| s.is_some_and(|s| !s.trim().is_empty());
    let after = if text(next) { "\n" } else { "" };
    if line.trim().is_empty() {
        let first = block.lines().next().unwrap_or("").trim();
        let rule = first.len() >= 3 && first.bytes().all(|b| b == b'-');
        let before = if text(prev) || (prev.is_none() && rule) {
            "\n"
        } else {
            ""
        };
        Placed {
            splice: Splice::new(0..line.len(), format!("{before}{block}{after}")),
            block_at: before.len(),
        }
    } else {
        Placed {
            splice: Splice::new(line.len()..line.len(), format!("\n\n{block}{after}")),
            block_at: 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The note after placing `block` at `line` of `note`.
    fn placed(note: &str, line: usize, block: &str) -> (String, usize) {
        let lines: Vec<&str> = note.split('\n').collect();
        let p = place_block(
            line.checked_sub(1).map(|l| lines[l]),
            lines[line],
            lines.get(line + 1).copied(),
            block,
        );
        let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        out[line].replace_range(p.splice.range.clone(), &p.splice.text);
        let joined = out.join("\n");
        let before: usize = lines[..line].iter().map(|l| l.len() + 1).sum();
        (joined, before + p.splice.range.start + p.block_at)
    }

    #[test]
    fn place_block_keeps_a_blank_line_around_the_block() {
        let b = "B1\nB2";
        // On a blank line between paragraphs: blank lines added both sides.
        let (t, at) = placed("a\n\nc", 1, b);
        assert_eq!(t, "a\n\nB1\nB2\n\nc");
        assert_eq!(&t[at..at + 2], "B1");
        // A blank line already there on each side: none added.
        assert_eq!(placed("a\n\n\n\nc", 2, b).0, "a\n\nB1\nB2\n\nc");
        // At the note's start and end.
        assert_eq!(placed("", 0, b).0, "B1\nB2");
        assert_eq!(placed("a\n", 1, b).0, "a\n\nB1\nB2");
        // On a line with text: on a new line after it.
        let (t, at) = placed("a\nc", 0, b);
        assert_eq!(t, "a\n\nB1\nB2\n\nc");
        assert_eq!(&t[at..at + 2], "B1");
        assert_eq!(placed("a", 0, b).0, "a\n\nB1\nB2");
        assert_eq!(placed("a\n", 0, b).0, "a\n\nB1\nB2\n");
        // A line of spaces is blank, and goes.
        assert_eq!(placed("a\n  \n", 1, b).0, "a\n\nB1\nB2\n");
        // At the note's top, a divider would open front matter: a blank
        // line goes first. A table or callout can start the note.
        let (t, at) = placed("", 0, "---");
        assert_eq!(t, "\n---");
        assert_eq!(&t[at..], "---");
        assert_eq!(placed("\nb", 0, "---").0, "\n---\n\nb");
        assert_eq!(placed("", 0, "| a |\n|---|").0, "| a |\n|---|");
        assert_eq!(placed("", 0, "> [!note] Note\n> ").0, "> [!note] Note\n> ");
        // Not at the top, the line before does it.
        assert_eq!(placed("\n\n", 1, "---").0, "\n---\n");
    }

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

    /// The lines after Enter through [`on_enter_in`], line breaks split.
    fn enter_in(lines: &[&str], line: usize, col: usize) -> Option<Vec<String>> {
        on_enter_in(lines, line, col).map(|sp| {
            apply(lines, &sp)
                .join("\n")
                .split('\n')
                .map(String::from)
                .collect()
        })
    }

    #[test]
    fn enter_on_an_empty_nested_item_outdents_it() {
        // One level out; only the top level ends the list.
        let l = ["- a", "  - b", "    - "];
        assert_eq!(enter_in(&l, 2, 6).unwrap(), ["- a", "  - b", "  - "]);
        let l = ["- a", "  - "];
        assert_eq!(enter_in(&l, 1, 4).unwrap(), ["- a", "- "]);
        let l = ["- a", "- "];
        assert_eq!(enter_in(&l, 1, 2).unwrap(), ["- a", ""]);
        let l = ["1. a", "   1. "];
        assert_eq!(enter_in(&l, 1, 6).unwrap(), ["1. a", "2. "]);
        let l = ["> - a", ">   - "];
        assert_eq!(enter_in(&l, 1, 6).unwrap(), ["> - a", "> - "]);
        // N4: indented, but with no parent item: top level, so it ends.
        let l = [" - a", " - "];
        assert_eq!(enter_in(&l, 1, 3).unwrap(), [" - a", ""]);
        // Not empty: continues as before, on the line alone.
        let l = ["  - b"];
        assert_eq!(enter_in(&l, 0, 5).unwrap(), ["  - b", "  - "]);
    }

    #[test]
    fn enter_on_an_empty_nested_quote_line_drops_one_level() {
        assert_eq!(enter_in(&["> > "], 0, 4).unwrap(), ["> "]);
        assert_eq!(enter_in(&["> > > "], 0, 6).unwrap(), ["> > "]);
        assert_eq!(enter_in(&[">>"], 0, 2).unwrap(), [">"]);
        assert_eq!(enter_in(&["> "], 0, 2).unwrap(), [""]);
        assert_eq!(enter_in(&["> > a"], 0, 5).unwrap(), ["> > a", "> > "]);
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
        // An ordered item that becomes the first at its level starts at 1,
        // or CommonMark reads it as the parent's text.
        let l = ["1. a", "2. b"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["1. a", "   1. b"]);
        let l = ["10. a", "11. b"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["10. a", "    1. b"]);
        let l = ["1. a", "02) b"];
        assert_eq!(apply(&l, &indent(&l, 1, 1).unwrap()), ["1. a", "   01) b"]);
        // Joining sub-items already there: the number stays.
        let l = ["1. a", "   1. x", "2. b"];
        assert_eq!(
            apply(&l, &indent(&l, 2, 2).unwrap()),
            ["1. a", "   1. x", "   2. b"]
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
        let l = ["- a", "\t- x", "\t- b"];
        assert_eq!(
            apply(&l, &indent(&l, 2, 2).unwrap()),
            ["- a", "\t- x", "\t\t- b"]
        );
        // The first item has nothing to nest under: taken, no change.
        let l = ["Intro", "1. a"];
        assert_eq!(indent(&l, 1, 1), Some(Vec::new()));
        let l = ["- a", "  - b"];
        assert_eq!(indent(&l, 1, 1), Some(Vec::new()));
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
    fn outdent_renumbers_the_item_that_becomes_a_first_sub_item() {
        let l = ["1. a", "   1. x", "   2. y"];
        assert_eq!(
            apply(&l, &outdent(&l, 1, 1).unwrap()),
            ["1. a", "2. x", "   1. y"]
        );
        // The moved item keeps its own sub-items first; it counts on from
        // the list it joins.
        let l = ["1. a", "   1. x", "      1. z", "   2. y"];
        assert_eq!(
            apply(&l, &outdent(&l, 1, 1).unwrap()),
            ["1. a", "2. x", "   1. z", "   2. y"]
        );
    }

    #[test]
    fn outdent_of_a_selection_renumbers_the_line_after_it() {
        // N3: x and y move out; z becomes y's first sub-item.
        let l = ["1. a", "   1. x", "   2. y", "   3. z"];
        assert_eq!(
            apply(&l, &outdent(&l, 1, 2).unwrap()),
            ["1. a", "2. x", "3. y", "   1. z"]
        );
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

    /// Enter on `lines[line]` at `col`, the whole result as lines.
    fn enter_all(lines: &[&str], line: usize, col: usize) -> Vec<String> {
        enter_in(lines, line, col).unwrap()
    }

    #[test]
    fn enter_renumbers_the_items_below() {
        // The top level continues after nested items.
        let l = ["1. a", "2. b", "3. c"];
        assert_eq!(enter_all(&l, 0, 4), ["1. a", "2. ", "3. b", "4. c"]);
        let l = [
            "1. Something",
            "1. Else",
            "2. Really",
            "3. x",
            "4. Other",
            "   1. Sub",
            "   2. ",
        ];
        // Enter after "Else": every later item counts on from the first.
        assert_eq!(
            enter_all(&l, 1, 7),
            [
                "1. Something",
                "2. Else",
                "3. ",
                "4. Really",
                "5. x",
                "6. Other",
                "   1. Sub",
                "   2. "
            ]
        );
        // Mid list in a nested list: only that list.
        let l = ["1. a", "   1. x", "   2. y", "   3. z", "2. b"];
        assert_eq!(
            enter_all(&l, 1, 8),
            ["1. a", "   1. x", "   2. ", "   3. y", "   4. z", "2. b"]
        );
        // At the end of the list nothing below changes.
        let l = ["1. a", "2. b", "", "para"];
        assert_eq!(enter_all(&l, 1, 4), ["1. a", "2. b", "3. ", "", "para"]);
    }

    #[test]
    fn enter_renumbering_keeps_delimiters_and_zero_padding() {
        let l = ["1) a", "2) b"];
        assert_eq!(enter_all(&l, 0, 4), ["1) a", "2) ", "3) b"]);
        let l = ["08. a", "09. b", "10. c"];
        assert_eq!(enter_all(&l, 0, 5), ["08. a", "09. ", "10. b", "11. c"]);
        let l = ["099. a", "100. b"];
        assert_eq!(enter_all(&l, 0, 6), ["099. a", "100. ", "101. b"]);
        // Another delimiter below is another list.
        let l = ["1. a", "1) b"];
        assert_eq!(enter_all(&l, 0, 4), ["1. a", "2. ", "1) b"]);
        // A bullet list below is left alone.
        let l = ["1. a", "- b"];
        assert_eq!(enter_all(&l, 0, 4), ["1. a", "2. ", "- b"]);
    }

    #[test]
    fn enter_renumbers_a_list_in_a_quote() {
        let l = ["> 1. a", "> 2. b", "> 3. c"];
        assert_eq!(enter_all(&l, 0, 6), ["> 1. a", "> 2. ", "> 3. b", "> 4. c"]);
        // The line splits: the text after the cursor takes the new number.
        let l = ["1. ab", "2. c"];
        assert_eq!(enter_all(&l, 0, 4), ["1. a", "2. b", "3. c"]);
    }

    #[test]
    fn enter_on_an_empty_nested_item_renumbers_the_parent_list() {
        // The empty item outdents to the top level, as item 2.
        let l = ["1. a", "   1. b", "   2. ", "2. c"];
        assert_eq!(enter_all(&l, 2, 6), ["1. a", "   1. b", "2. ", "3. c"]);
    }

    /// The lines after renumbering for an edit that left rows
    /// `first..=last` of `lines` changed, deleting no list's first item.
    fn after_edit(lines: &[&str], first: usize, last: usize) -> Vec<String> {
        apply(lines, &renumber_edited(lines, first, last, &[]).0)
    }

    /// Delete from `from` to `to` (row, byte column) of `lines`, then
    /// renumber: the whole result.
    fn delete(lines: &[&str], from: (usize, usize), to: (usize, usize)) -> Vec<String> {
        let starts: Vec<ListStart> = deleted_starts(lines, from, to, |_| true)
            .into_iter()
            .map(|mut s| {
                s.row = if s.row == to.0 {
                    from.0
                } else {
                    s.row - (to.0 - from.0)
                };
                s
            })
            .collect();
        let text = lines.join("\n");
        let off =
            |(r, c): (usize, usize)| lines[..r].iter().map(|l| l.len() + 1).sum::<usize>() + c;
        let mut t = text.clone();
        t.replace_range(off(from)..off(to), "");
        let after: Vec<&str> = t.split('\n').collect();
        apply(&after, &renumber_edited(&after, from.0, from.0, &starts).0)
    }

    #[test]
    fn deleting_items_renumbers_the_list() {
        // A middle item's line deleted.
        let l = ["1. a", "2. b", "3. c"];
        assert_eq!(delete(&l, (1, 0), (2, 0)), ["1. a", "2. c"]);
        // Several items deleted.
        let l = ["1. a", "2. b", "3. c", "4. d", "5. e"];
        assert_eq!(delete(&l, (1, 0), (3, 0)), ["1. a", "2. d", "3. e"]);
        // Backspace at the start of an item joins it to the one above.
        assert_eq!(
            delete(&l, (0, 4), (1, 0)),
            ["1. a2. b", "2. c", "3. d", "4. e"]
        );
        // The last item deleted: nothing to change.
        assert_eq!(delete(&["1. a", "2. b", ""], (1, 0), (2, 0)), ["1. a", ""]);
        // Without the start before the edit, a list counts from its first
        // item as it stands.
        assert!(renumber_edited(&["2. b", "3. c"], 0, 0, &[]).0.is_empty());
    }

    #[test]
    fn deleting_the_first_item_keeps_the_lists_start() {
        // The new first item takes the old one's number.
        let l = ["1. a", "2. b", "3. c"];
        assert_eq!(delete(&l, (0, 0), (1, 0)), ["1. b", "2. c"]);
        // Two first items.
        assert_eq!(delete(&l, (0, 0), (2, 0)), ["1. c"]);
        // A list that started elsewhere, and its style.
        let l = ["07) a", "08) b", "09) c"];
        assert_eq!(delete(&l, (0, 0), (1, 0)), ["07) b", "08) c"]);
        let l = ["> 5. a", "> 6. b"];
        assert_eq!(delete(&l, (0, 0), (1, 0)), ["> 5. b"]);
        // A sub-list's first item: still a sub-list, from 1.
        let l = ["1. a", "   1. x", "   2. y", "2. b"];
        assert_eq!(delete(&l, (1, 0), (2, 0)), ["1. a", "   1. y", "2. b"]);
        let after = ["1. a", "   2. y", "2. b"];
        let mut starts = deleted_starts(&l, (1, 0), (2, 0), |_| true);
        starts[0].row = 1;
        assert_eq!(renumber_edited(&after, 1, 1, &starts).1, [1]);
        // Only the marker's line counts: text deleted after the marker
        // isn't the first item going.
        let l = ["1. a", "2. b", "3. c"];
        assert_eq!(delete(&l, (0, 3), (1, 3)), ["1. b", "2. c"]);
    }

    #[test]
    fn a_list_deleted_whole_gives_its_start_to_no_other_list() {
        // List B (`5.`, `6.`) keeps its numbers when list A
        // goes whole with the text between them.
        let l = ["1. a", "2. b", "", "para", "", "5. x", "6. y"];
        assert_eq!(delete(&l, (0, 0), (5, 0)), ["5. x", "6. y"]);
        let l = ["1. a", "2. b", "## Steps", "5. x", "6. y"];
        assert_eq!(delete(&l, (0, 0), (3, 0)), ["5. x", "6. y"]);
        // A deleted fenced block's `1.` line is no list's first item.
        let l = ["```", "1. a", "```", "4. x"];
        assert_eq!(delete(&l, (0, 0), (3, 0)), ["4. x"]);
        assert!(deleted_starts(&l, (0, 0), (3, 0), |_| true).is_empty());
        // Nor is a line the editor says is code, even one with an item
        // after it in the text.
        let l = ["1. a", "2. b"];
        assert!(deleted_starts(&l, (0, 0), (1, 0), |r| r != 0).is_empty());
        // The first item survives only up to its marker: none left, none
        // kept.
        assert!(deleted_starts(&["1. a", "2. b"], (0, 0), (1, 3), |_| true).is_empty());
    }

    #[test]
    fn a_kept_start_reaches_a_survivor_below_sub_items() {
        // `1. a` deleted with its line, its sub-items kept: `2. b` is the
        // list's first item two rows down.
        let l = ["1. a", "   - x", "   - y", "2. b", "3. c"];
        assert_eq!(
            delete(&l, (0, 0), (1, 0)),
            ["   - x", "   - y", "1. b", "2. c"]
        );
    }

    #[test]
    fn renumbering_a_long_list_is_linear() {
        // Every row of a 4000-item list touched at once (a
        // select-all paste), and a deletion over all of it.
        let owned: Vec<String> = (1..=4000).map(|i| format!("{}. item", i + 1)).collect();
        let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
        let (splices, _) = renumber_edited(&lines, 0, lines.len() - 1, &[]);
        assert!(splices.is_empty());
        let starts = deleted_starts(&lines, (0, 0), (3999, 0), |_| true);
        assert_eq!(starts.len(), 1);
        assert_eq!(starts[0].row, 3999);
    }

    #[test]
    fn deleting_an_item_with_sub_items_renumbers_both_levels() {
        // `2. b` deleted: its sub-items now follow `1. a`, and `3. c` is 2.
        let l = ["1. a", "2. b", "   1. x", "   2. y", "3. c"];
        assert_eq!(
            delete(&l, (1, 0), (2, 0)),
            ["1. a", "   1. x", "   2. y", "2. c"]
        );
        // A middle sub-item deleted: its list closes up, the parent's is kept.
        let l = ["1. a", "   1. x", "   2. y", "   3. z", "2. b"];
        assert_eq!(
            delete(&l, (2, 0), (3, 0)),
            ["1. a", "   1. x", "   2. z", "2. b"]
        );
    }

    #[test]
    fn deleting_the_text_between_two_lists_joins_them() {
        // The joined list keeps the upper list's start.
        let l = ["3. a", "4. b", "", "para", "", "1. c", "2. d"];
        assert_eq!(delete(&l, (1, 4), (4, 0)), ["3. a", "4. b", "5. c", "6. d"]);
        // A blank line left between them still makes one (loose) list.
        assert_eq!(
            delete(&l, (2, 0), (4, 0)),
            ["3. a", "4. b", "", "5. c", "6. d"]
        );
        // Also when the lower list's first item goes with the text.
        assert_eq!(delete(&l, (1, 4), (5, 4)), ["3. a", "4. b", "5. d"]);
    }

    #[test]
    fn pasting_items_renumbers_the_list() {
        // `2. x` and `3. y` pasted at the start of `2. b`.
        let l = ["1. a", "2. x", "3. y", "2. b", "3. c"];
        assert_eq!(
            after_edit(&l, 1, 3),
            ["1. a", "2. x", "3. y", "4. b", "5. c"]
        );
    }

    #[test]
    fn renumbering_after_an_edit_keeps_the_list_style() {
        assert_eq!(after_edit(&["1) a", "3) c"], 1, 1), ["1) a", "2) c"]);
        assert_eq!(
            after_edit(&["08. a", "10. c", "11. d"], 1, 1),
            ["08. a", "09. c", "10. d"]
        );
        // A quote's list is its own.
        assert_eq!(
            after_edit(&["> 1. a", "> 3. c", "5. x"], 1, 1),
            ["> 1. a", "> 2. c", "5. x"]
        );
        // Another delimiter or a bullet below is left alone.
        assert_eq!(
            after_edit(&["1. a", "3. c", "5) x", "- y"], 1, 1),
            ["1. a", "2. c", "5) x", "- y"]
        );
    }

    #[test]
    fn renumbering_after_an_edit_leaves_other_lists_alone() {
        let l = ["1. a", "3. c", "", "para", "", "5. x", "7. y"];
        assert_eq!(
            after_edit(&l, 1, 1),
            ["1. a", "2. c", "", "para", "", "5. x", "7. y"]
        );
        // Prose with no list near: nothing.
        assert!(
            renumber_edited(&["a", "b", "", "5. x", "7. y"], 0, 1, &[])
                .0
                .is_empty()
        );
    }

    #[test]
    fn indent_renumbers_both_lists() {
        // The old list closes up behind the moved item.
        let l = ["1. a", "2. b", "3. c", "4. d"];
        assert_eq!(
            apply(&l, &indent(&l, 1, 1).unwrap()),
            ["1. a", "   1. b", "2. c", "3. d"]
        );
        // Joining a sub-list: numbered on from its items.
        let l = ["1. a", "   1. x", "   2. y", "2. b", "3. c"];
        assert_eq!(
            apply(&l, &indent(&l, 3, 3).unwrap()),
            ["1. a", "   1. x", "   2. y", "   3. b", "2. c"]
        );
        // Sub-items of the moved item are renumbered at their level too.
        let l = ["1. a", "2. b", "   3. x", "   4. y", "3. c"];
        assert_eq!(
            apply(&l, &indent(&l, 1, 1).unwrap()),
            ["1. a", "   1. b", "      3. x", "      4. y", "2. c"]
        );
        // A quote.
        let l = ["> 1. a", "> 2. b", "> 3. c"];
        assert_eq!(
            apply(&l, &indent(&l, 1, 1).unwrap()),
            ["> 1. a", ">    1. b", "> 2. c"]
        );
    }

    #[test]
    fn outdent_renumbers_back_into_the_parent_list() {
        let l = ["1. a", "   1. x", "   2. y", "2. b"];
        assert_eq!(
            apply(&l, &outdent(&l, 2, 2).unwrap()),
            ["1. a", "   1. x", "2. y", "3. b"]
        );
        // Three levels: the middle level counts on, the top one too.
        let l = [
            "1. a",
            "   1. b",
            "      1. c",
            "      2. d",
            "   2. e",
            "2. f",
        ];
        assert_eq!(
            apply(&l, &outdent(&l, 3, 3).unwrap()),
            [
                "1. a",
                "   1. b",
                "      1. c",
                "   2. d",
                "   3. e",
                "2. f"
            ]
        );
        // Padded and `)` lists keep their style.
        let l = ["01) a", "    01) x", "02) b"];
        assert_eq!(
            apply(&l, &outdent(&l, 1, 1).unwrap()),
            ["01) a", "02) x", "03) b"]
        );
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
    fn wrap_at_a_cursor_inserts_open_and_close_separately() {
        // One insert would join the typed word's undo step in GTK.
        let w = wrap("ab", 1..1, Marker::Bold);
        assert_eq!(
            w.splices,
            [Splice::new(1..1, "**"), Splice::new(1..1, "**")]
        );
        let w = wrap("ab", 1..1, Marker::Link);
        assert_eq!(
            w.splices,
            [Splice::new(1..1, "["), Splice::new(1..1, "]()")]
        );
    }

    #[test]
    fn wrap_does_not_unwrap_what_isnt_a_span() {
        // `_` inside a word isn't emphasis.
        assert_eq!(fmt("my_var_name", 3..6, Marker::Italic), "my_*|var|*_name");
        // A selection from one span into the next.
        assert_eq!(
            fmt("**a** and **b**", 2..13, Marker::Bold),
            "****|a** and **b|****"
        );
        // A cursor between two code spans: those backticks close and open.
        assert_eq!(fmt("`a``b`", 3..3, Marker::Code), "`a``|``b`");
        assert_eq!(fmt("`a`b`c`", 3..4, Marker::Code), "`a``|b|``c`");
        assert_eq!(
            fmt("~~a~~b~~c~~", 5..6, Marker::Strike),
            "~~a~~~~|b|~~~~c~~"
        );
        // Still unwrapped: a real span.
        assert_eq!(fmt("x _word_ y", 3..7, Marker::Italic), "x |word| y");
    }

    #[test]
    fn wrap_unwraps_on_a_star_bullet_line() {
        // N1: the bullet `*` isn't counted as an emphasis run.
        assert_eq!(
            fmt("* hello **world**", 10..15, Marker::Bold),
            "* hello |world|"
        );
        assert_eq!(fmt("* x *y*", 5..6, Marker::Italic), "* x |y|");
        assert_eq!(fmt("> * a `b`", 7..8, Marker::Code), "> * a |b|");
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
        // Brackets that would break the link.
        assert_eq!(paste_link("see [x", "https://x.org"), None);
        assert_eq!(paste_link("a] b", "https://x.org"), None);
        assert_eq!(paste_link("end\\", "https://x.org"), None);
        assert_eq!(
            paste_link("a [b] c", "https://x.org").as_deref(),
            Some("[a [b] c](https://x.org)")
        );
    }
}
