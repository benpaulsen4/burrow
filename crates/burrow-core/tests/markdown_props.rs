//! The parser must never panic or produce a range outside the text, whatever
//! it is given: the editor turns every range into a GTK iterator, and GTK
//! aborts the process on an out-of-range byte index (spec §6.1 G3).

use burrow_core::markdown::*;
use proptest::prelude::*;

/// Lines as GTK counts them: `\n`, `\r\n`, lone `\r` and U+2029 all end a line.
fn gtk_lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .replace(['\r', '\u{2029}'], "\n")
        .split('\n')
        .map(str::to_string)
        .collect()
}

fn in_bounds(text: &str, p: Pos) -> bool {
    let lines = gtk_lines(text);
    let Some(line) = lines.get(p.line as usize) else {
        return false;
    };
    p.col >= 0 && (p.col as usize) <= line.len() && line.is_char_boundary(p.col as usize)
}

fn line_ok(text: &str, line: i32) -> bool {
    line >= 0 && (line as usize) < gtk_lines(text).len()
}

fn check_pos(text: &str, p: Pos, what: &str) {
    assert!(in_bounds(text, p), "{what} {p:?} out of bounds in {text:?}");
}

fn check_range(text: &str, r: Range, what: &str) {
    assert!(r.start <= r.end, "{what} {r:?} reversed in {text:?}");
    check_pos(text, r.start, what);
    // An end at (line, 0) is how whole lines are expressed; at most one past the last line.
    let one_past =
        r.end.col == 0 && r.end.line >= 0 && (r.end.line as usize) <= gtk_lines(text).len();
    assert!(
        in_bounds(text, r.end) || one_past,
        "{what} {r:?} end out of bounds in {text:?}"
    );
}

fn check_lines(text: &str, first: i32, last: i32, what: &str) {
    assert!(
        line_ok(text, first) && line_ok(text, last) && first <= last,
        "{what} lines {first}..={last} invalid in {text:?}"
    );
}

fn check(text: &str) {
    let m = parse(text);
    for (_, r) in &m.styles {
        check_range(text, *r, "style");
    }
    for (i, e) in m.elements.iter().enumerate() {
        if let Some(p) = e.parent {
            assert!(p < i, "parent {p} of element {i} isn't earlier in {text:?}");
        }
        check_range(text, e.range, "element");
        for mk in &e.markers {
            check_range(text, *mk, "marker");
            assert!(
                mk.start >= Pos::new(e.range.start.line, 0)
                    && mk.end <= Pos::new(e.range.end.line + 1, 0),
                "marker {mk:?} outside element {:?} in {text:?}",
                e.range
            );
        }
    }
    for t in &m.tags {
        check_range(text, t.range, "tag");
    }
    for l in &m.links {
        check_range(text, l.range, "link");
    }
    if let Some(r) = m.front_matter {
        check_range(text, r, "front matter");
    }
    for w in &m.widgets {
        assert!(
            w.element() < m.elements.len(),
            "widget element index out of range in {text:?}"
        );
        match w {
            Widget::Task {
                line,
                text_start,
                symbol,
                ..
            } => {
                check_lines(text, *line, *line, "task");
                check_pos(text, *text_start, "task text_start");
                check_pos(text, *symbol, "task symbol");
            }
            Widget::Image { line, .. } => check_lines(text, *line, *line, "image"),
            Widget::Table {
                first_line,
                last_line,
                ..
            } => check_lines(text, *first_line, *last_line, "table"),
        }
    }
    for d in &m.decos {
        match d {
            Deco::Block { first, last, .. } => check_lines(text, *first, *last, "block"),
            Deco::Pill { range, .. } => check_range(text, *range, "pill"),
            Deco::Bullet { at, .. } => check_pos(text, *at, "bullet"),
            Deco::Rule { line } | Deco::CodeLang { line, .. } => {
                check_lines(text, *line, *line, "deco line")
            }
        }
    }
}

const TRICKY: &[&str] = &[
    "",
    "\n",
    "#",
    "# ",
    "**",
    "****",
    "`",
    "``",
    "[[",
    "[[]]",
    "[[|]]",
    "![[",
    "![[x.png|]]",
    "> [!",
    "> [!x]",
    "- [",
    "- [ ]",
    "|",
    "|a|\n|-|",
    "---",
    "---\n",
    "---\na: b",
    "```",
    "~~~\n",
    "* * *",
    "\r\n",
    "a\r\n**b**\r\n",
    "é**ü**",
    "日本語 #タグ",
    "a\u{2029}**b**",
    "\u{feff}",
    "\u{feff}---\n---",
    "a\r\rb",
    "[[a\u{2029}b]]",
    "  - [x] deep",
    "1) one",
    "\t- tab",
    "[a](",
    "![a](b",
    "<https://x.y>",
    "==a==b==",
    "|a|b|\n|-|-|\n|1|2|",
    "|a|b|\n|-|-|\n|1|2|\n",
    "text\n\n|a|b|\n|-|-|\n|1|2|\n\nafter",
    "```rust\nfn x() {}\n```",
    "```rust\nfn x() {}",
    "```rust\nfn x() {}\n```\n",
    "```\ncode\n",
    "> [!warning] T\n> body",
    "> [!warning] T\n> body\n",
    "> [!tip]\n>",
    "> quote\n> more",
    "---\ntitle: x\n---\ntext",
    "---\ntitle: x\n---",
    "---\ntitle: x\n---\n",
    "- [ ] a\n- [x] b\n  - nested\n    - deeper\n* star\n+ plus",
    "- [ ] a",
    "1. one\n2. two\n   - sub\n3. three",
    "![alt](pic.png)",
    "![alt|300](pic.png)",
    "![alt|300x200](pic.png)\n",
    "![[img.png|300]]",
    "![[img.png|300x200]]\n",
    "![[img.png]]",
    "para\n\n---\n\npara",
    "para\n---\npara",
    "a\n\n---",
    "|a|b|\r\n|-|-|\r\n|1|2|",
    "```rust\r\nfn x() {}\r\n```",
    "```rust\r\nfn x() {}",
    "> [!warning] T\r\n> body",
    "---\r\ntitle: x\r\n---\r\ntext",
    "- [ ] a\r\n- [x] b\r\n  - n",
    "![alt|300](p.png)\r\n\r\n![[i.png|300]]\r\n",
    "p\r\n\r\n---\r\n\r\np",
    "\u{feff}|a|b|\n|-|-|\n|1|2|",
    "\u{feff}```rust\ncode\n```",
    "\u{feff}> [!warning] T\n> body",
    "\u{feff}---\ntitle: x\n---\ntext",
    "\u{feff}- [ ] a\n  - b",
    "\u{feff}![[img.png|300]]",
    "\u{feff}p\n\n---\n\np",
    "\u{feff}\r\n---\r\na: b\r\n---\r\ntext",
    "|é|\n|-|\n|日|",
    "- é [ ] x\n- [x] é日本",
    "`code` and #tag and `é` #é\n",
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
    fn random_markdownish_text_stays_in_bounds(s in r"([-*_`#>|!\[\]()~=: \n\r\taéx0-9\u{2029}.+\\<^]|😀|https://|www\.|\[\[|\]\]|\r\n|[!][\[]){0,80}") {
        check(&s);
    }
}

/// What comrak itself makes of front matter: the line (0-based) its block
/// ends on, or None when it finds none.
fn comrak_front_matter_end(text: &str) -> Option<usize> {
    use comrak::nodes::NodeValue;
    let mut o = comrak::Options::default();
    o.extension.front_matter_delimiter = Some("---".into());
    let input = text.strip_prefix('\u{feff}').unwrap_or(text);
    let arena = comrak::Arena::new();
    let root = comrak::parse_document(&arena, input, &o);
    root.descendants().find_map(|n| {
        let d = n.data.borrow();
        matches!(d.value, NodeValue::FrontMatter(_)).then(|| d.sourcepos.end.line - 1)
    })
}

const FRONT_MATTER_EXTRA: &[&str] = &[
    "---\na: 1\n...\n# H",
    "---\na: 1\n...\nbody **b**\n---\nafter",
    "---\n...\n---\nx",
];

#[test]
fn front_matter_agrees_with_comrak() {
    for t in TRICKY.iter().chain(FRONT_MATTER_EXTRA) {
        let ours = parse(t).front_matter.map(|r| {
            // The range ends at (line + 1, 0), or at the end of the last line at EOF.
            if r.end.col == 0 {
                r.end.line as usize - 1
            } else {
                r.end.line as usize
            }
        });
        assert_eq!(
            ours,
            comrak_front_matter_end(t),
            "front matter disagrees with comrak for {t:?}"
        );
    }
}

/// The editor's guard re-detects front matter from the buffer's leading
/// lines while a re-parse is pending (ED-05). It must agree with `parse`.
fn leading_lines_front_matter(text: &str) -> Option<Range> {
    front_matter_in_lines(gtk_lines(text))
}

#[test]
fn front_matter_from_leading_lines_agrees_with_parse() {
    let extra = [
        "---\na: 1\n---",
        "---\na: 1\n---\n",
        "---\na: 1\n---\r\nbody",
        "\u{feff}---\na\n---\nx",
        "---\n---\nx\n---\ny",
        "--- \na\n---\n",
        "---\na\n--- \nb",
        "---\na\u{2029}---\nb",
        "---\r---\r\nz\r---",
    ];
    for t in TRICKY.iter().chain(FRONT_MATTER_EXTRA).chain(&extra) {
        assert_eq!(
            leading_lines_front_matter(t),
            parse(t).front_matter,
            "leading-lines front matter disagrees with parse for {t:?}"
        );
    }
}

#[test]
fn front_matter_from_leading_lines_stops_after_the_closing_fence() {
    let mut read = 0;
    let lines = ["---", "a: 1", "---", "body", "more", "and more"];
    let r = front_matter_in_lines(lines.iter().inspect(|_| read += 1));
    assert_eq!(r, Some(Range::new(Pos::new(0, 0), Pos::new(3, 0))));
    // The fence, then one line to learn that it isn't the last one.
    assert_eq!(read, 4);
    let mut read = 0;
    let none = front_matter_in_lines(["# Title", "---", "x", "---"].iter().inspect(|_| read += 1));
    assert_eq!((none, read), (None, 1));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]
    #[test]
    fn front_matter_from_leading_lines_matches_parse(s in r"(---|\.\.\.|a: 1|\n|\r\n|\r|\u{2029}|\u{feff}| |x){0,24}") {
        prop_assert_eq!(leading_lines_front_matter(&s), parse(&s).front_matter);
    }
}
