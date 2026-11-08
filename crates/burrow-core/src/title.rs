//! Note titles: deriving one from a note's first line (spec NOTE-03), making
//! it unique, and validating titles typed by the user (spec NOTE-04).

use regex::Regex;
use std::sync::LazyLock;

pub const MAX_TITLE_CHARS: usize = 80;
pub const UNTITLED: &str = "Untitled";
/// Characters a title can't contain: filesystem-unsafe, or meaningful
/// inside a wikilink (`[[a#b^c|d]]`).
const FORBIDDEN: [char; 13] = ['/', '\\', ':', '*', '?', '"', '<', '>', '|', '#', '^', '[', ']'];

static BLOCK_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[ \t]*>[ \t]?)*[ \t]*(?:#{1,6}[ \t]+|[-*+][ \t]+(?:\[[ xX]\][ \t]+)?|\d+[.)][ \t]+(?:\[[ xX]\][ \t]+)?)?(?:\[![A-Za-z-]+\][+-]?[ \t]*)?").unwrap()
});
static IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!\[([^\]]*)\]\([^)]*\)").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]*)\]\([^)]*\)").unwrap());
static WIKI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!?\[\[([^\]|]*)(?:\|([^\]]*))?\]\]").unwrap());
static EMPHASIS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[*_~=`]+").unwrap());

/// The title a note gets from its body while it is auto-titled.
///
/// Uses the first non-empty line after any front matter. Returns
/// [`UNTITLED`] when there is nothing usable.
pub fn derive_title(text: &str) -> String {
    let line = first_content_line(text).unwrap_or("");
    let s = BLOCK_PREFIX.replace(line, "");
    let s = IMAGE.replace_all(&s, "$1");
    let s = WIKI.replace_all(&s, |c: &regex::Captures| {
        c.get(2).map_or(c[1].to_string(), |a| a.as_str().to_string())
    });
    let s = LINK.replace_all(&s, "$1");
    let s = EMPHASIS.replace_all(&s, "");
    let s: String = s.chars().map(|c| if FORBIDDEN.contains(&c) || c.is_control() { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_start_matches('.').trim().trim_end_matches(['.', ' ']);
    let s = truncate_words(s, MAX_TITLE_CHARS);
    if s.is_empty() { UNTITLED.to_string() } else { s }
}

fn first_content_line(text: &str) -> Option<&str> {
    let mut lines = text.lines();
    let mut first = lines.next()?;
    if first.trim_end() == "---" {
        // Skip front matter.
        for l in lines.by_ref() {
            if matches!(l.trim_end(), "---" | "...") {
                break;
            }
        }
        first = lines.find(|l| !l.trim().is_empty())?;
        return Some(first);
    }
    std::iter::once(first).chain(lines).find(|l| !l.trim().is_empty())
}

fn truncate_words(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    match cut.rfind(' ') {
        Some(i) if i > 0 => cut[..i].trim_end().to_string(),
        _ => cut,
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
    if let Some(c) = title.chars().find(|c| FORBIDDEN.contains(c) || c.is_control()) {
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
