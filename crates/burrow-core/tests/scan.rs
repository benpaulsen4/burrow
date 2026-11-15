use burrow_core::links::scan::{LinkSpan, SpanKind, excluded, scan};
use burrow_core::markdown::parse;

fn all(text: &str) -> Vec<LinkSpan> {
    scan(text, &excluded(text, &parse(text)))
}

fn s<'a>(text: &'a str, r: &Option<std::ops::Range<usize>>) -> Option<&'a str> {
    r.as_ref().map(|r| &text[r.clone()])
}

#[test]
fn wikilink_parts() {
    let t = "x [[ Note #Head|the alias]] y ![[img.png|300x200]] [[A#^blk]] [[#H]] [[A\\|b]]";
    let l = all(t);
    assert_eq!(l.len(), 5);
    assert_eq!(l[0].kind, SpanKind::Wiki { embed: false });
    assert_eq!(&t[l[0].range.clone()], "[[ Note #Head|the alias]]");
    assert_eq!(&t[l[0].target.clone()], "Note");
    assert_eq!(s(t, &l[0].suffix), Some("Head"));
    assert_eq!(s(t, &l[0].alias), Some("the alias"));
    assert_eq!(l[1].kind, SpanKind::Wiki { embed: true });
    assert_eq!(&t[l[1].range.clone()], "![[img.png|300x200]]");
    assert_eq!(&t[l[1].target.clone()], "img.png");
    assert_eq!(s(t, &l[1].suffix), None);
    assert_eq!(s(t, &l[1].alias), Some("300x200"));
    assert_eq!(s(t, &l[2].suffix), Some("^blk"));
    assert_eq!(&t[l[3].target.clone()], "");
    assert_eq!(s(t, &l[3].suffix), Some("H"));
    assert_eq!(&t[l[4].target.clone()], "A");
    assert_eq!(s(t, &l[4].alias), Some("b"));
}

#[test]
fn markdown_and_definition_parts() {
    let t = "[a](<My note.md#H> \"t\") ![i](p.png?x=1)\n[ref]: <d e.md> 'T'\n";
    let l = all(t);
    assert_eq!(l.len(), 3);
    assert_eq!(
        l[0].kind,
        SpanKind::Markdown {
            image: false,
            angle: true
        }
    );
    assert_eq!(&t[l[0].range.clone()], "[a](<My note.md#H> \"t\")");
    assert_eq!(&t[l[0].tail.clone()], "](<My note.md#H> \"t\")");
    assert_eq!(&t[l[0].target.clone()], "My note.md");
    assert_eq!(s(t, &l[0].suffix), Some("#H"));
    assert_eq!(
        l[1].kind,
        SpanKind::Markdown {
            image: true,
            angle: false
        }
    );
    assert_eq!(&t[l[1].range.clone()], "![i](p.png?x=1)");
    assert_eq!(&t[l[1].target.clone()], "p.png");
    assert_eq!(s(t, &l[1].suffix), Some("?x=1"));
    assert_eq!(l[2].kind, SpanKind::RefDef { angle: true });
    assert_eq!(&t[l[2].tail.clone()], "]: <d e.md>");
    assert_eq!(&t[l[2].target.clone()], "d e.md");
}

#[test]
fn exclusion_looks_at_the_start_not_overlap() {
    let t = "`[` x](a.md) [`c`](a.md) `[[A]]` [[B]]";
    let l = all(t);
    let found: Vec<&str> = l.iter().map(|x| &t[x.range.clone()]).collect();
    assert_eq!(found, vec!["[`c`](a.md)", "[[B]]"]);
}

#[test]
fn excluded_ranges_are_sorted_and_cover_code_html_and_front_matter() {
    let t = "---\na: \"[[Q]]\"\nb: [[U]]\n---\n`c` <!-- h -->\n";
    let ex = excluded(t, &parse(t));
    assert!(ex.windows(2).all(|w| w[0].end < w[1].start));
    let hit = |needle: &str| {
        let at = t.find(needle).unwrap();
        ex.iter().any(|r| r.contains(&at))
    };
    assert!(hit("`c`") && hit("<!-- h") && hit("[[U]]") && hit("a:"));
    assert!(!hit("[[Q]]"));
}

#[test]
fn lines_count_gtk_breaks() {
    let t = "[[A]]\r\n[[B]]\r[[C]]\u{2029}[[D]]\n\n[[E]]";
    let lines: Vec<usize> = all(t).iter().map(|l| l.line).collect();
    assert_eq!(lines, vec![0, 1, 2, 3, 5]);
}

#[test]
fn spans_are_in_order_and_findable_in_multibyte_text() {
    let t = "\u{e9}\u{4e16} [[A]] [x](b.md) \u{1f600} ![[c.png]]";
    let l = all(t);
    let starts: Vec<usize> = l.iter().map(|x| x.range.start).collect();
    assert!(starts.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(&t[l[2].target.clone()], "c.png");
}

#[test]
fn escapes_and_unlinked_brackets() {
    let t = "\\[[A]] \\![x](a.png) [x] [y]: \n [[unclosed [z](";
    let l = all(t);
    assert_eq!(l.len(), 1);
    assert_eq!(
        l[0].kind,
        SpanKind::Markdown {
            image: false,
            angle: false
        }
    );
    assert_eq!(&t[l[0].range.clone()], "[x](a.png)");
}

#[test]
fn caller_supplied_exclusions_are_honoured() {
    let t = "[[A]] [[B]]";
    let ranges = std::slice::from_ref(&(0..5));
    let l = scan(t, ranges);
    assert_eq!(l.len(), 1);
    assert_eq!(&t[l[0].target.clone()], "B");
}
