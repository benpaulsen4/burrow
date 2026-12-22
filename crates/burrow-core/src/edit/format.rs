use super::{Splice, prefix};
use std::ops::Range;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
