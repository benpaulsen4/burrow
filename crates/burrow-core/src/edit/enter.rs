use super::lists::{above, finish, lead, outdent};
use super::{ItemKind, LineSplice, Splice, is_blank, prefix};
use std::ops::Range;

/// What Enter does instead of a plain line break: replace `range` of the
/// cursor's line with `text`, and put the cursor after `text`.
pub type EnterEdit = Splice;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::tests::apply;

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
}
