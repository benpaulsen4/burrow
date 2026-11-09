//! The benchmark fixtures are what the spec says they are (§6.2).

use burrow_core::fixture::{long_note, r1_note, sized_note};
use burrow_core::markdown::{ElementKind, ImageSource, Widget, parse};

#[test]
fn r1_note_has_every_element_kind() {
    let m = parse(&r1_note());
    for kind in [
        ElementKind::Heading,
        ElementKind::Inline,
        ElementKind::Link,
        ElementKind::WikiLink,
        ElementKind::Quote,
        ElementKind::Callout,
        ElementKind::CodeBlock,
        ElementKind::ListItem,
        ElementKind::Task,
        ElementKind::Table,
        ElementKind::Image,
        ElementKind::Rule,
        ElementKind::FrontMatter,
    ] {
        assert!(m.elements.iter().any(|e| e.kind == kind), "no {kind:?}");
    }
    let remote = m.widgets.iter().any(|w| {
        matches!(
            w,
            Widget::Image {
                source: ImageSource::Remote(_),
                ..
            }
        )
    });
    assert!(remote, "a remote image");
    assert_eq!(m.tags.len(), 2);
}

#[test]
fn long_note_has_exactly_the_lines_asked_for() {
    for n in [1, 7, 5000] {
        let s = long_note(n);
        assert_eq!(s.matches('\n').count() + 1, n, "{n} lines");
    }
    let m = parse(&long_note(5000));
    assert_eq!(m.front_matter.map(|r| r.start.line), Some(0));
    assert!(m.widgets.len() > 300, "the copies all render");
}

#[test]
fn sized_note_is_at_least_a_megabyte() {
    let s = sized_note(1 << 20);
    assert!(s.len() >= 1 << 20);
    assert!(s.len() < (1 << 20) + 200);
}
