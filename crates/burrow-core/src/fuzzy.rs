//! Fuzzy matching for names (spec ED-16; the quick switcher and search reuse
//! it, NAV-04, NAV-05): a query matches a candidate when its characters
//! appear in order. Matching is case-insensitive and accent-folded, as
//! `vault::natural_cmp` folds. The score rewards a match at the start of a
//! word and runs of consecutive characters, and the best-scoring alignment
//! wins, so `net` finds the `Net` of "Network notes" rather than the one in
//! "Home server setup".

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// A successful match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    /// Higher is better. Only comparable between matches of the same query.
    pub score: i32,
    /// The candidate's matched characters, as indices into
    /// `candidate.chars()`, ascending: one per non-space query character.
    pub positions: Vec<usize>,
}

const BASE: i32 = 16;
/// A character that starts a word (after a space, `/`, `-` and so on).
const WORD_START: i32 = 10;
/// A lower-case letter followed by an upper-case one (`camelCase`).
const CAMEL: i32 = 6;
/// A character right after the one before it in the query.
const CONSECUTIVE: i32 = 8;
/// Skipping characters between two matches: the first, then each further one.
const GAP_OPEN: i32 = 3;
const GAP_EXTEND: i32 = 1;
/// Characters before the first match, each (capped), and after the last,
/// each (capped, halved): so shorter names and earlier matches rank first.
const LEAD: i32 = 1;
const LEAD_CAP: i32 = 4;
const TAIL_CAP: i32 = 40;
const NONE: i32 = i32::MIN / 2;

/// One character, folded: decomposed, its combining marks dropped, lowered.
/// Always one `char` (the first of the fold), so positions stay aligned with
/// the original text.
fn fold(c: char) -> char {
    let base = c
        .to_string()
        .nfd()
        .find(|d| !is_combining_mark(*d))
        .unwrap_or(c);
    base.to_lowercase().next().unwrap_or(base)
}

/// Match `query` against `candidate`. Spaces in the query are ignored, so
/// `home srv` matches "Home server". An empty query matches everything with
/// a score of 0.
pub fn fuzzy_match(query: &str, candidate: &str) -> Option<Match> {
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(fold)
        .collect();
    if q.is_empty() {
        return Some(Match {
            score: 0,
            positions: Vec::new(),
        });
    }
    let orig: Vec<char> = candidate.chars().collect();
    let (m, n) = (q.len(), orig.len());
    if m > n {
        return None;
    }
    let c: Vec<char> = orig.iter().map(|&ch| fold(ch)).collect();

    // Cheap rejection: the characters must at least appear in order.
    let mut at = 0;
    for &ch in &c {
        if at < m && ch == q[at] {
            at += 1;
        }
    }
    if at < m {
        return None;
    }

    // bonus[j]: what matching at j is worth beyond the base.
    let bonus: Vec<i32> = (0..n)
        .map(|j| {
            if j == 0 || !orig[j - 1].is_alphanumeric() {
                WORD_START
            } else if orig[j - 1].is_lowercase() && orig[j].is_uppercase() {
                CAMEL
            } else {
                0
            }
        })
        .collect();

    // best[i][j]: the best score with q[i] matched at c[j].
    let mut best = vec![NONE; m * n];
    for i in 0..m {
        // gap: the best earlier match at least one character short of j-1.
        let mut gap = NONE;
        for j in 0..n {
            if i > 0 && j >= 2 {
                let from = best[(i - 1) * n + j - 2];
                gap = (gap - GAP_EXTEND).max(if from > NONE { from - GAP_OPEN } else { NONE });
            }
            if c[j] != q[i] {
                continue;
            }
            let prev = if i == 0 {
                -(j as i32 * LEAD).min(LEAD_CAP)
            } else {
                let run = if j >= 1 {
                    let p = best[(i - 1) * n + j - 1];
                    if p > NONE { p + CONSECUTIVE } else { NONE }
                } else {
                    NONE
                };
                run.max(gap)
            };
            if prev > NONE {
                best[i * n + j] = prev + BASE + bonus[j];
            }
        }
    }

    // The best last match, less a little for each character after it.
    let last = m - 1;
    let (mut end, mut score) = (usize::MAX, NONE);
    for j in 0..n {
        let s = best[last * n + j];
        if s > NONE {
            let s = s - ((n - 1 - j) as i32).min(TAIL_CAP) / 2;
            if s > score {
                (end, score) = (j, s);
            }
        }
    }
    if end == usize::MAX {
        return None;
    }

    // Walk back to find where each character matched.
    let mut positions = vec![0; m];
    let mut j = end;
    for i in (0..m).rev() {
        positions[i] = j;
        if i == 0 {
            break;
        }
        let here = best[i * n + j] - BASE - bonus[j];
        // Consecutive with the one before?
        if j >= 1
            && best[(i - 1) * n + j - 1] > NONE
            && best[(i - 1) * n + j - 1] + CONSECUTIVE == here
        {
            j -= 1;
            continue;
        }
        // Otherwise the gap that gave `here`.
        let mut k = None;
        for cand in (0..j.saturating_sub(1)).rev() {
            let from = best[(i - 1) * n + cand];
            if from > NONE {
                let g = (j - cand - 1) as i32;
                if from - GAP_OPEN - (g - 1) * GAP_EXTEND == here {
                    k = Some(cand);
                    break;
                }
            }
        }
        j = k.expect("the table's own predecessor");
    }
    Some(Match { score, positions })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(q: &str, c: &str) -> Vec<usize> {
        fuzzy_match(q, c).unwrap().positions
    }

    #[test]
    fn a_prefix_matches_and_is_highlighted() {
        assert_eq!(pos("Net", "Network notes"), [0, 1, 2]);
    }

    #[test]
    fn the_characters_must_appear_in_order() {
        assert!(fuzzy_match("ten", "Network").is_none());
        assert!(fuzzy_match("nett", "Network").is_none());
        assert!(fuzzy_match("x", "").is_none());
    }

    #[test]
    fn an_empty_query_matches_everything() {
        let m = fuzzy_match("", "Anything").unwrap();
        assert_eq!((m.score, m.positions.len()), (0, 0));
        assert!(fuzzy_match("  ", "").is_some());
    }

    #[test]
    fn case_and_accents_are_folded() {
        assert_eq!(pos("CAFE", "café au lait"), [0, 1, 2, 3]);
        assert_eq!(pos("apfel", "Äpfel"), [0, 1, 2, 3, 4]);
        assert_eq!(pos("ÄPF", "apfel"), [0, 1, 2]);
        // Positions index characters, not bytes.
        assert_eq!(pos("l", "éél"), [2]);
    }

    #[test]
    fn word_starts_beat_the_middle_of_words() {
        let at_start = fuzzy_match("ns", "Network setup").unwrap();
        let inside = fuzzy_match("ns", "Mansion").unwrap();
        assert!(at_start.score > inside.score);
        assert_eq!(at_start.positions, [0, 8]);
    }

    #[test]
    fn the_best_alignment_wins() {
        // The second "net" is the better one, and the positions follow it.
        assert_eq!(pos("net", "a nest of Network"), [10, 11, 12]);
        assert_eq!(pos("ho", "Orchard house"), [8, 9]);
    }

    #[test]
    fn runs_beat_scattered_matches() {
        let run = fuzzy_match("serv", "Server notes").unwrap();
        let scattered = fuzzy_match("serv", "Setup rooms Very").unwrap();
        assert!(run.score > scattered.score);
    }

    #[test]
    fn shorter_names_rank_first_when_otherwise_equal() {
        let short = fuzzy_match("net", "Network").unwrap();
        let long = fuzzy_match("net", "Network printer cartridges").unwrap();
        assert!(short.score > long.score);
    }

    #[test]
    fn spaces_in_the_query_are_ignored() {
        assert_eq!(pos("home srv", "Home server"), [0, 1, 2, 3, 5, 7, 8]);
    }

    #[test]
    fn camel_case_and_separators_start_words() {
        let camel = fuzzy_match("mn", "myNote").unwrap();
        let plain = fuzzy_match("mn", "mynote").unwrap();
        assert!(camel.score > plain.score);
        assert_eq!(pos("pp", "Projects/Plan"), [0, 9]);
    }

    #[test]
    fn rank_order_for_a_typical_query() {
        let titles = [
            "Netflix watchlist",
            "Home server setup",
            "Network notes",
            "Printer",
        ];
        let mut ranked: Vec<(i32, &str)> = titles
            .iter()
            .filter_map(|t| fuzzy_match("net", t).map(|m| (m.score, *t)))
            .collect();
        ranked.sort_by_key(|r| std::cmp::Reverse(r.0));
        // "Home server setup" has net only as scattered letters (s-e-t is not
        // n-e-t), so it doesn't match at all; the other two are prefixes and
        // the shorter name comes first.
        let names: Vec<&str> = ranked.iter().map(|r| r.1).collect();
        assert_eq!(names, ["Network notes", "Netflix watchlist"]);
    }

    #[test]
    fn ranking_five_thousand_titles_is_fast() {
        // PERF-05 budget for autocomplete: well under 10 ms in release. The
        // debug-build bound is loose; `cargo test --release` holds the real one.
        let titles: Vec<String> = (0..5000)
            .map(|i| format!("Note number {i} about the home network and printers"))
            .collect();
        let start = std::time::Instant::now();
        let hits = titles
            .iter()
            .filter(|t| fuzzy_match("hnp", t).is_some())
            .count();
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(hits, 5000);
        let limit = if cfg!(debug_assertions) { 250.0 } else { 10.0 };
        assert!(ms < limit, "ranked 5,000 titles in {ms:.2} ms");
    }
}
