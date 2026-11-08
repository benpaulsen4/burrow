//! The parser must never panic or produce a range outside the text, whatever
//! it is given: the editor turns every range into a GTK iterator, and GTK
//! aborts the process on an out-of-range byte index (spec §6.1 G3).

use burrow_core::markdown::*;
use proptest::prelude::*;

/// Lines as GTK counts them: `\n`, `\r\n`, lone `\r` and U+2029 all end a line.
fn gtk_lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n").replace(['\r', '\u{2029}'], "\n").split('\n').map(str::to_string).collect()
}

fn in_bounds(text: &str, p: Pos) -> bool {
    let lines = gtk_lines(text);
    let Some(line) = lines.get(p.line as usize) else { return false };
    p.col >= 0 && (p.col as usize) <= line.len() + 1 && (p.col as usize > line.len() || line.is_char_boundary(p.col as usize))
}

fn check(text: &str) {
    let m = parse(text);
    let mut ranges: Vec<Range> = m.styles.iter().map(|(_, r)| *r).collect();
    for e in &m.elements {
        ranges.push(e.range);
        ranges.extend(e.markers.iter().copied());
    }
    ranges.extend(m.tags.iter().map(|t| t.range));
    ranges.extend(m.links.iter().map(|l| l.range));
    for r in ranges {
        assert!(r.start <= r.end, "{r:?} reversed in {text:?}");
        assert!(in_bounds(text, r.start), "{r:?} start out of bounds in {text:?}");
        // An end at (next line, 0) is how whole lines are expressed.
        assert!(in_bounds(text, r.end) || r.end.col == 0, "{r:?} end out of bounds in {text:?}");
    }
    for e in &m.elements {
        for mk in &e.markers {
            assert!(mk.start >= Pos::new(e.range.start.line, 0) && mk.end <= Pos::new(e.range.end.line + 1, 0),
                "marker {mk:?} outside element {:?} in {text:?}", e.range);
        }
    }
}

const TRICKY: &[&str] = &[
    "", "\n", "#", "# ", "**", "****", "`", "``", "[[", "[[]]", "[[|]]", "![[", "![[x.png|]]", "> [!", "> [!x]",
    "- [", "- [ ]", "|", "|a|\n|-|", "---", "---\n", "---\na: b", "```", "~~~\n", "* * *", "\r\n", "a\r\n**b**\r\n",
    "é**ü**", "日本語 #タグ", "a\u{2029}**b**", "\u{feff}", "\u{feff}---\n---", "a\r\rb", "[[a\u{2029}b]]", "  - [x] deep", "1) one", "\t- tab", "[a](", "![a](b", "<https://x.y>", "==a==b==",
];

#[test]
fn tricky_inputs_stay_in_bounds() {
    for t in TRICKY {
        check(t);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]
    #[test]
    fn random_markdownish_text_stays_in_bounds(s in r"([-*_`#>|!\[\]()~=: \n\r\taéx0-9\u{2029}]|\[\[|\]\]|\r\n|[!][\[]){0,80}") {
        check(&s);
    }
}
