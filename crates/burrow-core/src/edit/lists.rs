use super::{Item, ItemKind, LineSplice, is_blank, prefix};
use crate::markdown::columns;

/// A line's quote prefix, the end of its indentation, and that
/// indentation's width in columns.
pub(super) struct Lead {
    quote: usize,
    depth: usize,
    ws_end: usize,
    cols: usize,
    blank: bool,
    item: Option<Item>,
}

pub(super) fn lead(line: &str) -> Lead {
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
pub(super) fn above(leads: &[Lead], first: usize, parent: bool) -> (Option<usize>, bool) {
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
pub(super) fn finish(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::tests::apply;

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
}
