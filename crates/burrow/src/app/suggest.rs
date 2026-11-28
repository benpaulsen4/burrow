//! What the wikilink autocomplete offers (ED-16): the vault's notes, ranked
//! against what is typed. Pure: the editor's popover asks for this through
//! `editor::complete::Source` (`app/window/pane.rs`). The quick switcher
//! (NAV-04, `quick_switcher.rs`) ranks with the same `rank`.

use super::follow::{self, Plan};
use crate::editor::complete::{MAX_RESULTS, Notes, Suggestion};
use burrow_core::fuzzy::fuzzy_match;
use burrow_core::index::Index;
use burrow_core::markdown::{LinkKind, LinkRef, Pos, Range};
use std::path::Path;

/// The notes (titles and aliases) that match `query`, best first, as seen
/// from the note `from`, and whether to offer "Create note “…”". `vault` is
/// what a note at the vault root shows as its folder.
pub fn notes(ix: &Index, from: &Path, query: &str, vault: &str) -> Notes {
    let cat = ix.catalog();
    let items = rank(ix, query, vault, MAX_RESULTS, false)
        .into_iter()
        .map(|r| Suggestion {
            insert: cat.wiki_text(from, r.path),
            alias: r.alias.then(|| r.label.clone()),
            label: r.label,
            positions: r.positions,
            detail: r.detail,
        })
        .collect();
    Notes {
        items,
        create: creatable(ix, from, query),
    }
}

/// One ranked match: a note's title, or one of its aliases.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ranked<'a> {
    pub path: &'a Path,
    /// The title or the alias; `positions` (character indices) matched.
    pub label: String,
    pub positions: Vec<usize>,
    /// The folder (the vault's name at the root); for an alias, "Title ·
    /// folder".
    pub detail: String,
    pub alias: bool,
}

/// The best `limit` titles and aliases for `query` (ED-16, NAV-04): best
/// score, a title before an alias, shallower paths, then by path. With
/// `one_per_note`, a note shows once, by its best match (the quick
/// switcher: two rows that open the same note are noise).
pub fn rank<'a>(
    ix: &'a Index,
    query: &str,
    vault: &str,
    limit: usize,
    one_per_note: bool,
) -> Vec<Ranked<'a>> {
    // A hit, before anything is built for it: results are ranked first and
    // only the few that show get their text.
    struct Hit<'a> {
        score: i32,
        alias: bool,
        depth: usize,
        path: &'a Path,
        label: &'a str,
        title: &'a str,
        positions: Vec<usize>,
    }
    // Best score; a title before an alias; shallower paths; then by path.
    let order = |a: &Hit, b: &Hit| {
        (std::cmp::Reverse(a.score), a.alias, a.depth, a.path).cmp(&(
            std::cmp::Reverse(b.score),
            b.alias,
            b.depth,
            b.path,
        ))
    };
    let mut hits: Vec<Hit> = Vec::new();
    for (path, title) in ix.titles() {
        let first = hits.len();
        let mut offer = |label: &'a str, alias: bool| {
            if let Some(m) = fuzzy_match(query, label) {
                hits.push(Hit {
                    score: m.score,
                    alias,
                    depth: path.components().count(),
                    path,
                    label,
                    title,
                    positions: m.positions,
                });
            }
        };
        offer(title, false);
        if let Some(info) = ix.note(path) {
            for a in &info.aliases {
                if !a.trim().is_empty() && !a.eq_ignore_ascii_case(title) {
                    offer(a, true);
                }
            }
        }
        if one_per_note && hits.len() > first + 1 {
            let best = (first..hits.len())
                .min_by(|&i, &j| order(&hits[i], &hits[j]))
                .unwrap_or(first);
            hits.swap(first, best);
            hits.truncate(first + 1);
        }
    }
    if hits.len() > limit {
        hits.select_nth_unstable_by(limit, order);
        hits.truncate(limit);
    }
    hits.sort_by(order);
    hits.into_iter()
        .map(|h| {
            let folder = folder_of(h.path, vault);
            Ranked {
                path: h.path,
                label: h.label.to_string(),
                positions: h.positions,
                detail: if h.alias {
                    format!("{} · {folder}", h.title)
                } else {
                    folder
                },
                alias: h.alias,
            }
        })
        .collect()
}

/// The folder a result shows: its path, or the vault's name at the root.
pub fn folder_of(path: &Path, vault: &str) -> String {
    match path.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(p) => p.to_string_lossy().into_owned(),
        None => vault.to_string(),
    }
}

/// A wikilink to `target`, for asking the follow planner where it leads.
pub fn wiki_link(target: &str) -> LinkRef {
    LinkRef {
        kind: LinkKind::Wiki,
        range: Range {
            start: Pos::new(0, 0),
            end: Pos::new(0, 0),
        },
        target: target.to_string(),
        heading: None,
        alias: None,
    }
}

/// The typed target, if a link to it would make a note: it names nothing
/// yet and a note could be made for it (the rules of following the link).
pub fn creatable(ix: &Index, from: &Path, query: &str) -> Option<String> {
    let target = query.trim();
    if target.is_empty() || target.contains(['[', ']', '|', '#', '^']) {
        return None;
    }
    match follow::plan(ix, from, &wiki_link(target)) {
        Plan::Create { folder, title }
            if follow::can_name_a_note(&title)
                && folder.as_deref().is_none_or(follow::can_name_folders) =>
        {
            Some(target.to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ix() -> Index {
        let mut ix = Index::default();
        for (p, t) in [
            ("Homelab/Network notes.md", "# Setup\n## Wifi\n"),
            ("Work/Network printer.md", "x\n"),
            ("Netflix watchlist.md", "x\n"),
            ("Homelab/Home server setup.md", "x\n"),
            ("Aliased.md", "---\naliases: [Nick, Moniker]\n---\n"),
        ] {
            ix.update(Path::new(p), t);
        }
        ix
    }

    fn labels(n: &Notes) -> Vec<&str> {
        n.items.iter().map(|s| s.label.as_str()).collect()
    }

    #[test]
    fn titles_match_with_their_folder() {
        let n = notes(
            &ix(),
            Path::new("Homelab/Home server setup.md"),
            "net",
            "Notes",
        );
        let l = labels(&n);
        assert!(l.starts_with(&["Network notes", "Network printer", "Netflix watchlist"]));
        assert_eq!(n.items[0].detail, "Homelab");
        assert_eq!(n.items[2].detail, "Notes");
        assert_eq!(n.items[0].insert, "Network notes");
        assert_eq!(n.items[0].positions, [0, 1, 2]);
        assert_eq!(n.create.as_deref(), Some("net"));
    }

    #[test]
    fn an_alias_result_names_its_note() {
        let n = notes(&ix(), Path::new("a.md"), "nic", "Notes");
        let s = &n.items[0];
        assert_eq!(s.label, "Nick");
        assert_eq!(s.insert, "Aliased");
        assert_eq!(s.alias.as_deref(), Some("Nick"));
        assert_eq!(s.detail, "Aliased · Notes");
    }

    #[test]
    fn a_title_beats_an_alias_on_a_tie() {
        let mut ix = Index::default();
        ix.update(Path::new("Pad.md"), "x\n");
        ix.update(Path::new("Zed.md"), "---\naliases: [Pad]\n---\n");
        let n = notes(&ix, Path::new("a.md"), "pad", "Notes");
        assert_eq!(n.items.len(), 2);
        assert_eq!(n.items[0].alias, None);
        assert_eq!(n.items[1].alias.as_deref(), Some("Pad"));
        assert_eq!(n.items[1].insert, "Zed");
    }

    #[test]
    fn one_per_note_keeps_a_notes_best_match() {
        let mut ix = Index::default();
        ix.update(
            Path::new("Garden plan.md"),
            "---\naliases: [GP, Garden]\n---\n",
        );
        ix.update(Path::new("Gift ideas.md"), "x\n");
        // "g" matches the title and both aliases of one note.
        let all = rank(&ix, "g", "Notes", 8, false);
        assert_eq!(all.len(), 4);
        let one = rank(&ix, "g", "Notes", 8, true);
        let paths: Vec<&Path> = one.iter().map(|r| r.path).collect();
        assert_eq!(paths.len(), 2);
        assert!(paths.contains(&Path::new("Garden plan.md")));
        // The alias that matches best is the row, named as an alias.
        let gp = rank(&ix, "gp", "Notes", 8, true);
        assert_eq!(gp[0].label, "GP");
        assert!(gp[0].alias);
        assert_eq!(gp[0].detail, "Garden plan · Notes");
    }

    #[test]
    fn an_exact_title_offers_no_create() {
        let n = notes(&ix(), Path::new("a.md"), "network notes", "Notes");
        assert_eq!(n.items[0].label, "Network notes");
        assert_eq!(n.create, None);
        assert_eq!(creatable(&ix(), Path::new("a.md"), "Nick"), None);
    }

    #[test]
    fn create_follows_the_link_rules() {
        let from = Path::new("a.md");
        assert_eq!(creatable(&ix(), from, "  Plan "), Some("Plan".into()));
        assert_eq!(
            creatable(&ix(), from, "Projects/Plan"),
            Some("Projects/Plan".into())
        );
        assert_eq!(creatable(&ix(), from, ""), None);
        // An extension that isn't `.md`, a path out of the vault, a hidden
        // folder, characters a link can't hold.
        assert_eq!(creatable(&ix(), from, "pic.png"), None);
        assert_eq!(creatable(&ix(), from, "../Plan"), None);
        assert_eq!(creatable(&ix(), from, ".obsidian/Plan"), None);
        assert_eq!(creatable(&ix(), from, "a|b"), None);
    }

    #[test]
    fn an_empty_query_lists_notes_without_create() {
        let n = notes(&ix(), Path::new("a.md"), "", "Notes");
        assert_eq!(n.items.len(), MAX_RESULTS);
        assert_eq!(n.create, None);
    }

    #[test]
    fn nothing_matching_still_offers_create() {
        let n = notes(&ix(), Path::new("a.md"), "zzzq", "Notes");
        assert!(n.items.is_empty());
        assert_eq!(n.create.as_deref(), Some("zzzq"));
    }

    /// PERF-05: the popover asks on every key, so 5,000 notes rank in a few
    /// milliseconds in release, for a query and for none (the link text is
    /// only built for the six that show). The debug bound is loose.
    #[test]
    fn five_thousand_notes_rank_fast() {
        let mut ix = Index::default();
        for i in 0..5000 {
            let folder = ["Homelab", "Work", "Journal", "Recipes"][i % 4];
            ix.update(
                Path::new(&format!("{folder}/Note number {i} about the network.md")),
                "x\n",
            );
        }
        let limit = if cfg!(debug_assertions) { 500.0 } else { 10.0 };
        for query in ["", "net", "note number about the net"] {
            let start = std::time::Instant::now();
            let n = notes(&ix, Path::new("a.md"), query, "Notes");
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            eprintln!("suggest {query:?}: {ms:.2} ms");
            assert_eq!(n.items.len(), MAX_RESULTS);
            assert!(ms < limit, "{query:?}: {ms:.2} ms");
        }
    }
}
