//! The reveal rules (spec ED-03), from the model alone.

use burrow_core::markdown::*;

/// The text lines, split the way GTK splits them for these inputs.
fn caret(text: &str, line: i32, col: i32) -> Cursor {
    let l = text.split('\n').nth(line as usize).unwrap_or("");
    Cursor::Caret(Caret::new(Pos::new(line, col), l))
}

fn active_kinds(text: &str, cursor: Cursor) -> Vec<ElementKind> {
    let m = parse(text);
    let a = active_elements(&m, cursor);
    m.elements
        .iter()
        .zip(a)
        .filter(|(_, on)| *on)
        .map(|(e, _)| e.kind)
        .collect()
}

#[test]
fn bold_in_a_link_in_a_callout_reveals_all_three() {
    let s = "> [!tip] T\n> see [**bold**](u)";
    // Line 1: "> see [**bold**](u)"; the caret sits inside "bold".
    let kinds = active_kinds(s, caret(s, 1, 11));
    assert_eq!(
        kinds,
        [ElementKind::Callout, ElementKind::Link, ElementKind::Inline]
    );
}

#[test]
fn bold_in_a_list_item_doesnt_reveal_the_bullet() {
    let s = "- an **item**";
    assert_eq!(active_kinds(s, caret(s, 0, 9)), [ElementKind::Inline]);
}

#[test]
fn bold_in_a_task_doesnt_reveal_the_checkbox_marker() {
    let s = "- [ ] a **task**";
    assert_eq!(active_kinds(s, caret(s, 0, 11)), [ElementKind::Inline]);
}

#[test]
fn a_list_inside_a_quote_still_reveals_the_quote() {
    let s = "> - an **item**";
    assert_eq!(
        active_kinds(s, caret(s, 0, 11)),
        [ElementKind::Quote, ElementKind::Inline]
    );
}

#[test]
fn bold_in_a_list_item_inside_a_callout_reveals_the_callout() {
    // The list item is skipped, but the walk carries on to the callout.
    let s = "> [!tip] T\n> - an **item**";
    assert_eq!(
        active_kinds(s, caret(s, 1, 11)),
        [ElementKind::Callout, ElementKind::Inline]
    );
}

#[test]
fn the_caret_on_a_bullet_marker_reveals_the_list_item() {
    let s = "- an **item**";
    assert_eq!(active_kinds(s, caret(s, 0, 0)), [ElementKind::ListItem]);
    assert_eq!(active_kinds(s, caret(s, 0, 1)), [ElementKind::ListItem]);
}

#[test]
fn front_matter_never_reveals() {
    let s = "---\na: b\n---\nbody";
    assert!(active_kinds(s, caret(s, 1, 1)).is_empty());
    assert!(active_kinds(s, Cursor::Selection(Pos::new(0, 0), Pos::new(3, 4))).is_empty());
}

#[test]
fn several_elements_can_be_active_at_once() {
    let s = "**a**_b_";
    // The caret between them touches both.
    assert_eq!(
        active_kinds(s, caret(s, 0, 5)),
        [ElementKind::Inline, ElementKind::Inline]
    );
}

#[test]
fn a_selection_reveals_everything_it_shares_characters_with() {
    let s = "Backups go to the [[NAS]] every night.\n# Next";
    let sel = Cursor::Selection(Pos::new(0, 11), Pos::new(0, 31));
    assert_eq!(active_kinds(s, sel), [ElementKind::WikiLink]);
    // A triple-click selection of line 0 ends at (1, 0): the heading only
    // meets it, so it stays hidden (§6.1 G6).
    let triple = Cursor::Selection(Pos::new(0, 0), Pos::new(1, 0));
    assert_eq!(active_kinds(s, triple), [ElementKind::WikiLink]);
}

#[test]
fn caret_far_from_everything_reveals_nothing() {
    let s = "plain words **bold**";
    assert!(active_kinds(s, caret(s, 0, 2)).is_empty());
}
