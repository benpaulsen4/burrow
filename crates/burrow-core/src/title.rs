//! Note titles: deriving one from a note's first line (spec NOTE-03), making
//! it unique, and validating titles typed by the user (spec NOTE-04).

use crate::callout::CALLOUT_HEADER;
use crate::edit::prefix;
use crate::markdown::{BOM, Src, front_matter_close};
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

pub const MAX_TITLE_CHARS: usize = 80;
/// Derived titles also stay under this many bytes: `validate_title` allows
/// 250, and 10 are left for `unique_name`'s " N" suffix.
pub const MAX_DERIVED_TITLE_BYTES: usize = 240;
pub const UNTITLED: &str = "Untitled";
/// Characters a title can't contain: filesystem-unsafe, or meaningful
/// inside a wikilink (`[[a#b^c|d]]`).
const FORBIDDEN: [char; 13] = [
    '/', '\\', ':', '*', '?', '"', '<', '>', '|', '#', '^', '[', ']',
];

/// Quote markers and indentation, then a heading's `#`s (group 1).
static QUOTE_HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[ \t]*>[ \t]?)*[ \t]*(#{1,6}[ \t]+)?").unwrap());
/// A thematic break (`---`, `* * *`, `___`): no text, so it never titles a note.
static THEMATIC_BREAK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[ \t]*(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})$").unwrap()
});
/// A setext underline (`===`) with nothing above it: no text either.
static SETEXT_UNDERLINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t]*=+[ \t]*$").unwrap());
static IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!\[([^\]]*)\]\([^)]*\)").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]*)\]\([^)]*\)").unwrap());
static WIKI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!?\[\[([^\]|]*)(?:\|([^\]]*))?\]\]").unwrap());
/// Delimiters that are always markup: `*`, backticks, and `~~` / `==` pairs.
static EMPHASIS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[*`]|~~|==").unwrap());

/// The title a note gets from its body while it is auto-titled.
///
/// Front matter is found by the same rule as the Markdown parser. The title
/// comes from the first line, after it, that yields text (lines that derive
/// to nothing are skipped). Returns [`UNTITLED`] when no line does.
pub fn derive_title(text: &str) -> String {
    let src = Src::new(text);
    let first = front_matter_close(&src).map_or(0, |close| close + 1);
    (first..src.line_count())
        .map(|l| {
            let line = src.line(l);
            line_title(if l == 0 {
                line.strip_prefix(BOM).unwrap_or(line)
            } else {
                line
            })
        })
        .find(|t| !t.is_empty())
        .unwrap_or_else(|| UNTITLED.to_string())
}

/// The title text one line yields, or "" when it yields none.
fn line_title(line: &str) -> String {
    if THEMATIC_BREAK.is_match(line) || SETEXT_UNDERLINE.is_match(line) {
        return String::new();
    }
    let s = strip_block_prefix(line);
    let s = IMAGE.replace_all(&s, "$1");
    let s = WIKI.replace_all(&s, |c: &regex::Captures| {
        c.get(2)
            .map_or(c[1].to_string(), |a| a.as_str().to_string())
    });
    let s = LINK.replace_all(&s, "$1");
    let s = strip_underscore_emphasis(&EMPHASIS.replace_all(&s, ""));
    let s: String = s
        .chars()
        .map(|c| {
            if FORBIDDEN.contains(&c) || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = truncate_words(trim_title(&s), MAX_TITLE_CHARS, MAX_DERIVED_TITLE_BYTES);
    trim_title(s).to_string()
}

/// The line without its quote markers, then its heading's `#`s or its list
/// and task marker (`edit::prefix`: the editor's rule), then a callout tag.
fn strip_block_prefix(line: &str) -> String {
    let caps = QUOTE_HEADING.captures(line).unwrap();
    let rest = &line[caps.get(0).unwrap().end()..];
    let rest = if caps.get(1).is_some() {
        rest
    } else {
        prefix(rest).item.map_or(rest, |i| &rest[i.content..])
    };
    // The callout rule wants its `>`; the quote markers are already gone.
    let quoted = format!("> {rest}");
    match CALLOUT_HEADER.find(&quoted) {
        Some(m) => quoted[m.end()..].to_string(),
        None => rest.to_string(),
    }
}

/// Drop `_` unless it sits between two alphanumerics (`snake_case` stays).
fn strip_underscore_emphasis(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let keep = |i: usize| {
        chars[i] != '_'
            || (i > 0
                && i + 1 < chars.len()
                && chars[i - 1].is_alphanumeric()
                && chars[i + 1].is_alphanumeric())
    };
    (0..chars.len())
        .filter(|&i| keep(i))
        .map(|i| chars[i])
        .collect()
}

/// Leading and trailing dots and spaces are never part of a title. Trimming
/// both ends at once is stable, so no re-trim pass is needed.
fn trim_title(s: &str) -> &str {
    s.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

/// Cut to at most `max_chars` characters and `max_bytes` bytes, at a word
/// boundary when there is one (and always at a grapheme boundary).
fn truncate_words(s: &str, max_chars: usize, max_bytes: usize) -> &str {
    // The byte offset where character `max_chars` (the first excess one) starts.
    let mut cut = s.char_indices().nth(max_chars).map_or(s.len(), |(i, _)| i);
    if cut > max_bytes {
        cut = max_bytes;
    }
    if cut == s.len() {
        return s;
    }
    // Back up to the last grapheme boundary at or before `cut`.
    cut = s
        .grapheme_indices(true)
        .map(|(i, _)| i)
        .take_while(|&i| i <= cut)
        .last()
        .unwrap_or(0);
    if cut == 0 {
        return "";
    }
    let head = &s[..cut];
    if s[cut..].starts_with(' ') {
        return head;
    }
    match head.rfind(' ') {
        Some(i) => &head[..i],
        None => head,
    }
}

/// `base`, or `base 2`, `base 3`, … — the first that `taken` says is free.
pub fn unique_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|candidate| !taken(candidate))
        .expect("infinite iterator")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TitleError {
    Empty,
    /// The first forbidden character found.
    InvalidChar(char),
    /// Starts with `.` (would be hidden).
    LeadingDot,
    /// Ends with `.` or a space (unsafe on some filesystems and sync tools).
    TrailingDotOrSpace,
    TooLong,
}

/// Check a title the user typed into the title field (spec NOTE-04).
pub fn validate_title(title: &str) -> Result<(), TitleError> {
    if title.trim().is_empty() {
        return Err(TitleError::Empty);
    }
    if let Some(c) = title
        .chars()
        .find(|c| FORBIDDEN.contains(c) || c.is_control())
    {
        return Err(TitleError::InvalidChar(c));
    }
    if title.starts_with('.') {
        return Err(TitleError::LeadingDot);
    }
    if title.ends_with(['.', ' ']) {
        return Err(TitleError::TrailingDotOrSpace);
    }
    if title.len() > 250 {
        return Err(TitleError::TooLong);
    }
    Ok(())
}

/// `title` plus the `.md` extension.
pub fn file_name(title: &str) -> String {
    format!("{title}.md")
}

/// The one case-insensitive comparison key for note and folder names, links
/// and tags: NFC, then lowercase.
pub fn fold(name: &str) -> String {
    name.nfc().flat_map(char::to_lowercase).collect()
}

/// Whether two names are the same name: equal after [`fold`].
pub fn names_clash(a: &str, b: &str) -> bool {
    fold(a) == fold(b)
}

/// Whether `name` clashes with any of `names`. `names` are the *other*
/// entries in the folder and never include the one being named (callers
/// guarantee it), so a case-only rename of the item itself passes while a
/// case-variant sibling still counts as taken.
pub fn is_taken(name: &str, names: impl IntoIterator<Item = impl AsRef<str>>) -> bool {
    let key = fold(name);
    names.into_iter().any(|n| fold(n.as_ref()) == key)
}

/// The title of a file: its stem, as in the tree.
pub fn of_path(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The title an auto-titled note should have now: `derive_title(text)`, made
/// unique among `siblings` (stems of the *other* notes in its folder, never
/// including the note itself, compared case-insensitively). Idempotent: the
/// note's own stem is not in `siblings`, so a note already named correctly
/// gets its own name back.
pub fn auto_title(text: &str, siblings: &[String]) -> String {
    unique_name(&derive_title(text), |n| is_taken(n, siblings))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameError {
    Invalid(TitleError),
    Taken,
}

/// NOTE-04: validate `new_title`, then refuse a name taken by another note in
/// the folder (case-insensitive). `siblings` excludes the note itself, so a
/// case-only rename of the note is legal.
pub fn check_rename(new_title: &str, siblings: &[String]) -> Result<(), RenameError> {
    validate_title(new_title).map_err(RenameError::Invalid)?;
    if is_taken(new_title, siblings) {
        return Err(RenameError::Taken);
    }
    Ok(())
}

/// Characters the title field refuses as you type (NOTE-04).
pub fn is_forbidden_char(c: char) -> bool {
    FORBIDDEN.contains(&c) || c.is_control()
}

/// NOTE-03 empty notes: whitespace only, and no front matter.
pub fn is_empty_note(text: &str) -> bool {
    let text = text.strip_prefix(BOM).unwrap_or(text);
    text.trim().is_empty() && front_matter_close(&Src::new(text)).is_none()
}
