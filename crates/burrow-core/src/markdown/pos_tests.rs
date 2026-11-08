//! Unit tests for position conversion (spec ED-02, FILE-01).
use super::*;

fn lc(line: usize, column: usize) -> LineColumn {
    LineColumn { line, column }
}

#[test]
fn lines_follow_gtk_breaking() {
    let s = Src::new("a\r\nbb\rccc\u{2029}d\ne");
    let lines: Vec<&str> = (0..s.line_count()).map(|l| s.line(l)).collect();
    assert_eq!(lines, ["a", "bb", "ccc", "d", "e"]);
}

#[test]
fn comrak_positions_map_through_a_paragraph_separator() {
    // comrak sees one line "x\u{2029}yz"; GTK sees "x" and "yz".
    let s = Src::new("x\u{2029}yz");
    assert_eq!(s.start(lc(1, 5)), Pos::new(1, 0)); // the 'y' (byte 4, 1-based 5)
    assert_eq!(s.end(lc(1, 6)), Pos::new(1, 2)); // after the 'z'
}

#[test]
fn bom_shifts_line_zero_only() {
    let s = Src::new("\u{feff}ab\ncd");
    assert_eq!(s.comrak_input(), "ab\ncd");
    assert_eq!(s.start(lc(1, 1)), Pos::new(0, 3)); // 'a' sits after the 3-byte BOM
    assert_eq!(s.start(lc(2, 1)), Pos::new(1, 0));
}

#[test]
fn end_steps_over_multibyte_characters() {
    let s = Src::new("aé");
    assert_eq!(s.end(lc(1, 2)), Pos::new(0, 3));
}

#[test]
fn whole_line_includes_the_delimiter_except_on_the_last_line() {
    let s = Src::new("one\r\ntwo");
    assert_eq!(s.whole_line(0), Range::new(Pos::new(0, 0), Pos::new(1, 0)));
    assert_eq!(s.whole_line(1), Range::new(Pos::new(1, 0), Pos::new(1, 3)));
}

#[test]
fn valid_rejects_out_of_range_and_mid_character_positions() {
    let s = Src::new("aé\nb");
    assert!(s.valid(Range::new(Pos::new(0, 0), Pos::new(0, 3))));
    assert!(!s.valid(Range::new(Pos::new(0, 0), Pos::new(0, 2)))); // inside 'é'
    assert!(!s.valid(Range::new(Pos::new(0, 0), Pos::new(0, 9))));
    assert!(!s.valid(Range::new(Pos::new(1, 0), Pos::new(0, 0)))); // reversed
}

#[test]
fn overlaps_works_in_either_direction() {
    let r = Range::new(Pos::new(0, 5), Pos::new(0, 10));
    assert!(r.overlaps(Pos::new(0, 12), Pos::new(0, 8)));
    assert!(!r.overlaps(Pos::new(0, 11), Pos::new(0, 20)));
}
