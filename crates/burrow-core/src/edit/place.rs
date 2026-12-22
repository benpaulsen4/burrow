use super::Splice;

/// Where an inserted block goes (ED-13): `splice` on the cursor's line, with
/// the block starting `block_at` bytes into `splice.text`, at the start of a
/// line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub splice: Splice,
    pub block_at: usize,
}

/// Put `block` (lines joined with `"\n"`) at the cursor's line `line`, with
/// `prev` and `next` the lines around it (`None` at the note's start or
/// end). On a blank line the block replaces it; on a line with text it goes
/// on a new line after it. Either way a blank line separates it from text
/// before and after it (ED-13: `---` under a paragraph would be a heading
/// underline, and a table straight after a paragraph line would be read
/// into it). At the very top of the note, a block whose first line is a
/// dash rule (`---`, a divider) gets a blank line before it too, or it
/// would open front matter; other blocks (a table, a callout) can start the
/// note. Line breaks are `"\n"`; the editor converts them (FILE-01).
pub fn place_block(prev: Option<&str>, line: &str, next: Option<&str>, block: &str) -> Placed {
    let text = |s: Option<&str>| s.is_some_and(|s| !s.trim().is_empty());
    let after = if text(next) { "\n" } else { "" };
    if line.trim().is_empty() {
        let first = block.lines().next().unwrap_or("").trim();
        let rule = first.len() >= 3 && first.bytes().all(|b| b == b'-');
        let before = if text(prev) || (prev.is_none() && rule) {
            "\n"
        } else {
            ""
        };
        Placed {
            splice: Splice::new(0..line.len(), format!("{before}{block}{after}")),
            block_at: before.len(),
        }
    } else {
        Placed {
            splice: Splice::new(line.len()..line.len(), format!("\n\n{block}{after}")),
            block_at: 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The note after placing `block` at `line` of `note`.
    fn placed(note: &str, line: usize, block: &str) -> (String, usize) {
        let lines: Vec<&str> = note.split('\n').collect();
        let p = place_block(
            line.checked_sub(1).map(|l| lines[l]),
            lines[line],
            lines.get(line + 1).copied(),
            block,
        );
        let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        out[line].replace_range(p.splice.range.clone(), &p.splice.text);
        let joined = out.join("\n");
        let before: usize = lines[..line].iter().map(|l| l.len() + 1).sum();
        (joined, before + p.splice.range.start + p.block_at)
    }

    #[test]
    fn place_block_keeps_a_blank_line_around_the_block() {
        let b = "B1\nB2";
        // On a blank line between paragraphs: blank lines added both sides.
        let (t, at) = placed("a\n\nc", 1, b);
        assert_eq!(t, "a\n\nB1\nB2\n\nc");
        assert_eq!(&t[at..at + 2], "B1");
        // A blank line already there on each side: none added.
        assert_eq!(placed("a\n\n\n\nc", 2, b).0, "a\n\nB1\nB2\n\nc");
        // At the note's start and end.
        assert_eq!(placed("", 0, b).0, "B1\nB2");
        assert_eq!(placed("a\n", 1, b).0, "a\n\nB1\nB2");
        // On a line with text: on a new line after it.
        let (t, at) = placed("a\nc", 0, b);
        assert_eq!(t, "a\n\nB1\nB2\n\nc");
        assert_eq!(&t[at..at + 2], "B1");
        assert_eq!(placed("a", 0, b).0, "a\n\nB1\nB2");
        assert_eq!(placed("a\n", 0, b).0, "a\n\nB1\nB2\n");
        // A line of spaces is blank, and goes.
        assert_eq!(placed("a\n  \n", 1, b).0, "a\n\nB1\nB2\n");
        // At the note's top, a divider would open front matter: a blank
        // line goes first. A table or callout can start the note.
        let (t, at) = placed("", 0, "---");
        assert_eq!(t, "\n---");
        assert_eq!(&t[at..], "---");
        assert_eq!(placed("\nb", 0, "---").0, "\n---\n\nb");
        assert_eq!(placed("", 0, "| a |\n|---|").0, "| a |\n|---|");
        assert_eq!(placed("", 0, "> [!note] Note\n> ").0, "> [!note] Note\n> ");
        // Not at the top, the line before does it.
        assert_eq!(placed("\n\n", 1, "---").0, "\n---\n");
    }
}
