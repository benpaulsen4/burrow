//! The parsed query (NAV-05, ED-21): words and "quoted phrases", folded.
//!
//! - **Phrases:** an unmatched quote runs to the end of the input; a
//!   phrase's ends are trimmed (find's `Query::phrase` keeps them, as
//!   typed). Repeated terms count once.

use super::fold::{MASK, fold_char};
use memchr::memmem::Finder;

/// A parsed query: words and "quoted phrases", folded. Empty when the input
/// has no terms (only spaces or empty quotes).
#[derive(Clone, Debug, Default)]
pub struct Query {
    /// Folded, distinct, never empty.
    pub(super) terms: Vec<String>,
    pub(super) finders: Vec<Finder<'static>>,
}

impl Query {
    pub fn parse(input: &str) -> Query {
        let mut q = Query::default();
        let mut rest = input;
        loop {
            rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            let term = if let Some(after) = rest.strip_prefix('"') {
                let (phrase, next) = match after.find('"') {
                    Some(i) => (&after[..i], &after[i + 1..]),
                    None => (after, ""),
                };
                rest = next;
                phrase
            } else {
                let end = rest
                    .find(|c: char| c.is_whitespace() || c == '"')
                    .unwrap_or(rest.len());
                let word = &rest[..end];
                rest = &rest[end..];
                word
            };
            q.push(term);
        }
        q
    }

    /// ED-21 (§20): the whole of `text` as one phrase, exactly as typed:
    /// quotes, and spaces at its ends, included, with no query syntax. Find
    /// in note matches its text this way, as GNOME Text Editor does. It is
    /// folded as any term is; only an empty `text` is an empty query.
    pub fn phrase(text: &str) -> Query {
        let mut q = Query::default();
        q.push_term(text, false);
        q
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    pub(super) fn push(&mut self, term: &str) {
        self.push_term(term, true);
    }

    /// `trim`: drop spaces at the ends (a word or quoted phrase of a search
    /// query), or keep them (find's text, as typed).
    fn push_term(&mut self, term: &str, trim: bool) {
        let mut folded = String::with_capacity(term.len());
        for c in term.chars() {
            match c {
                // A phrase never spans lines.
                '\n' | '\r' | '\u{2029}' => folded.push(' '),
                MASK => {}
                c => fold_char(c, &mut folded),
            }
        }
        let folded = if trim {
            folded.trim().to_string()
        } else {
            folded
        };
        if folded.is_empty() || self.terms.contains(&folded) {
            return;
        }
        self.finders
            .push(Finder::new(folded.as_bytes()).into_owned());
        self.terms.push(folded);
    }
}
