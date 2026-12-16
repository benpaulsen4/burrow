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

#[test]
fn overlaps_needs_a_shared_character() {
    let r = Range::new(Pos::new(1, 0), Pos::new(1, 4));
    // Triple-click on line 0 selects (0,0)..(1,0): it only meets line 1.
    assert!(!r.overlaps(Pos::new(0, 0), Pos::new(1, 0)));
    assert!(!r.overlaps(Pos::new(1, 4), Pos::new(2, 0)));
    assert!(r.overlaps(Pos::new(0, 0), Pos::new(1, 1)));
    assert!(r.overlaps(Pos::new(1, 3), Pos::new(1, 9)));
    // A selection inside the range, and one covering it.
    assert!(r.overlaps(Pos::new(1, 1), Pos::new(1, 2)));
    assert!(r.overlaps(Pos::new(0, 0), Pos::new(9, 0)));
    // An empty selection is a caret, not a selection.
    assert!(!r.overlaps(Pos::new(1, 2), Pos::new(1, 2)));
}

#[test]
fn caret_neighbours_are_whole_characters_on_the_same_line() {
    let c = Caret::new(Pos::new(3, 2), "é**b**");
    assert_eq!(c.before, Pos::new(3, 0));
    assert_eq!(c.after, Pos::new(3, 3));
    let start = Caret::new(Pos::new(3, 0), "ab");
    assert_eq!(
        (start.before, start.after),
        (Pos::new(3, 0), Pos::new(3, 1))
    );
    let end = Caret::new(Pos::new(3, 2), "ab");
    assert_eq!((end.before, end.after), (Pos::new(3, 1), Pos::new(3, 2)));
    // Past the end, or inside a character, clamps back to a boundary.
    assert_eq!(Caret::new(Pos::new(0, 9), "ab").at, Pos::new(0, 2));
    assert_eq!(Caret::new(Pos::new(0, 1), "é").at, Pos::new(0, 0));
}

#[test]
fn touches_reaches_one_character_either_side() {
    let line = "日**b**日x";
    // `**b**` is bytes 3..8; the CJK characters are 3 bytes each.
    let r = Range::new(Pos::new(0, 3), Pos::new(0, 8));
    assert!(
        r.touches(Caret::new(Pos::new(0, 0), line)),
        "one character before"
    );
    assert!(
        r.touches(Caret::new(Pos::new(0, 11), line)),
        "one character after"
    );
    assert!(!r.touches(Caret::new(Pos::new(0, 12), line)));
}

#[test]
fn touches_never_crosses_a_line_break() {
    // A range ending at the start of the next line (a whole-line marker)
    // reaches one character into that line, and no further.
    let r = Range::new(Pos::new(0, 0), Pos::new(1, 0));
    assert!(r.touches(Caret::new(Pos::new(1, 1), "abc")));
    assert!(!r.touches(Caret::new(Pos::new(1, 2), "abc")));
    let heading = Range::new(Pos::new(2, 0), Pos::new(2, 4));
    assert!(!heading.touches(Caret::new(Pos::new(1, 3), "abc")));
}

#[test]
fn caret_neighbours_skip_combining_marks() {
    // NFD `e` + U+0301 is one grapheme (3 bytes); the bold starts at byte 3.
    let line = "e\u{301}**b**";
    let r = Range::new(Pos::new(0, 3), Pos::new(0, 8));
    let c = Caret::new(Pos::new(0, 0), line);
    assert_eq!(c.after, Pos::new(0, 3));
    assert!(
        r.touches(c),
        "caret before a decomposed letter reveals the bold"
    );
}

#[test]
fn caret_neighbours_keep_zwj_emoji_whole() {
    // 👩 ZWJ 💻 is one grapheme of 11 bytes; the bold starts at byte 11.
    let line = "👩\u{200d}💻**b**";
    let r = Range::new(Pos::new(0, 11), Pos::new(0, 16));
    assert!(r.touches(Caret::new(Pos::new(0, 0), line)));
}

#[test]
fn caret_neighbours_keep_flags_whole() {
    // 🇦🇺 is one grapheme of 8 bytes (two regional indicators).
    let line = "🇦🇺**b**";
    let r = Range::new(Pos::new(0, 8), Pos::new(0, 13));
    assert!(r.touches(Caret::new(Pos::new(0, 0), line)));
}

#[test]
fn caret_neighbours_on_the_left_keep_multi_codepoint_graphemes_whole() {
    // The bold ends at byte 5, right before `e` + U+0301 (one grapheme).
    let line = "**b**e\u{301}";
    let r = Range::new(Pos::new(0, 0), Pos::new(0, 5));
    let c = Caret::new(Pos::new(0, 8), line);
    assert_eq!(c.before, Pos::new(0, 5));
    assert!(r.touches(c));
}

#[test]
fn line_breaks_follow_gtk() {
    let t = "a\nb\r\nc\rd\u{2029}e";
    let got: Vec<&str> = line_breaks(t).map(|r| &t[r]).collect();
    assert_eq!(got, ["a", "b", "c", "d", "e"]);
    assert_eq!(line_breaks("").count(), 1);
    assert_eq!(
        line_breaks("x\n").map(|r| r.len()).collect::<Vec<_>>(),
        [1, 0]
    );
}

#[test]
fn comrak_lines_do_not_break_at_a_paragraph_separator() {
    let t = "a\u{2029}b\rc";
    let got: Vec<&str> = line_breaks_with(t, false).map(|r| &t[r]).collect();
    assert_eq!(got, ["a\u{2029}b", "c"]);
}

#[test]
fn a_tab_moves_to_the_next_multiple_of_four() {
    assert_eq!(columns(""), 0);
    assert_eq!(columns("  "), 2);
    assert_eq!(columns("\t"), 4);
    assert_eq!(columns(" \t"), 4);
    assert_eq!(columns("   \t"), 4);
    assert_eq!(columns("    \t"), 8);
    assert_eq!(columns("\t\t"), 8);
    // Every other char is one column, whatever its width in bytes.
    assert_eq!(columns("\u{e9}>\t"), 4);
}
