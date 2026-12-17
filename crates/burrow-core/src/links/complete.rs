//! Wikilink completion's text rules (spec ED-16): which part of a link the
//! cursor is in, what a choice writes, and how headings rank. The editor
//! draws the popover; none of this needs it.

use crate::edit::Splice;
use crate::fuzzy::fuzzy_match;

/// How many results the list shows.
pub const MAX_RESULTS: usize = 6;

/// One result row: a note, an alias of one, or a heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// The row's main text; `positions` (character indices) are highlighted.
    pub label: String,
    pub positions: Vec<usize>,
    /// The dim second line: the folder (a note) or the folder and note (an
    /// alias).
    pub detail: String,
    /// What a choice writes between the brackets (the link target, LINK-06,
    /// or a heading's text).
    pub insert: String,
    /// An alias result writes `[[insert|alias]]`.
    pub alias: Option<String>,
}

/// Which part of a link the cursor is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Target,
    Heading,
    Alias,
}

/// The link the cursor is in, from its line's text. Columns are bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    pub stage: Stage,
    /// Just after `[[`.
    pub start: usize,
    /// What is typed for the part being completed, up to the cursor.
    pub query: String,
    /// The target typed so far (the part before `#` and `|`).
    pub target: String,
    /// The columns a choice replaces.
    pub replace: (usize, usize),
    /// Where `]]` starts, when the link is closed on this line.
    pub close: Option<usize>,
    /// There is a `|alias` after the target already.
    pub has_alias: bool,
    /// There is a `#heading` after the target already.
    pub has_heading: bool,
}

/// The link the cursor at byte `cursor` of `line` is inside, if any: after a
/// `[[` and before its `]]` (or the line's end).
pub fn context(line: &str, cursor: usize) -> Option<Context> {
    let before = line.get(..cursor)?;
    let open = before.rfind("[[")?;
    let start = open + 2;
    if before[start..].contains([']', '[']) {
        return None;
    }
    // The link's end: the next `]]`, unless another link opens first.
    let close = line[cursor..]
        .find("]]")
        .map(|i| cursor + i)
        .filter(|&c| !line[cursor..c].contains("[["));
    let inner_end = close.unwrap_or(cursor);
    let inner = &line[start..inner_end];
    let rel = cursor - start;
    let pipe = inner.find('|');
    let hash = inner[..pipe.unwrap_or(inner.len())].find('#');
    let (stage, query, target, replace) = match (pipe, hash) {
        (Some(p), _) if rel > p => (
            Stage::Alias,
            &inner[p + 1..rel],
            &inner[..hash.unwrap_or(p)],
            (start + p + 1, inner_end),
        ),
        (_, Some(h)) if rel > h => (
            Stage::Heading,
            &inner[h + 1..rel],
            &inner[..h],
            (start + h + 1, start + pipe.unwrap_or(inner.len())),
        ),
        _ => {
            let end = hash.or(pipe).unwrap_or(inner.len());
            (
                Stage::Target,
                &inner[..rel],
                &inner[..rel],
                (start, start + end),
            )
        }
    };
    Some(Context {
        stage,
        start,
        query: query.to_string(),
        target: target.to_string(),
        replace,
        close,
        has_alias: pipe.is_some(),
        has_heading: hash.is_some(),
    })
}

/// A change to one line, in byte columns, and where the cursor goes after
/// it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fill {
    pub splice: Splice,
    pub cursor: usize,
}

impl Fill {
    /// The columns it replaces already hold its text.
    pub fn changes_nothing(&self, line: &str) -> bool {
        line.get(self.splice.range.clone()) == Some(self.splice.text.as_str())
    }
}

/// What a choice writes: `insert` for the part being completed (plus
/// `|alias` for an alias result, `filled`), and the cursor after the
/// closing `]]`, which is added if the link has none.
pub fn splice_choice(ctx: &Context, insert: &str, alias: Option<&str>) -> Fill {
    let (from, to) = ctx.replace;
    let mut text = filled(ctx, insert, alias);
    let cursor = match ctx.close {
        Some(close) => close + text.len() - (to - from) + 2,
        None => {
            text.push_str("]]");
            from + text.len()
        }
    };
    Fill {
        splice: Splice::new(from..to, text),
        cursor,
    }
}

/// The text a choice writes over `ctx.replace`: the cleaned `insert`, and
/// `|alias` for an alias result on a target that has no alias or heading
/// after it yet (a `#heading` stays where it is, so the alias would land
/// before it).
fn filled(ctx: &Context, insert: &str, alias: Option<&str>) -> String {
    let mut text = clean(insert, ctx.stage);
    if ctx.stage == Stage::Target
        && !ctx.has_alias
        && !ctx.has_heading
        && let Some(a) = alias
    {
        text.push('|');
        text.push_str(&clean(a, Stage::Alias));
    }
    text
}

/// Tab (ED-16): fill the chosen result in where
/// the typed part was, and leave the cursor at its end, still inside the
/// link, so `#`, `|` or Enter can follow. An alias result fills
/// `Target|alias` with the cursor after the alias. A link with no `]]` yet
/// gets one, after the cursor.
pub fn splice_tab(ctx: &Context, insert: &str, alias: Option<&str>) -> Fill {
    let (from, to) = ctx.replace;
    let mut text = filled(ctx, insert, alias);
    let cursor = from + text.len();
    if ctx.close.is_none() {
        text.push_str("]]");
    }
    Fill {
        splice: Splice::new(from..to, text),
        cursor,
    }
}

/// Typing `|` over a target: write the chosen target, then the pipe, and
/// leave the cursor after it for the alias. `None` when the link isn't
/// plain `[[target…` (a `#heading` or an alias is already there).
pub fn splice_pipe(ctx: &Context, insert: &str, cursor: usize) -> Option<Fill> {
    if ctx.stage != Stage::Target || ctx.has_alias || ctx.has_heading {
        return None;
    }
    let (from, to) = ctx.replace;
    // The text after the cursor stays; a missing `]]` is added after it.
    let mut text = format!("{}|", clean(insert, Stage::Target));
    let end = text.len();
    if ctx.close.is_none() && to == cursor {
        text.push_str("]]");
    }
    Some(Fill {
        splice: Splice::new(from..to, text),
        cursor: from + end,
    })
}

/// Typing `#` over a target: write the chosen target and the `#`, with the
/// cursor after it, for the heading.
pub fn splice_hash(ctx: &Context, insert: &str) -> Option<Fill> {
    if ctx.stage != Stage::Target || ctx.has_heading {
        return None;
    }
    let (from, to) = ctx.replace;
    let text = format!("{}#", clean(insert, Stage::Target));
    Some(Fill {
        cursor: from + text.len(),
        splice: Splice::new(from..to, text),
    })
}

/// Text fit to go in a link: the characters that would end or split it are
/// dropped from headings and aliases (Obsidian does the same), and runs of
/// white space become one space.
fn clean(text: &str, stage: Stage) -> String {
    match stage {
        Stage::Target => text.to_string(),
        _ => text
            .chars()
            .filter(|c| !matches!(c, '[' | ']' | '|' | '#' | '^' | '\n' | '\r'))
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// Rank a note's headings against what is typed after `#`, best first.
pub fn rank_headings(headings: &[String], query: &str) -> Vec<Suggestion> {
    let mut hits: Vec<(i32, usize, Suggestion)> = headings
        .iter()
        .enumerate()
        .filter_map(|(i, h)| {
            let m = fuzzy_match(query, h)?;
            Some((
                m.score,
                i,
                Suggestion {
                    label: h.clone(),
                    positions: m.positions,
                    detail: String::new(),
                    insert: h.clone(),
                    alias: None,
                },
            ))
        })
        .collect();
    // Best first; document order among equals.
    hits.sort_by_key(|(score, i, _)| (std::cmp::Reverse(*score), *i));
    hits.into_iter()
        .take(MAX_RESULTS)
        .map(|(_, _, s)| s)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(line: &str) -> Context {
        // The cursor is where `|` stands in the test's marked-up line... but
        // `|` is also link syntax, so the cursor is marked with `^`.
        let at = line.find('^').expect("a ^ for the cursor");
        let line = line.replacen('^', "", 1);
        context(&line, at).expect("inside a link")
    }

    #[test]
    fn no_link_no_context() {
        assert!(context("plain text", 5).is_none());
        assert!(context("[[done]] after", 10).is_none());
        // Inside the brackets of an earlier link, between `[[` and `]]`.
        assert!(context("[[a]] and [b", 12).is_none());
    }

    #[test]
    fn typing_a_target() {
        let c = ctx("see [[Net^]] now");
        assert_eq!(c.stage, Stage::Target);
        assert_eq!(c.query, "Net");
        assert_eq!(c.start, 6);
        assert_eq!(c.replace, (6, 9));
        assert_eq!(c.close, Some(9));
        assert!(!c.has_alias && !c.has_heading);
    }

    #[test]
    fn the_query_is_what_comes_before_the_cursor() {
        let c = ctx("[[Ne^twork]]");
        assert_eq!(c.query, "Ne");
        // A choice replaces the whole target.
        assert_eq!(c.replace, (2, 9));
    }

    #[test]
    fn an_unclosed_link_replaces_only_up_to_the_cursor() {
        let c = ctx("[[Net^ and more");
        assert_eq!(c.close, None);
        assert_eq!(c.replace, (2, 5));
        // Another link opening after the cursor isn't this link's end.
        let c = ctx("[[Net^ and [[other]]");
        assert_eq!(c.close, None);
    }

    #[test]
    fn a_heading_after_a_hash() {
        let c = ctx("[[Network notes#Se^tup]]");
        assert_eq!(c.stage, Stage::Heading);
        assert_eq!(c.target, "Network notes");
        assert_eq!(c.query, "Se");
        assert_eq!(c.replace, (16, 21));
        assert!(c.has_heading);
    }

    #[test]
    fn the_hash_itself_is_still_the_target() {
        let c = ctx("[[Network notes^#Setup]]");
        assert_eq!(c.stage, Stage::Target);
        assert_eq!(c.replace, (2, 15));
        assert!(c.has_heading);
    }

    #[test]
    fn after_a_pipe_it_is_the_alias() {
        let c = ctx("[[Network notes|my ^alias]]");
        assert_eq!(c.stage, Stage::Alias);
        assert_eq!(c.query, "my ");
        let c = ctx("[[Network notes#Setup|a^]]");
        assert_eq!(c.stage, Stage::Alias);
        assert_eq!(c.target, "Network notes");
    }

    #[test]
    fn a_target_before_an_existing_alias() {
        let c = ctx("[[Net^|alias]]");
        assert_eq!(c.stage, Stage::Target);
        assert!(c.has_alias);
        assert_eq!(c.replace, (2, 5));
    }

    #[test]
    fn choosing_a_target_puts_the_cursor_after_the_brackets() {
        let c = ctx("a [[Net^]] b");
        let s = splice_choice(&c, "Homelab/Network notes", None);
        assert_eq!(s.splice.text, "Homelab/Network notes");
        assert_eq!(s.splice.range, 4..7);
        // `a [[Homelab/Network notes]]`: the cursor is after `]]`.
        assert_eq!(s.cursor, 4 + "Homelab/Network notes".len() + 2);
    }

    #[test]
    fn an_alias_result_writes_the_alias() {
        let c = ctx("[[Nic^]]");
        let s = splice_choice(&c, "Aliased", Some("Nick"));
        assert_eq!(s.splice.text, "Aliased|Nick");
        assert_eq!(s.cursor, 2 + "Aliased|Nick".len() + 2);
        // Not over an alias that is there.
        let c = ctx("[[Nic^|mine]]");
        assert_eq!(
            splice_choice(&c, "Aliased", Some("Nick")).splice.text,
            "Aliased"
        );
    }

    #[test]
    fn a_missing_closer_is_added() {
        let c = ctx("[[Net^ and more");
        let s = splice_choice(&c, "Network", None);
        assert_eq!(s.splice.text, "Network]]");
        assert_eq!(s.cursor, 2 + "Network]]".len());
    }

    #[test]
    fn a_heading_choice_replaces_the_heading_part() {
        let c = ctx("[[Note#Se^]]");
        let s = splice_choice(&c, "Setup  and\tusage", None);
        assert_eq!(s.splice.text, "Setup and usage");
        assert_eq!(s.splice.range, 7..9);
        assert_eq!(s.cursor, 7 + "Setup and usage".len() + 2);
        // Characters that would break the link are dropped.
        let s = splice_choice(&c, "A [b] | c#d^e", None);
        assert_eq!(s.splice.text, "A b cde");
    }

    #[test]
    fn a_pipe_completes_the_target_and_moves_on() {
        let c = ctx("[[Net^]]");
        let s = splice_pipe(&c, "Network notes", 5).unwrap();
        assert_eq!(s.splice.text, "Network notes|");
        assert_eq!(s.cursor, 2 + "Network notes|".len());
        // Not once there is a heading or an alias.
        assert!(splice_pipe(&ctx("[[Net^#H]]"), "Network", 5).is_none());
        assert!(splice_pipe(&ctx("[[Net^|a]]"), "Network", 5).is_none());
        // An unclosed link gets its `]]`, after the cursor.
        let c = ctx("[[Net^");
        assert_eq!(
            splice_pipe(&c, "Network", 5).unwrap().splice.text,
            "Network|]]"
        );
    }

    #[test]
    fn a_hash_completes_the_target_for_its_headings() {
        let c = ctx("[[Net^]]");
        let s = splice_hash(&c, "Network notes").unwrap();
        assert_eq!(s.splice.text, "Network notes#");
        assert_eq!(s.cursor, 2 + "Network notes#".len());
        assert!(splice_hash(&ctx("[[Net^#H]]"), "Network").is_none());
    }

    #[test]
    fn tab_fills_the_target_and_stays_in_the_link() {
        let c = ctx("a [[Net^]] b");
        let s = splice_tab(&c, "Homelab/Network notes", None);
        assert_eq!(s.splice.text, "Homelab/Network notes");
        assert_eq!(s.splice.range, 4..7);
        // `a [[Homelab/Network notes|]]`: the cursor is before `]]`.
        assert_eq!(s.cursor, 4 + "Homelab/Network notes".len());
        // An unclosed link gets its `]]` after the cursor.
        let s = splice_tab(&ctx("[[Net^ and more"), "Network", None);
        assert_eq!(s.splice.text, "Network]]");
        assert_eq!(s.cursor, 2 + "Network".len());
    }

    #[test]
    fn tab_on_an_alias_leaves_the_cursor_after_the_alias() {
        let s = splice_tab(&ctx("[[Nic^]]"), "Aliased", Some("Nick"));
        assert_eq!(s.splice.text, "Aliased|Nick");
        assert_eq!(s.cursor, 2 + "Aliased|Nick".len());
    }

    #[test]
    fn tab_on_a_heading_fills_the_heading() {
        let c = ctx("[[Note#Se^|alias]]");
        let s = splice_tab(&c, "Setup", None);
        assert_eq!(s.splice.range, 7..9);
        assert_eq!(s.splice.text, "Setup");
        assert_eq!(s.cursor, 7 + "Setup".len());
    }

    #[test]
    fn a_second_tab_changes_nothing() {
        let line = "a [[Network notes]] b";
        let c = ctx("a [[Network notes^]] b");
        assert!(splice_tab(&c, "Network notes", None).changes_nothing(line));
        assert!(!splice_tab(&c, "Network printer", None).changes_nothing(line));
        // A link with no `]]` yet still gets one.
        let c = ctx("[[Net^ and more");
        assert!(!splice_tab(&c, "Net", None).changes_nothing("[[Net and more"));
    }

    #[test]
    fn editing_a_target_replaces_all_of_it_and_keeps_the_rest() {
        // The cursor in the middle of a link that is there already: the
        // query is what comes before it, a choice replaces the whole target
        // up to the `#heading` and `|alias`, which stay.
        let c = ctx("See [[Netw^ork printer#Setup|the printer]] now");
        assert_eq!(c.stage, Stage::Target);
        assert_eq!(c.query, "Netw");
        let s = splice_choice(&c, "Network notes", None);
        assert_eq!(s.splice.range, 6..21);
        let line = "See [[Network printer#Setup|the printer]] now";
        let out = format!(
            "{}{}{}",
            &line[..s.splice.range.start],
            s.splice.text,
            &line[s.splice.range.end..]
        );
        assert_eq!(out, "See [[Network notes#Setup|the printer]] now");
        // Enter: the cursor after the link's `]]`.
        assert_eq!(&out[s.cursor - 2..s.cursor], "]]");
        assert_eq!(&out[s.cursor..], " now");
        // An embed is a link too.
        assert_eq!(ctx("![[Pic^]]").stage, Stage::Target);
    }

    #[test]
    fn an_alias_result_never_goes_before_a_heading() {
        // `[[Aliased|Nick#Setup]]` would be a broken link: the alias is
        // left out when a heading follows.
        let c = ctx("[[Nic^#Setup]]");
        assert_eq!(
            splice_choice(&c, "Aliased", Some("Nick")).splice.text,
            "Aliased"
        );
        assert_eq!(
            splice_tab(&c, "Aliased", Some("Nick")).splice.text,
            "Aliased"
        );
    }

    #[test]
    fn headings_rank_by_match_then_by_order() {
        let hs: Vec<String> = ["Setup", "Services", "Notes on setup", "Usage"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let got: Vec<String> = rank_headings(&hs, "se")
            .into_iter()
            .map(|s| s.label)
            .collect();
        // `Usage` has an s and then an e too: a fuzzy match, ranked last.
        assert_eq!(got, ["Setup", "Services", "Notes on setup", "Usage"]);
        // No query: all, in document order.
        let got: Vec<String> = rank_headings(&hs, "")
            .into_iter()
            .map(|s| s.label)
            .collect();
        assert_eq!(got, hs);
    }
}
