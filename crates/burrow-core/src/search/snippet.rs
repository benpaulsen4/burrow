//! The snippet a result shows for a matching line.
//!
//! - **Snippets** are cut as `index::Backlink` cuts its snippet: a trimmed
//!   line over 300 bytes becomes a window from 100 bytes before the first
//!   match to 100 after it, with "…" at cut ends. A match cut by the window
//!   is clipped to it. The snippet is the line as written; the app drops
//!   its markers when it shows it.

use std::ops::Range;

const SNIPPET_MAX: usize = 300;
const SNIPPET_CONTEXT: usize = 100;

/// The line trimmed, cut to a window around the first match when long, and
/// the ranges inside it.
pub(super) fn snippet(line: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let lead = line.len() - line.trim_start().len();
    let text = line.trim();
    let shifted: Vec<Range<usize>> = ranges
        .iter()
        .map(|r| {
            let a = r.start.saturating_sub(lead).min(text.len());
            a..r.end.saturating_sub(lead).min(text.len()).max(a)
        })
        .filter(|r| !r.is_empty())
        .collect();
    if text.len() <= SNIPPET_MAX {
        return (text.to_string(), shifted);
    }
    let first = shifted.first().cloned().unwrap_or(0..0);
    let mut from = first.start.saturating_sub(SNIPPET_CONTEXT);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let mut to = (first.end + SNIPPET_CONTEXT).min(text.len());
    while !text.is_char_boundary(to) {
        to -= 1;
    }
    let lead_dots = if from > 0 { "…" } else { "" };
    let trail_dots = if to < text.len() { "…" } else { "" };
    let s = format!("{lead_dots}{}{trail_dots}", &text[from..to]);
    let shift = lead_dots.len();
    let inside = shifted
        .into_iter()
        .filter(|r| r.start < to && r.end > from)
        .map(|r| r.start.max(from) - from + shift..r.end.min(to) - from + shift)
        .collect();
    (s, inside)
}
