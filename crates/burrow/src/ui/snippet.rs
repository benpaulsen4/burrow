//! Chipped snippets: a line with its link or search matches padded inside a
//! tint, and the Pango attributes that paint it (B4, C2).

use crate::editor::palette;
use relm4::gtk::{gdk, pango};
use std::ops::Range;

/// The chip's padding: a narrow no-break space either side of the link,
/// inside its tint (B4's `mark` has 2 px each side; Pango can't pad a
/// background).
const CHIP_PAD: char = '\u{202f}';

/// The snippet as a row shows it: `text` with the link padded inside its
/// chip, and the chip's range in the result (byte offsets). A range that
/// isn't in the text is shown as it is, with no chip.
pub(crate) fn chipped(text: &str, link: &Range<usize>) -> (String, Option<Range<usize>>) {
    let (out, chips) = chipped_all(text, std::slice::from_ref(link));
    (out, chips.into_iter().next())
}

/// `chipped` for several ranges (a search snippet's matches, NAV-05):
/// ascending, not overlapping. Each range that is in the text gets its
/// padding; one that isn't (empty, past the end, inside a character, or
/// before the previous one's end) is left out, and its text shows plain.
pub(crate) fn chipped_all(text: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len() + ranges.len() * 2 * CHIP_PAD.len_utf8());
    let mut chips = Vec::with_capacity(ranges.len());
    let mut done = 0;
    for r in ranges {
        let ok = r.start < r.end
            && r.start >= done
            && r.end <= text.len()
            && text.is_char_boundary(r.start)
            && text.is_char_boundary(r.end);
        if !ok {
            continue;
        }
        out.push_str(&text[done..r.start]);
        let start = out.len();
        out.push(CHIP_PAD);
        out.push_str(&text[r.clone()]);
        out.push(CHIP_PAD);
        chips.push(start..out.len());
        done = r.end;
    }
    out.push_str(&text[done..]);
    (out, chips)
}

/// A colour as Pango's 16-bit channels.
fn to16(v: f32) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
}

/// Pango attributes for a snippet (B4, C2): the whole line in the dim text
/// colour when `dim`, and each chip with `bg` under the same text
/// (THEME-01: the palette's colours, which follow the style and accent).
pub(crate) fn snippet_attrs(
    len: usize,
    chips: &[Range<usize>],
    bg: gdk::RGBA,
    dim: bool,
) -> pango::AttrList {
    let list = pango::AttrList::new();
    if dim {
        let p = palette::current();
        let mut fg = pango::AttrColor::new_foreground(
            to16(p.dim.red()),
            to16(p.dim.green()),
            to16(p.dim.blue()),
        );
        fg.set_start_index(0);
        fg.set_end_index(len as u32);
        list.insert(fg);
    }
    for chip in chips {
        let (start, end) = (chip.start as u32, chip.end as u32);
        let mut tint =
            pango::AttrColor::new_background(to16(bg.red()), to16(bg.green()), to16(bg.blue()));
        let mut alpha = pango::AttrInt::new_background_alpha(to16(bg.alpha()));
        tint.set_start_index(start);
        tint.set_end_index(end);
        alpha.set_start_index(start);
        alpha.set_end_index(end);
        list.insert(tint);
        list.insert(alpha);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_link_chip_is_padded_inside_its_tint() {
        let (s, chip) = chipped("Did the Weekly review.", &(8..21));
        let chip = chip.unwrap();
        assert_eq!(&s[chip.clone()], "\u{202f}Weekly review\u{202f}");
        assert_eq!(&s[..chip.start], "Did the ");
        assert_eq!(&s[chip.end..], ".");
        // No link, or one that isn't in the text: no chip, the text as is.
        assert_eq!(chipped("short", &(9..12)), ("short".to_string(), None));
        assert_eq!(chipped("short", &(2..2)), ("short".to_string(), None));
        assert_eq!(chipped("Ünï", &(1..2)), ("Ünï".to_string(), None));
    }

    #[test]
    fn every_match_gets_its_own_chip() {
        let (s, chips) = chipped_all("restic and Restic", &[0..6, 11..17]);
        let shown: Vec<&str> = chips.iter().map(|c| &s[c.clone()]).collect();
        assert_eq!(shown, ["\u{202f}restic\u{202f}", "\u{202f}Restic\u{202f}"]);
        assert_eq!(&s[chips[0].end..chips[1].start], " and ");
        // A range that isn't in the text, or goes backwards, is left out.
        let (s, chips) = chipped_all("abc", &[1..2, 0..1, 2..9]);
        assert_eq!((s.as_str(), chips.len()), ("a\u{202f}b\u{202f}c", 1));
        assert_eq!(chipped_all("abc", &[]), ("abc".to_string(), Vec::new()));
    }
}
