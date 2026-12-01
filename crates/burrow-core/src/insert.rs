//! The insert menu (spec ED-13, board B5): its items, the filter, and the
//! text of each simple block with the blank lines around it. Pure: the
//! editor (`editor/insert_menu.rs`) shows the menu and makes the edit.
//! Tables, callouts and images have helpers of their own (ED-14, ED-15,
//! ED-18), which the editor calls.
//!
//! - **Items,** in B5's order and groups: Text (Heading, Bulleted List,
//!   Numbered List, Task List, Quote) and Blocks (Table, Callout, Code
//!   Block, Divider, Image…). Each shows its Markdown shortcut on the right
//!   where it has one.
//! - **Filtering** is fuzzy over the labels the user sees (translated, so
//!   the editor passes them in). A callout type's name matching the query
//!   offers that type too, after Callout: `/warn` offers "Warning Callout".
//!   Matches keep the menu's order; the best one is selected.
//! - **Placing** (`place`): on a blank line the block replaces it; on a
//!   line with text it goes on a new line after it; a blank line separates
//!   it from text before and after, and a divider at the very top of a note
//!   gets one before it too (`edit::place_block`).

use crate::callout::KINDS;
use crate::edit::{self, Splice};
use crate::fuzzy::fuzzy_match;
use crate::markdown::CalloutKind;

/// B5's two groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Text,
    Blocks,
}

/// What the menu inserts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Heading,
    BulletedList,
    NumberedList,
    TaskList,
    Quote,
    Table,
    /// `None`: "Callout", a Note with the Callout Type picker open (ED-15).
    /// `Some`: a type the filter offers ("Warning Callout"), inserted with
    /// no picker.
    Callout(Option<CalloutKind>),
    CodeBlock,
    Divider,
    /// "Image…": a file chooser, then the file is attached (ED-18).
    Image,
}

/// The menu with nothing typed, in B5's order.
pub const ITEMS: [Item; 10] = [
    Item::Heading,
    Item::BulletedList,
    Item::NumberedList,
    Item::TaskList,
    Item::Quote,
    Item::Table,
    Item::Callout(None),
    Item::CodeBlock,
    Item::Divider,
    Item::Image,
];

/// A simple block's text (lines joined with `"\n"`) and where the cursor
/// goes in it: (line in the block, byte column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub text: &'static str,
    pub cursor: (usize, usize),
}

impl Item {
    pub fn group(self) -> Group {
        match self {
            Item::Heading
            | Item::BulletedList
            | Item::NumberedList
            | Item::TaskList
            | Item::Quote => Group::Text,
            _ => Group::Blocks,
        }
    }

    /// The Markdown shortcut shown on the right (B5); empty for the items
    /// that have none.
    pub fn shortcut(self) -> &'static str {
        match self {
            Item::Heading => "#",
            Item::BulletedList => "-",
            Item::NumberedList => "1.",
            Item::TaskList => "[ ]",
            Item::Quote => ">",
            Item::CodeBlock => "```",
            Item::Divider => "---",
            Item::Table | Item::Callout(_) | Item::Image => "",
        }
    }

    /// The text a simple item inserts. `None` for a table, a callout and
    /// an image, which their own helpers insert.
    ///
    /// - A heading, list, task or quote: its marker, the cursor after it.
    /// - A code block: an opening and a closing fence, the cursor on the
    ///   info string, so a language can be typed and Enter goes on to the
    ///   body (Enter in a code block is a plain line break, ED-17).
    /// - A divider: `---` and a line after it with the cursor, so typing
    ///   goes on below the rule rather than onto it.
    pub fn block(self) -> Option<Block> {
        let (text, cursor) = match self {
            Item::Heading => ("## ", (0, 3)),
            Item::BulletedList => ("- ", (0, 2)),
            Item::NumberedList => ("1. ", (0, 3)),
            Item::TaskList => ("- [ ] ", (0, 6)),
            Item::Quote => ("> ", (0, 2)),
            Item::CodeBlock => ("```\n```", (0, 3)),
            Item::Divider => ("---\n", (1, 0)),
            Item::Table | Item::Callout(_) | Item::Image => return None,
        };
        Some(Block { text, cursor })
    }
}

/// An item that matches what is typed, with the characters of its label
/// that matched (indices into `label.chars()`, for highlighting).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub item: Item,
    pub positions: Vec<usize>,
}

/// The menu for a query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filtered {
    /// In the menu's order, the callout types after Callout.
    pub hits: Vec<Hit>,
    /// The best match, which the menu selects: the highest score, the first
    /// on a tie. `None` when nothing matches.
    pub best: Option<usize>,
}

/// The items matching `query` (what is typed after the `/`). `label` is an
/// item's label as the menu shows it, `type_name` a callout type's name
/// ("Warning"), both in the user's language. An empty query lists every
/// item. A callout type is offered only when its own name or alias matches, so
/// `/call` doesn't list all four.
pub fn filter(
    query: &str,
    label: impl Fn(Item) -> String,
    type_name: impl Fn(CalloutKind) -> String,
) -> Filtered {
    let query = query.trim();
    if query.is_empty() {
        return Filtered {
            hits: ITEMS
                .iter()
                .map(|&item| Hit {
                    item,
                    positions: Vec::new(),
                })
                .collect(),
            best: Some(0),
        };
    }
    let mut scored: Vec<(Hit, i32)> = Vec::new();
    for item in ITEMS {
        if let Some(m) = fuzzy_match(query, &label(item)) {
            scored.push((
                Hit {
                    item,
                    positions: m.positions,
                },
                m.score,
            ));
        }
        if item != Item::Callout(None) {
            continue;
        }
        for kind in KINDS {
            // The type's name or its alias ("info" for Note, as the picker
            // lists them), whichever scores better.
            let by_name = fuzzy_match(query, &type_name(kind));
            let by_alias = kind.alias().and_then(|a| fuzzy_match(query, a));
            let score = match (&by_name, &by_alias) {
                (Some(n), Some(a)) => n.score.max(a.score),
                (Some(m), None) | (None, Some(m)) => m.score,
                (None, None) => continue,
            };
            let item = Item::Callout(Some(kind));
            // The label holds the name, so it matches too; if a translation
            // doesn't, or only the alias matched, the row shows
            // unhighlighted.
            let positions = by_name
                .as_ref()
                .and_then(|_| fuzzy_match(query, &label(item)))
                .map_or(Vec::new(), |m| m.positions);
            scored.push((Hit { item, positions }, score));
        }
    }
    let mut best: Option<(usize, i32)> = None;
    for (i, (_, score)) in scored.iter().enumerate() {
        if best.is_none_or(|(_, s)| *score > s) {
            best = Some((i, *score));
        }
    }
    Filtered {
        hits: scored.into_iter().map(|(h, _)| h).collect(),
        best: best.map(|(i, _)| i),
    }
}

/// A simple block placed at the cursor's line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inserted {
    /// On the cursor's line (`edit::place_block`).
    pub splice: Splice,
    /// Where the cursor goes: (lines below the cursor's line, byte column).
    pub cursor: (usize, usize),
}

/// Put `block` at the cursor's line `line`, with `prev` and `next` the
/// lines around it (`None` at the note's start or end), as
/// `edit::place_block` places blocks: in place of a blank line or on a new
/// line after a line with text, a blank line between it and text before
/// and after, and a divider at the very top of the note after a blank line
/// (or it would open front matter). Line breaks are `"\n"`; the editor
/// converts them to the note's (FILE-01).
pub fn place(block: Block, prev: Option<&str>, line: &str, next: Option<&str>) -> Inserted {
    let placed = edit::place_block(prev, line, next, block.text);
    let down = placed.splice.text[..placed.block_at].matches('\n').count();
    Inserted {
        splice: placed.splice,
        cursor: (down + block.cursor.0, block.cursor.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(item: Item) -> String {
        match item {
            Item::Heading => "Heading".into(),
            Item::BulletedList => "Bulleted List".into(),
            Item::NumberedList => "Numbered List".into(),
            Item::TaskList => "Task List".into(),
            Item::Quote => "Quote".into(),
            Item::Table => "Table".into(),
            Item::Callout(None) => "Callout".into(),
            Item::Callout(Some(k)) => format!("{} Callout", type_name(k)),
            Item::CodeBlock => "Code Block".into(),
            Item::Divider => "Divider".into(),
            Item::Image => "Image…".into(),
        }
    }

    fn type_name(kind: CalloutKind) -> String {
        match kind {
            CalloutKind::Note => "Note",
            CalloutKind::Tip => "Tip",
            CalloutKind::Warning => "Warning",
            CalloutKind::Danger => "Danger",
        }
        .into()
    }

    fn items(query: &str) -> (Vec<Item>, Option<Item>) {
        let f = filter(query, label, type_name);
        let best = f.best.map(|b| f.hits[b].item);
        (f.hits.into_iter().map(|h| h.item).collect(), best)
    }

    /// The note after placing `item`'s block at `line` of `note`, and the
    /// cursor as (line, column).
    fn placed(note: &str, line: usize, item: Item) -> (String, (usize, usize)) {
        let lines: Vec<&str> = note.split('\n').collect();
        let p = place(
            item.block().unwrap(),
            line.checked_sub(1).map(|l| lines[l]),
            lines[line],
            lines.get(line + 1).copied(),
        );
        let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        out[line].replace_range(p.splice.range.clone(), &p.splice.text);
        (out.join("\n"), (line + p.cursor.0, p.cursor.1))
    }

    #[test]
    fn nothing_typed_lists_every_item_in_b5s_order_and_groups() {
        let (all, best) = items("");
        assert_eq!(all, ITEMS.to_vec());
        assert_eq!(best, Some(Item::Heading));
        assert_eq!(items("  ").0.len(), 10);
        let groups: Vec<Group> = ITEMS.iter().map(|i| i.group()).collect();
        assert_eq!(groups[..5], [Group::Text; 5]);
        assert_eq!(groups[5..], [Group::Blocks; 5]);
        let shortcuts: Vec<&str> = ITEMS.iter().map(|i| i.shortcut()).collect();
        assert_eq!(
            shortcuts,
            ["#", "-", "1.", "[ ]", ">", "", "", "```", "---", ""]
        );
    }

    #[test]
    fn a_callout_type_is_found_by_its_alias() {
        for (q, kind) in [
            ("info", CalloutKind::Note),
            ("success", CalloutKind::Tip),
            ("error", CalloutKind::Danger),
        ] {
            let (all, best) = items(q);
            assert!(all.contains(&Item::Callout(Some(kind))), "/{q}: {all:?}");
            assert_eq!(best, Some(Item::Callout(Some(kind))), "/{q}");
        }
        // A type without an alias is still found by name, and the alias
        // doesn't offer the other types.
        assert_eq!(
            items("warn").1,
            Some(Item::Callout(Some(CalloutKind::Warning)))
        );
        assert!(
            !items("info")
                .0
                .contains(&Item::Callout(Some(CalloutKind::Tip)))
        );
    }

    #[test]
    fn the_filter_is_fuzzy_and_selects_the_best_match() {
        assert_eq!(items("code").1, Some(Item::CodeBlock));
        assert_eq!(items("div").0, vec![Item::Divider]);
        assert_eq!(items("img").1, Some(Item::Image));
        // Several match; they keep the menu's order, the best selected.
        let (hits, best) = items("list");
        assert_eq!(
            hits,
            vec![Item::BulletedList, Item::NumberedList, Item::TaskList]
        );
        assert_eq!(best, Some(Item::BulletedList));
        assert_eq!(items("task").1, Some(Item::TaskList));
        // Case and spaces don't matter.
        assert_eq!(items("Code B").1, Some(Item::CodeBlock));
        // Nothing matches: nothing to choose.
        assert_eq!(items("zzz"), (vec![], None));
    }

    #[test]
    fn a_callout_types_name_offers_that_type() {
        // ED-13: `/warn` offers Warning Callout.
        let (hits, best) = items("warn");
        assert_eq!(hits, vec![Item::Callout(Some(CalloutKind::Warning))]);
        assert_eq!(best, Some(Item::Callout(Some(CalloutKind::Warning))));
        let f = filter("warn", label, type_name);
        assert_eq!(f.hits[0].positions, vec![0, 1, 2, 3]);
        assert_eq!(
            items("danger").1,
            Some(Item::Callout(Some(CalloutKind::Danger)))
        );
        // After Callout, in B7's order.
        let (hits, _) = items("tip");
        assert_eq!(hits, vec![Item::Callout(Some(CalloutKind::Tip))]);
        // "Callout" alone lists Callout, not the four types.
        assert_eq!(items("call").0, vec![Item::Callout(None)]);
        assert_eq!(items("callout").1, Some(Item::Callout(None)));
    }

    #[test]
    fn simple_blocks_and_where_the_cursor_goes() {
        let text = |i: Item| i.block().map(|b| (b.text, b.cursor));
        assert_eq!(text(Item::Heading), Some(("## ", (0, 3))));
        assert_eq!(text(Item::BulletedList), Some(("- ", (0, 2))));
        assert_eq!(text(Item::NumberedList), Some(("1. ", (0, 3))));
        assert_eq!(text(Item::TaskList), Some(("- [ ] ", (0, 6))));
        assert_eq!(text(Item::Quote), Some(("> ", (0, 2))));
        // The cursor on the info string.
        assert_eq!(text(Item::CodeBlock), Some(("```\n```", (0, 3))));
        assert_eq!(text(Item::Divider), Some(("---\n", (1, 0))));
        assert_eq!(text(Item::Table), None);
        assert_eq!(text(Item::Callout(None)), None);
        assert_eq!(text(Item::Image), None);
    }

    #[test]
    fn blocks_get_blank_lines_where_needed() {
        // On a blank line between paragraphs: blank lines both sides.
        assert_eq!(
            placed("a\n\nb", 1, Item::Heading),
            ("a\n\n## \n\nb".into(), (2, 3))
        );
        // On a line with text: on a new line after it.
        assert_eq!(
            placed("a\nb", 0, Item::BulletedList),
            ("a\n\n- \n\nb".into(), (2, 2))
        );
        // At the end of the note, nothing after.
        assert_eq!(placed("a\n", 1, Item::Quote), ("a\n\n> ".into(), (2, 2)));
        // A blank line already there is kept, not doubled.
        assert_eq!(
            placed("a\n\n\n\nb", 2, Item::TaskList),
            ("a\n\n- [ ] \n\nb".into(), (2, 6))
        );
        // A code block: the cursor on its info string.
        assert_eq!(
            placed("a\n", 1, Item::CodeBlock),
            ("a\n\n```\n```".into(), (2, 3))
        );
    }

    #[test]
    fn a_divider_is_never_read_as_a_heading_underline_or_front_matter() {
        // Under a paragraph: a blank line first, or `a` / `---` would be a
        // setext heading. The cursor goes on the line after the rule.
        assert_eq!(
            placed("a\n", 1, Item::Divider),
            ("a\n\n---\n".into(), (3, 0))
        );
        // After a line with text.
        assert_eq!(
            placed("a\nb", 0, Item::Divider),
            ("a\n\n---\n\n\nb".into(), (3, 0))
        );
        // At the very top of the note: a blank line first, or it would
        // open front matter.
        assert_eq!(placed("", 0, Item::Divider), ("\n---\n".into(), (2, 0)));
        assert_eq!(
            placed("\nb", 0, Item::Divider),
            ("\n---\n\n\nb".into(), (2, 0))
        );
        // Other blocks can start the note.
        assert_eq!(placed("", 0, Item::Heading), ("## ".into(), (0, 3)));
    }
}
