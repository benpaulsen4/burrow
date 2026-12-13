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
    assert!(s.len() < (1 << 20) + 1000);
}

#[test]
fn r1_note_ends_with_wrapping_prose() {
    // Multi-sentence paragraphs that soft-wrap at 760 px (ED-08), at the end
    // so the other elements keep their positions; repeated in long-5000.
    let s = r1_note();
    let tail = s.rsplit_once("\n---\n").expect("the rule").1;
    let paras: Vec<&str> = tail
        .split("\n\n")
        .map(str::trim)
        .filter(|p| p.len() > 200)
        .collect();
    assert!(paras.len() >= 3, "{} long paragraphs", paras.len());
    assert!(
        paras
            .iter()
            .all(|p| p.matches('.').count() >= 3 && !p.contains('\n'))
    );
    assert!(!s.to_lowercase().contains("lorem"));
}

#[test]
fn a_skip_is_fatal_in_strict_mode() {
    // SAFETY: this test binary's other tests don't read the variable.
    let was = std::env::var_os("BURROW_STRICT_TESTS");
    unsafe { std::env::set_var("BURROW_STRICT_TESTS", "1") };
    let r = std::panic::catch_unwind(|| burrow_core::fixture::skip_test("no reason"));
    // Put back as it was, so a strict run stays strict.
    match was {
        Some(v) => unsafe { std::env::set_var("BURROW_STRICT_TESTS", v) },
        None => unsafe { std::env::remove_var("BURROW_STRICT_TESTS") },
    }
    let msg = *r
        .expect_err("strict mode must fail")
        .downcast::<String>()
        .unwrap();
    assert_eq!(msg, "test cannot run here: no reason");
}
