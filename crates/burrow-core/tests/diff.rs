//! Line diffing for incremental restyle (spec PERF-01).

use burrow_core::markdown::*;

fn lines(text: &str) -> i32 {
    text.split('\n').count() as i32
}

fn spans(old: &str, new: &str, edit: Edit) -> Vec<(i32, i32)> {
    let a = line_signatures(&parse(old), lines(old));
    let b = line_signatures(&parse(new), lines(new));
    dirty_spans(&a, &b, edit)
        .into_iter()
        .map(|s| (s.first, s.last))
        .collect()
}

#[test]
fn typing_a_letter_dirties_only_its_line() {
    let old = "# H\n\npara one\n\n- item\n\n**b**";
    let new = "# H\n\npara onex\n\n- item\n\n**b**";
    assert_eq!(spans(old, new, Edit::insert(2, 0)), [(2, 2)]);
}

#[test]
fn closing_bold_dirties_only_that_line() {
    let old = "a\n**b\nc";
    let new = "a\n**b**\nc";
    assert_eq!(spans(old, new, Edit::insert(1, 0)), [(1, 1)]);
}

#[test]
fn inserting_a_line_shifts_without_dirtying_what_follows() {
    let old = "# H\n\npara\n\n- item\n- [ ] task\n\n|a|\n|-|\n|1|";
    let new = "# H\n\npara\nmore\n\n- item\n- [ ] task\n\n|a|\n|-|\n|1|";
    // The paragraph grew a line: lines 2 and 3 are dirty, nothing after.
    assert_eq!(spans(old, new, Edit::insert(2, 1)), [(2, 3)]);
}

#[test]
fn deleting_a_line_shifts_back() {
    let old = "a\nb\nc\n# H\n**x**";
    let new = "a\nc\n# H\n**x**";
    // "b\n" deleted: old lines 1..=2 joined into new line 1.
    assert_eq!(spans(old, new, Edit::delete(1, 2)), [(1, 1)]);
}

#[test]
fn opening_a_fence_dirties_everything_after_it() {
    let old = "a\n\nb **c**\n\n# d";
    let new = "a\n```\nb **c**\n\n# d";
    assert_eq!(spans(old, new, Edit::insert(1, 0)), [(1, 4)]);
}

#[test]
fn a_callout_type_change_dirties_the_whole_callout() {
    let old = "x\n\n> [!note] T\n> one\n> two\n\ny";
    let new = "x\n\n> [!tip] T\n> one\n> two\n\ny";
    assert_eq!(spans(old, new, Edit::insert(2, 0)), [(2, 4)]);
}

#[test]
fn edits_merge_in_order() {
    // Insert two lines at line 5, then type on line 1.
    let e = Edit::insert(5, 2).then(Edit::insert(1, 0));
    assert_eq!(
        e,
        Edit {
            first: 1,
            last: 7,
            delta: 2
        }
    );
    // Type on line 9 (old line 7 after the insert), then delete lines 2..=3.
    let e = Edit::insert(9, 0).then(Edit::delete(2, 3));
    assert_eq!(
        e,
        Edit {
            first: 2,
            last: 8,
            delta: -1
        }
    );
}

fn span(first: i32, last: i32) -> LineSpan {
    LineSpan { first, last }
}

#[test]
fn pending_spans_follow_an_edit() {
    // Two lines inserted at line 5.
    let e = Edit::insert(5, 2);
    assert_eq!(e.map_line(3), 3);
    assert_eq!(e.map_line(9), 11);
    assert_eq!(
        shift_spans(&[span(0, 2), span(10, 20)], e),
        [span(0, 2), span(12, 22)]
    );
    // Lines 4..=8 deleted down to one: the span inside collapses onto it.
    let d = Edit::delete(4, 8);
    assert_eq!(
        shift_spans(&[span(5, 7), span(9, 9)], d),
        [span(4, 4), span(5, 5)]
    );
}

#[test]
fn spans_merge_when_they_touch_or_overlap() {
    let merged = merge_spans(vec![
        span(10, 12),
        span(0, 3),
        span(4, 5),
        span(11, 20),
        span(30, 30),
    ]);
    assert_eq!(merged, [span(0, 5), span(10, 20), span(30, 30)]);
}

#[test]
fn heading_or_block_change_dirties_the_line_after_it() {
    // §6.1 G11: the heading's bottom space is above the next line, so that
    // line must be restyled too.
    let old = "para\nnext\n\nlast";
    let new = "## para\nnext\n\nlast";
    assert_eq!(spans(old, new, Edit::insert(0, 0)), [(0, 1)]);
}
