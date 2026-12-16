//! Callouts (spec ED-15, board B7): the text of a new one, and changing a
//! callout's type. Pure: the editor (`editor/callout.rs`) applies the
//! splices.
//!
//! - **A new callout** is `> [!note] Note` and a second line `> `, with the
//!   title selected. The title is the type's name in the user's language,
//!   which the editor passes in.
//! - **Changing the type** rewrites only the `[!type]` text: the title is
//!   kept, unless it is still the old type's default title ("Note" →
//!   "Warning"), or reads as the type itself (`[!info] Info`). A fold
//!   marker (`[!tip]-`) stays. Choosing the type the callout already has
//!   (an alias too: `[!success]` is a tip) changes nothing (FILE-03).

use crate::edit::Splice;
use crate::markdown::CalloutKind;
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

/// A callout's first line from its `>`: the quote marker (group 1), the
/// type (group 2), then a fold marker and the blanks before the title. The
/// one rule: the parser, the type change and titles all use it.
pub(crate) static CALLOUT_HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([ \t]*>[ \t]?)\[!([A-Za-z-]+)\][+-]?[ \t]*").unwrap());

/// The four types the picker lists, in B7's order.
pub const KINDS: [CalloutKind; 4] = [
    CalloutKind::Note,
    CalloutKind::Tip,
    CalloutKind::Warning,
    CalloutKind::Danger,
];

/// Where a callout's first line holds its parts (bytes in the line).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The type's text, inside `[!` and `]`.
    pub ty: Range<usize>,
    /// The title, without the spaces after it (empty at the line's end).
    pub title: Range<usize>,
}

/// The header of the callout whose `>` is at byte `col` of `line` (after a
/// list marker or an outer quote's `>`), if `line` starts one.
pub fn header(line: &str, col: usize) -> Option<Header> {
    let col = col.min(line.len());
    let rest = line.get(col..)?;
    let c = CALLOUT_HEADER.captures(rest)?;
    let ty = c.get(2)?.range();
    let start = col + c.get(0)?.end();
    let end = line.trim_end().len().max(start);
    Some(Header {
        ty: col + ty.start..col + ty.end,
        title: start..end,
    })
}

/// A new callout of `kind` titled `title`, as `"\n"`-joined lines, and
/// where the title is in its first line.
pub fn new_callout(kind: CalloutKind, title: &str) -> (String, Range<usize>) {
    let head = format!("> [!{}] ", kind.name());
    let at = head.len();
    (format!("{head}{title}\n> "), at..at + title.len())
}

/// A type change for one callout's first line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retyped {
    /// In order, on the line, not overlapping.
    pub splices: Vec<Splice>,
    /// Where the title is once they are made.
    pub title: Range<usize>,
}

/// Make the callout whose `>` is at byte `col` of `line` a `kind` one.
/// `default_title` is a type's default title (the editor's translated
/// names). `None`: not a callout's first line, or `kind` is its type
/// already, so nothing changes (FILE-03).
pub fn retype(
    line: &str,
    col: usize,
    kind: CalloutKind,
    default_title: impl Fn(CalloutKind) -> String,
) -> Option<Retyped> {
    let h = header(line, col)?;
    let written = &line[h.ty.clone()];
    let old = CalloutKind::known(written);
    if old == Some(kind) {
        return None;
    }
    let name = kind.name();
    let mut splices = vec![Splice::new(h.ty.clone(), name)];
    let title = &line[h.title.clone()];
    let is_default = !title.is_empty()
        && (old.is_some_and(|k| default_title(k) == title) || title.eq_ignore_ascii_case(written));
    let new_title = if is_default {
        let t = default_title(kind);
        splices.push(Splice::new(h.title.clone(), t.clone()));
        t
    } else {
        title.to_string()
    };
    let start = h.title.start + name.len() - h.ty.len();
    Some(Retyped {
        splices,
        title: start..start + new_title.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_rule_has_quote_and_type_groups() {
        let c = CALLOUT_HEADER.captures("  >\t[!tip]- Title").unwrap();
        assert_eq!(&c[1], "  >\t");
        assert_eq!(&c[2], "tip");
        assert_eq!(c.get(0).unwrap().as_str(), "  >\t[!tip]- ");
        assert!(CALLOUT_HEADER.is_match(">[!a-b]"));
        assert!(!CALLOUT_HEADER.is_match("> [!x1]"));
        assert!(!CALLOUT_HEADER.is_match("> > [!note]"));
        assert!(!CALLOUT_HEADER.is_match("[!note]"));
    }

    fn titles(k: CalloutKind) -> String {
        match k {
            CalloutKind::Note => "Note",
            CalloutKind::Tip => "Tip",
            CalloutKind::Warning => "Warning",
            CalloutKind::Danger => "Danger",
        }
        .to_string()
    }

    /// The line after retyping, and its title.
    fn re(line: &str, col: usize, kind: CalloutKind) -> Option<(String, String)> {
        let r = retype(line, col, kind, titles)?;
        let mut out = line.to_string();
        for s in r.splices.iter().rev() {
            out.replace_range(s.range.clone(), &s.text);
        }
        let title = out[r.title.clone()].to_string();
        Some((out, title))
    }

    #[test]
    fn known_types_and_aliases() {
        assert_eq!(CalloutKind::known("note"), Some(CalloutKind::Note));
        assert_eq!(CalloutKind::known("Info"), Some(CalloutKind::Note));
        assert_eq!(CalloutKind::known("success"), Some(CalloutKind::Tip));
        assert_eq!(CalloutKind::known("FAQ"), Some(CalloutKind::Warning));
        assert_eq!(CalloutKind::known("error"), Some(CalloutKind::Danger));
        assert_eq!(CalloutKind::known("abstract"), None);
        // Unknown types still render as notes.
        assert_eq!(CalloutKind::from_type("abstract"), CalloutKind::Note);
        let names: Vec<_> = KINDS.iter().map(|k| k.name()).collect();
        assert_eq!(names, ["note", "tip", "warning", "danger"]);
        let aliases: Vec<_> = KINDS.iter().map(|k| k.alias()).collect();
        assert_eq!(
            aliases,
            [Some("info"), Some("success"), None, Some("error")]
        );
    }

    #[test]
    fn a_new_callout_is_two_lines_with_its_title_marked() {
        let (text, t) = new_callout(CalloutKind::Note, "Note");
        assert_eq!(text, "> [!note] Note\n> ");
        assert_eq!(&text[t], "Note");
        let (text, t) = new_callout(CalloutKind::Warning, "Achtung");
        assert_eq!(text, "> [!warning] Achtung\n> ");
        assert_eq!(&text[t], "Achtung");
    }

    #[test]
    fn the_header_is_found_from_the_quote_column() {
        let h = header("> [!tip] Remember this  ", 0).unwrap();
        assert_eq!(h.ty, 4..7);
        assert_eq!(h.title, 9..22);
        // In a list item, and in an outer quote.
        let h = header("- > [!note] x", 2).unwrap();
        assert_eq!(h.ty, 6..10);
        assert_eq!(h.title, 12..13);
        assert_eq!(header("> > [!danger]", 2).unwrap().ty, 6..12);
        // No title: an empty range at the end.
        let h = header("> [!note]", 0).unwrap();
        assert_eq!(h.title, 9..9);
        // A fold marker sits between the type and the title.
        assert_eq!(header("> [!tip]- Folded", 0).unwrap().title, 10..16);
        assert_eq!(header("> plain quote", 0), None);
        assert_eq!(header("> [!note] x", 9), None);
    }

    #[test]
    fn retyping_rewrites_only_the_type_and_keeps_a_title() {
        assert_eq!(
            re("> [!tip] Remember this", 0, CalloutKind::Warning),
            Some(("> [!warning] Remember this".into(), "Remember this".into()))
        );
        // The fold marker and the spaces stay.
        assert_eq!(
            re("> [!note]-  Folded ", 0, CalloutKind::Danger).unwrap().0,
            "> [!danger]-  Folded "
        );
        // Nested: only the callout's own `[!type]`.
        assert_eq!(
            re("- > [!note] x", 2, CalloutKind::Tip).unwrap().0,
            "- > [!tip] x"
        );
        // No title: none is added.
        assert_eq!(
            re("> [!note]", 0, CalloutKind::Tip),
            Some(("> [!tip]".into(), String::new()))
        );
    }

    #[test]
    fn a_default_title_follows_the_type() {
        // The old type's default title.
        assert_eq!(
            re("> [!note] Note", 0, CalloutKind::Warning),
            Some(("> [!warning] Warning".into(), "Warning".into()))
        );
        assert_eq!(
            re("> [!warning] Warning", 0, CalloutKind::Note),
            Some(("> [!note] Note".into(), "Note".into()))
        );
        // A title that reads as the written type, an alias too.
        assert_eq!(
            re("> [!info] Info", 0, CalloutKind::Tip).unwrap().0,
            "> [!tip] Tip"
        );
        assert_eq!(
            re("> [!abstract] abstract", 0, CalloutKind::Note)
                .unwrap()
                .0,
            "> [!note] Note"
        );
        // Another type's default title is the user's text.
        assert_eq!(
            re("> [!tip] Note", 0, CalloutKind::Danger).unwrap().0,
            "> [!danger] Note"
        );
    }

    #[test]
    fn the_current_type_changes_nothing() {
        assert_eq!(re("> [!note] Note", 0, CalloutKind::Note), None);
        // Aliases are that type.
        assert_eq!(re("> [!success] Done", 0, CalloutKind::Tip), None);
        assert_eq!(re("> [!info] x", 0, CalloutKind::Note), None);
        assert_eq!(re("> [!ERROR] x", 0, CalloutKind::Danger), None);
        // A type that isn't one of the four is rewritten, Note too.
        assert_eq!(
            re("> [!abstract] Sum", 0, CalloutKind::Note).unwrap().0,
            "> [!note] Sum"
        );
        // Not a callout.
        assert_eq!(re("> quote", 0, CalloutKind::Tip), None);
    }
}
